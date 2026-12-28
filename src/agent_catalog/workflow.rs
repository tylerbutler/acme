use crate::config::EngineConfig;
use crate::render::RenderPlanError;

// Keep detection independent from the controller model.
const DETECTION_SELECTION: &str =
    "${{ vars.GH_AW_MODEL_DETECTION_COPILOT || vars.GH_AW_DEFAULT_MODEL_COPILOT || 'detection' }}";
// Preserve the existing fallback when no detection model is set.
const DETECTION_FALLBACK_ENV: &str = "    engine:\n      id: copilot\n      env:\n        GH_AW_MODEL_FALLBACK: ${{ vars.GH_AW_MODEL_DETECTION_COPILOT || vars.GH_AW_DEFAULT_MODEL_COPILOT || 'auto' }}\n";

pub(super) fn source(template: &[u8]) -> Result<String, RenderPlanError> {
    std::str::from_utf8(template)
        .map(str::to_owned)
        .map_err(|error| RenderPlanError(format!("bundled agent source is not UTF-8: {error}")))
}

pub(super) fn render_engine(
    mut source: String,
    engine: &EngineConfig,
) -> Result<Vec<u8>, RenderPlanError> {
    let controller = &engine.controller_model;
    let detection = &engine.detection_model;
    let token = &engine.inference_token_secret;
    replace(
        &mut source,
        "    COPILOT_GITHUB_TOKEN: ${{ secrets.GH_PAT }}\n",
        &format!("    COPILOT_GITHUB_TOKEN: ${{{{ secrets.{token} }}}}\n"),
    )?;
    replace(
        &mut source,
        "max-ai-credits: 5000\n",
        &format!("max-ai-credits: {}\n", engine.max_ai_credits_per_run),
    )?;
    if let Some(model) = controller {
        replace(
            &mut source,
            "engine:\n  id: copilot\n",
            &format!(
                "engine:\n  id: copilot\n  model: {}\n",
                json(model.as_str())?
            ),
        )?;
    }
    let detection_selection = match detection {
        Some(model) => Some(json(model.as_str())?),
        None if controller.is_some() => Some(DETECTION_SELECTION.to_owned()),
        None => None,
    };
    if let Some(model) = detection_selection {
        replace(
            &mut source,
            "  threat-detection:\n",
            &format!("  threat-detection:\n    model: {model}\n"),
        )?;
    }
    if detection.is_some() {
        replace(&mut source, DETECTION_FALLBACK_ENV, "")?;
    }
    Ok(source.into_bytes())
}

pub(super) fn json(value: &(impl serde::Serialize + ?Sized)) -> Result<String, RenderPlanError> {
    serde_json::to_string(value)
        .map_err(|error| RenderPlanError(format!("cannot serialize agent source value: {error}")))
}

pub(super) fn replace(source: &mut String, from: &str, to: &str) -> Result<(), RenderPlanError> {
    if source.matches(from).count() != 1 {
        return Err(RenderPlanError(format!(
            "bundled agent source requires one {from:?}"
        )));
    }
    *source = source.replacen(from, to, 1);
    Ok(())
}

pub fn environment_selection<'a>(lock: &'a str, job: &str, variable: &str) -> Option<&'a str> {
    let (_, body) = lock.split_once(&format!("\n  {job}:\n"))?;
    let prefix = format!("{variable}: ");
    let mut values = body
        .lines()
        .take_while(|line| {
            !line.starts_with("  ") || line.as_bytes().get(2).is_none_or(u8::is_ascii_whitespace)
        })
        .filter_map(|line| line.trim().strip_prefix(&prefix));
    let value = values.next()?;
    values.next().is_none().then_some(value)
}
