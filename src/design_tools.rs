use super::*;

pub(super) fn route(req: &Value, ready: bool) -> Result<Value> {
    let role = req
        .get("role")
        .map_or(Some("implementation"), Value::as_str)
        .context("invalid design role")?;
    let (capability, visual) = match role {
        "ux_research" => ("research", false),
        "flows" => ("flow", false),
        "ui" => ("inspect", true),
        "design_system" => ("tokens", false),
        "prototyping" => ("prototype", false),
        "implementation" => ("inspect", false),
        "visual_review" => ("compare", true),
        "accessibility_review" => ("accessibility", false),
        "interaction_review" => ("interaction", false),
        _ => bail!("unknown design role"),
    };
    let mut candidates = Vec::new();
    if let Some(tools) = req.get("tools") {
        for tool in tools.as_array().context("expected tool list")? {
            let provider = nonempty(tool, "provider")?;
            if !matches!(
                provider.as_str(),
                "local"
                    | "figma"
                    | "penpot"
                    | "storybook"
                    | "playwright"
                    | "flutter_golden"
                    | "appium"
                    | "image_diff"
            ) || tool["available"] != true
                || tool["authorized"] != true
            {
                continue;
            }
            if !tool["capabilities"]
                .as_array()
                .is_some_and(|a| a.iter().any(|v| v == capability))
            {
                continue;
            }
            let multimodal = tool["multimodal"] == true;
            if multimodal && (!visual || req["requires_vision"] != true) {
                continue;
            }
            if ready {
                candidates.push(json!({"provider":provider,"multimodal":multimodal}));
            }
        }
    }
    candidates.sort_by_key(|t| (t["multimodal"] == true, t["provider"] != "local"));
    let need_vision = visual && req["requires_vision"] == true;
    let selected = candidates
        .iter()
        .find(|t| !need_vision || t["multimodal"] == true);
    Ok(
        json!({"role":role,"capability":capability,"candidates":candidates,"selected":selected,
    "mode":if !ready{"blocked"}else if selected.is_some(){"host"}else if need_vision{"human_review"}else{"local_manual"}}),
    )
}
