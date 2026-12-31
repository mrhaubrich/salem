//! Host-side MCP discovery. Match known argument shapes without executing any tool.
use serde_json::{json, Value};

pub(super) fn resolve(
    kind: &str,
    cap: &str,
    tool: &Value,
    query: &Value,
    scope: &[String],
    workspace: bool,
) -> Option<Value> {
    let schema = &tool["inputSchema"];
    if schema["type"] != "object" {
        return None;
    }
    let props = &schema["properties"];
    let name = tool["name"].as_str()?;
    let key = match (kind, cap, name) {
        ("codebase-memory", "symbol", "search_graph") => "name_pattern",
        ("codebase-memory", "semantic", "search_graph") => "semantic_query",
        ("codebase-memory", "calls", "trace_path") => "function_name",
        ("repowise", "dependency", "get_dependency_path") => "source",
        ("repowise", "risk", "get_risk")
            if props.get("changed_files").is_some()
                && (props.get("targets").is_none()
                    || schema["required"]
                        .as_array()
                        .is_some_and(|a| a.contains(&json!("changed_files")))) =>
        {
            "changed_files"
        }
        ("repowise", "risk", "get_risk") | ("repowise", "health", "get_health") => "targets",
        ("repowise", "overview", "get_overview")
        | ("repowise", "architecture", "get_architecture")
            if workspace =>
        {
            ""
        }
        _ => return None,
    };
    let mut args = json!({});
    match key {
        "" => {}
        "targets" | "changed_files" => {
            if props[key]["type"] != "array"
                || props[key]
                    .get("items")
                    .is_some_and(|item| item["type"] != "string")
            {
                return None;
            }
            args[key] = json!(scope);
        }
        _ => {
            for field in if key == "source" {
                vec!["source", "target"]
            } else {
                vec![key]
            } {
                if props[field]["type"] != "string" {
                    return None;
                }
                let s = query[field].as_str()?;
                if s.trim().is_empty() || s.len() > 256 || s.chars().any(char::is_control) {
                    return None;
                }
                args[field] = json!(s);
            }
        }
    }
    if let Some(req) = schema.get("required") {
        for k in req.as_array()? {
            args.get(k.as_str()?)?;
        }
    }
    Some(args)
}
