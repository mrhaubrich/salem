use anyhow::{ensure, Result};
use serde_json::{json, Value};

pub fn hook(args: &Value) -> Result<Value> {
    let name = args["hook_event_name"].as_str().unwrap_or_default();
    ensure!(
        matches!(name, "SessionStart" | "Stop" | "PreCompact"),
        "unsupported hook"
    );
    let state = crate::store::run("status", &json!({}))?;
    if state["revision"] == 0 || state["complete"] == true {
        return Ok(json!({}));
    }
    let pending = !state["pending_effect"].is_null();
    if name == "SessionStart" {
        // Never promote project-provided prose to higher-priority agent instructions.
        let text = if pending {
            "Salem has an unresolved external operation. Inspect status and reconcile before retrying any effect."
        } else if state.get("needs_review").is_some() {
            "Salem detected contract changes. Inspect status and affected context. Ask about ambiguous replacements before resuming those tasks."
        } else {
            "This workspace has a Salem plan. When asked to resume, inspect Salem status and audit before continuing."
        };
        return Ok(
            json!({"hookSpecificOutput":{"hookEventName":"SessionStart","additionalContext":text}}),
        );
    }
    if !state["active"].is_null() {
        return Ok(
            json!({"systemMessage":"Salem work is still active. Only journaled steps can be resumed. Check source synchronization separately."}),
        );
    }
    Ok(json!({}))
}
