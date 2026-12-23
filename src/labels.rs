use crate::{LabelDefinition, ModuleManifest};
use std::collections::BTreeMap;

pub fn compose<'a>(
    modules: impl IntoIterator<Item = &'a ModuleManifest>,
) -> Result<Vec<LabelDefinition>, String> {
    let mut modules: Vec<_> = modules.into_iter().collect();
    modules.sort_by(|left, right| left.name.cmp(&right.name));
    let mut labels: BTreeMap<String, (&str, &LabelDefinition)> = BTreeMap::new();
    for module in modules {
        for label in &module.labels {
            label.validate().map_err(|reason| {
                format!("module {} label {:?}: {reason}", module.name, label.name)
            })?;
            let key = label.name.to_lowercase();
            if let Some((previous_module, previous)) = labels.get(&key) {
                if *previous != label {
                    return Err(format!(
                        "conflicting label {key:?} declared by modules {previous_module} and {}",
                        module.name
                    ));
                }
            } else {
                labels.insert(key, (&module.name, label));
            }
        }
    }
    Ok(labels
        .into_values()
        .map(|(_, label)| label.clone())
        .collect())
}
