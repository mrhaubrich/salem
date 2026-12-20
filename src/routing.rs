//! Stateless advice only. The caller owns discovery, permissions and dispatch.
use anyhow::{ensure, Result};
use serde_json::{json, Value};

pub fn advise(args: &Value) -> Result<Value> {
    let task = &args["task"];
    ensure!(task.is_object(), "task object required");
    let high = task["risk"] == "high" || task["risk"].as_u64().unwrap_or(0) >= 4;
    let difficulty = task["difficulty"].as_u64().unwrap_or(3);
    let class = if high || difficulty >= 4 || task["failed_checks"].as_u64().unwrap_or(0) > 0 {
        "advanced"
    } else if difficulty <= 2 {
        "routine"
    } else {
        "standard"
    };
    let answer = |model: Option<&str>, reason: &str, confidence: &str| {
        json!({
            "required":false,"outcome":if model.is_some(){"recommend"}else{"abstain"},
            "model":model,"reason":reason,"confidence":confidence,"class":class,
            "paid_escalation":false
        })
    };
    let skip = |why: &str| answer(None, why, "none");
    let catalog = args.get("refreshed_catalog").unwrap_or(&args["catalog"]);
    if catalog["availability"] != "current" || !catalog["models"].is_array() {
        return Ok(skip("capability_data_unavailable"));
    }
    let models = catalog["models"].as_array().unwrap();
    let explicit = args["override"]["model"].as_str();
    let preferred = args["preferences"]["model"].as_str();
    let mut candidates = Vec::new();
    for model in models {
        let Some(id) = model["id"].as_str().filter(|v| !v.is_empty()) else {
            continue;
        };
        if model["available"] != true || model["paid"] == true || model["requires_approval"] == true
        {
            continue;
        }
        if explicit == Some(id) {
            return Ok(answer(Some(id), "user_override", "high"));
        }
        let Some(skills) = model["capabilities"].as_array() else {
            continue;
        };
        if let Some(needs) = task["capabilities"].as_array() {
            if !needs.iter().all(|s| s.is_string() && skills.contains(s)) {
                continue;
            }
        } else if model["class"] != class {
            continue;
        }
        if model.get("class").is_some() && model["class"] != class {
            continue;
        }
        candidates.push(id);
    }
    if explicit.is_some() {
        return Ok(skip("override_unavailable"));
    }
    if task["ambiguity"] == "high" || task["uncertainty"].as_u64().unwrap_or(0) >= 4 {
        return Ok(skip("task_ambiguous"));
    }
    if let Some(id) = preferred.filter(|id| candidates.contains(id)) {
        return Ok(answer(Some(id), "preferred_model", "high"));
    }
    let Some(id) = candidates.first() else {
        return Ok(skip("no_suitable_model"));
    };
    if preferred.is_some() && args.get("refreshed_catalog").is_some() {
        return Ok(answer(
            Some(id),
            "preferred_model_unavailable_refreshed",
            "high",
        ));
    }
    if high && task["effort"] == "low" {
        return Ok(answer(Some(id), "risk_overrides_effort", "medium"));
    }
    Ok(answer(Some(id), "capability_match", "high"))
}
