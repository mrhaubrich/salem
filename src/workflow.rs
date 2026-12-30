//! The everyday interface shares locking, validation and journal replay with legacy commands.
use crate::{mcp::Control, model::State, store};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::path::Path;

pub fn run(op: &str, args: &Value, control: Option<&Control>) -> Result<Value> {
    ensure!(args.is_object(), "object required");
    let mut input = args.clone();
    let map = input.as_object_mut().unwrap();
    if let Some(id) = map.remove("task_id") {
        ensure!(!map.contains_key("id"), "provide one task id");
        map.insert("id".into(), id);
    }
    let full = match map.remove("verbosity").as_ref().map(Value::as_str) {
        None | Some(Some("compact")) => false,
        Some(Some("full")) => true,
        _ => anyhow::bail!("invalid verbosity"),
    };
    let op = match op {
        "status" => "health",
        "start" if input.get("parallel").is_some() || input.get("limit").is_some() => "wave",
        other => other,
    };
    if op == "wave" {
        let limit = match input.get("parallel") {
            Some(Value::Bool(true)) | None => input.get("limit").cloned().unwrap_or(json!(4)),
            Some(v) => v.clone(),
        };
        ensure!(
            limit.as_u64().is_some_and(|n| (1..=32).contains(&n)),
            "parallel count outside 1..32"
        );
        input["limit"] = limit;
    }
    let mut result = store::run_controlled(op, &input, control)?;
    if full
        || !matches!(
            op,
            "health" | "start" | "wave" | "resume" | "progress" | "finish"
        )
    {
        return Ok(result);
    }
    if let Some(task) = result.get_mut("task") {
        trim(task);
    }
    if let Some(rows) = result.get_mut("assignments").and_then(Value::as_array_mut) {
        for row in rows {
            trim(&mut row["task"]);
        }
    }
    if let Some(obj) = result.as_object_mut() {
        obj.remove("snapshot");
    }
    Ok(result)
}

fn trim(task: &mut Value) {
    if let Some(map) = task.as_object_mut() {
        map.retain(|k, v| {
            !(v.is_null()
                || v.as_array().is_some_and(Vec::is_empty)
                || v == ""
                || (v == 0
                    && matches!(
                        k.as_str(),
                        "urgency" | "risk" | "uncertainty" | "failed_checks" | "step"
                    ))
                || k == "integration" && v == false
                || k == "registry" && v == &json!({"requirements":{},"decisions":{}}))
        });
    }
}

pub fn health(state: &State, base: &Path) -> Result<Value> {
    let summary = state.summary()?;
    let changes = state.observe(base, true, state.active_id().as_deref())?;
    let audit = state.audit(base)?;
    let stale = audit["stale"].as_array().context("invalid audit")?;
    let blocked: Vec<_> = summary["states"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, v)| *v == "blocked")
        .map(|(k, _)| k)
        .collect();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let expired = summary["lease_until"].as_u64().is_some_and(|t| t <= now)
        || summary["claims"].as_object().is_some_and(|claims| {
            claims
                .values()
                .any(|claim| claim["until"].as_u64().is_some_and(|t| t <= now))
        });
    let (health, action) = if !summary["pending_effect"].is_null() {
        ("pending_effect", "reconcile")
    } else if expired {
        ("lease_expired", "takeover")
    } else if !stale.is_empty() {
        ("stale", "invalidate")
    } else if changes.get("unassigned").is_some()
        || !changes["affected"].as_array().unwrap().is_empty()
    {
        ("review_needed", "refresh")
    } else if summary.get("needs_review").is_some() {
        ("review_needed", "resolve")
    } else if summary["complete"] == true {
        ("complete", "none")
    } else if !summary["active"].is_null() || summary.get("claims").is_some() {
        ("active", "resume")
    } else if !summary["ready"].as_array().unwrap().is_empty() {
        ("ready", "start")
    } else if summary["reported"] != 0 {
        ("reported", "check or request independent review")
    } else if summary["revision"] == 0 {
        ("empty", "plan")
    } else {
        ("blocked", "inspect prerequisites and unblock")
    };
    let mut out = json!({"revision":state.revision,"health":health,"required_action":action,"complete":health=="complete"});
    if !blocked.is_empty() {
        out["blocked"] = json!(blocked);
    }
    if !stale.is_empty() {
        out["stale"] = json!(stale);
    }
    if let Some(paths) = changes.get("unassigned") {
        out["unassigned"] = paths.clone();
    }
    if changes["changes"] != json!([]) {
        out["changes"] = changes["changes"].clone();
        out["affected"] = changes["affected"].clone();
    }
    for k in ["projects", "needs_review", "claims", "pending_effect"] {
        if !summary[k].is_null() {
            out[k] = summary[k].clone();
        }
    }
    out["snapshot"] = summary;
    Ok(out)
}

