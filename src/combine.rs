//! Build a new plan from reviewed exports. Never concatenate event journals.
use crate::model::State;
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};

fn rename(v: &mut Value, prefix: &str) -> Result<()> {
    let name = v.as_str().context("expected string reference")?;
    *v = json!(format!("{prefix}__{name}"));
    Ok(())
}
fn refs(row: &mut Value, key: &str, prefix: &str) -> Result<()> {
    if let Some(items) = row.get_mut(key) {
        for item in items.as_array_mut().context("expected reference list")? {
            rename(item, prefix)?
        }
    }
    Ok(())
}
pub fn combine(args: &Value) -> Result<Value> {
    let sources = args["sources"]
        .as_object()
        .context("provide sources keyed by project")?;
    let target = args["plan_id"]
        .as_str()
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 80
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        })
        .context("provide a fresh target plan_id")?;
    let mut out = json!({"revision":0,"plan_id":target,"projects":{},"tasks":[],"registry":{"decisions":{},"requirements":{}}});
    for (name, src) in sources {
        ensure!(!name.contains("__"), "ambiguous project prefix");
        let plan = &src["plan"];
        ensure!(plan.get("projects").is_none(), "cannot nest combined plans");
        let mut check = State::default();
        check.apply("plan", plan)?;
        let policy = plan["policy"].as_str().unwrap_or("global");
        ensure!(
            out["policy"].is_null() || out["policy"] == policy,
            "align policies before combining"
        );
        out["policy"] = json!(policy);
        let mut ids = vec![];
        for mut task in check.export_plan()["tasks"].as_array().unwrap().clone() {
            rename(&mut task["id"], name)?;
            ids.push(task["id"].clone());
            if let Some(edges) = task.get_mut("dependencies").and_then(Value::as_array_mut) {
                for edge in edges {
                    rename(&mut edge["id"], name)?;
                }
            }
            if task["parent"].is_string() {
                rename(&mut task["parent"], name)?
            }
            for field in ["requires", "requirements", "decisions"] {
                refs(&mut task, field, name)?;
            }
            out["tasks"].as_array_mut().unwrap().push(task);
        }
        out["projects"][name] = json!({"path":src["path"],"tasks":ids});
        for kind in ["decisions", "requirements"] {
            if let Some(defs) = plan["registry"][kind].as_object() {
                for (key, value) in defs {
                    let mut val = value.clone();
                    if val.is_object() {
                        refs(&mut val, "conflicts_with", name)?;
                        if val.get("supersedes").is_some() {
                            rename(&mut val["supersedes"], name)?
                        }
                        val["project"] = json!(name);
                    }
                    out["registry"][kind][format!("{name}__{key}")] = val;
                }
            }
        }
    }
    let mut check = State::default();
    check.apply("plan", &out)?;
    Ok(out)
}
