use super::{
    Change, OwnershipInventory, OwnershipState, PreparedSync, RECORD, SyncError, hash, read_regular,
};
use crate::FactoryConfig;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedRecovery {
    config_sha256: String,
    record_before: Option<Vec<u8>>,
    record_after: Vec<u8>,
    changes: BTreeMap<String, Change>,
}

impl ManagedRecovery {
    pub(super) fn new(config: &FactoryConfig, prepared: &PreparedSync) -> Result<Self, SyncError> {
        Ok(Self {
            config_sha256: config_hash(config)?,
            record_before: prepared.old_bytes.clone(),
            record_after: prepared.new_bytes.clone(),
            changes: prepared.changes.clone(),
        })
    }

    pub(super) fn state(
        &self,
        config: &FactoryConfig,
        root: &Path,
        inventory: &OwnershipInventory,
    ) -> Result<OwnershipState, SyncError> {
        if self.config_sha256 != config_hash(config)? {
            return Err(SyncError(
                "pending Trellis update uses a different config; restore the original config to retry"
                    .into(),
            ));
        }
        let actual = read_regular(&root.join(RECORD))?;
        if actual != self.record_before && actual.as_ref() != Some(&self.record_after) {
            return Err(SyncError(
                "ownership record changed during pending Trellis update".into(),
            ));
        }
        let mut old = inventory.read_record(self.record_before.as_deref())?;
        let next = inventory.read_record(Some(&self.record_after))?;
        let mut applied_settings = BTreeSet::new();
        for (path, change) in &self.changes {
            if !old
                .entries
                .iter()
                .chain(&next.entries)
                .any(|entry| entry.path == *path)
                && !old
                    .settings
                    .iter()
                    .chain(&next.settings)
                    .any(|claim| claim.path == *path)
            {
                return Err(SyncError(format!("unsafe pending managed path: {path}")));
            }
            for (entries, bytes) in [
                (&old.entries, change.before.as_ref()),
                (&next.entries, change.after.as_ref()),
            ] {
                if let Some(entry) = entries.iter().find(|entry| entry.path == *path)
                    && bytes.is_some_and(|bytes| hash(bytes) != entry.sha256)
                {
                    return Err(SyncError(format!("invalid pending managed hash: {path}")));
                }
            }
            let current = read_regular(&root.join(path))?;
            if current != change.before && current != change.after {
                return Err(SyncError(format!(
                    "modified file during pending Trellis update: {path}"
                )));
            }
            if current == change.after {
                for entry in old.entries.iter_mut().filter(|entry| entry.path == *path) {
                    if let Some(bytes) = &current {
                        entry.sha256 = hash(bytes);
                    }
                }
                applied_settings.insert(path);
            }
        }
        if actual.as_ref() == Some(&self.record_after) {
            return Ok(next);
        }
        let claims: BTreeMap<_, _> = old
            .settings
            .into_iter()
            .filter(|claim| !applied_settings.contains(&claim.path))
            .chain(
                next.settings
                    .into_iter()
                    .filter(|claim| applied_settings.contains(&claim.path)),
            )
            .map(|claim| {
                (
                    (claim.target().0.to_owned(), claim.target().1.to_vec()),
                    claim,
                )
            })
            .collect();
        old.settings = claims.into_values().collect();
        crate::settings::validate_claims(&old.settings)?;
        Ok(old)
    }

    pub(super) fn validate_plan(&self, prepared: &PreparedSync) -> Result<(), SyncError> {
        if self.record_after != prepared.new_bytes {
            return Err(SyncError(
                "managed plan changed during pending Trellis update".into(),
            ));
        }
        for (path, change) in &prepared.changes {
            if self
                .changes
                .get(path)
                .is_none_or(|old| old.after != change.after)
            {
                return Err(SyncError(format!(
                    "managed plan changed during pending Trellis update: {path}"
                )));
            }
        }
        Ok(())
    }
}

fn config_hash(config: &FactoryConfig) -> Result<String, SyncError> {
    serde_json::to_vec(config)
        .map(|bytes| hash(&bytes))
        .map_err(|error| SyncError(format!("cannot encode pending config: {error}")))
}