pub fn task(state: &State, base: &Path, id: &str) -> Result<Value> {
    let mut context = state.compile(base, &json!({"id":id}))?;
    let map = context.as_object_mut().unwrap();
    map.remove("fingerprint");
    map.remove("revision");
    map.insert(
        "preflight".into(),
        state.preflight(base, &json!({"id":id}), true)?,
    );
    Ok(context)
}

pub fn resume(state: &State, base: &Path, args: &Value) -> Result<Value> {
    let snapshot = state.summary()?;
    if let Some(revision) = args.get("revision") {
        ensure!(revision == state.revision, "revision mismatch");
    }
    let mut result = health(state, base)?;
    let id = if let Some(id) = snapshot["active"]["id"].as_str() {
        ensure!(
            args.get("id").is_none_or(|key| key == id),
            "active task mismatch"
        );
        ensure!(
            snapshot["worker"].is_null() || args["worker"] == snapshot["worker"],
            "active work belongs to another worker"
        );
        id
    } else if state.has_claims() {
        let id = args["id"].as_str().context("reservation id required")?;
        let claim = &snapshot["claims"][id];
        ensure!(
            claim.is_object() && claim["worker"] == args["worker"],
            "reservation belongs to another worker"
        );
        result["lease_until"] = claim["until"].clone();
        id
    } else {
        return Ok(result);
    };
    let until = result["lease_until"]
        .as_u64()
        .or(snapshot["lease_until"].as_u64());
    if let Some(until) = until {
        ensure!(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs()
                < until,
            "lease expired; reconcile and take over"
        );
        result["lease_until"] = json!(until);
    }
    result["task"] = task(state, base, id)?;
    let recovery = state.recovery(base)?;
    if !recovery["tasks"][id].is_null() {
        result["checkpoints"] = recovery["tasks"][id].clone();
    }
    if !recovery["pending_effect"].is_null() {
        result["pending_effect"] = recovery["pending_effect"].clone();
    }
    Ok(result)
}

pub fn reply(
    state: &State,
    base: &Path,
    op: &str,
    args: &Value,
    active: Option<&str>,
    summary: Value,
) -> Result<Value> {
    let mut out = json!({"ok":true,"revision":state.revision});
    match op {
        "next" => {
            out["task"] = task(
                state,
                base,
                summary["active"]["id"]
                    .as_str()
                    .context("missing active task")?,
            )?
        }
        "_wave" => {
            let mut rows = Vec::new();
            for grant in args["grants"].as_array().context("missing grants")? {
                let id = grant["id"].as_str().context("missing id")?;
                rows.push(json!({"id":id,"worker":grant["worker"],"lease_until":summary["claims"][id]["until"],"task":task(state,base,id)?}));
            }
            out["assignments"] = json!(rows);
        }
        "_defer" => {
            out["health"] = json!("review_needed");
            out["required_action"] = json!("resolve");
        }
        "finish" => {
            out["id"] = json!(active);
            let id = active.context("missing finished task")?;
            out["reported"] = json!(summary["states"][id] == "reported");
            if out["reported"] == false {
                out["required_action"] = json!("review changed prerequisites");
            }
            out["verified"] = json!(false);
            out["next"] = json!(summary["ready"]
                .as_array()
                .unwrap()
                .iter()
                .take(4)
                .collect::<Vec<_>>());
        }
        _ => {}
    }
    for key in [
        "needs_review",
        "replan",
        "submission",
        "lease_until",
        "linked_tasks",
        "pending_effect",
    ] {
        if !summary[key].is_null() && summary[key] != json!([]) {
            out[key] = summary[key].clone();
        }
    }
    out["snapshot"] = summary;
    Ok(out)
}
