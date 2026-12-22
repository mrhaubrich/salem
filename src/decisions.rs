use super::{State, Task};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

fn record<'a>(state: &'a State, id: &str) -> Option<&'a Value> {
    state.registry.get("decisions")?.get(id)
}

fn status(v: &Value) -> &str {
    v.get("status")
        .and_then(Value::as_str)
        .unwrap_or("accepted")
}

fn scope_matches(v: &Value, task: &Task) -> bool {
    match v.get("scope").and_then(Value::as_str).unwrap_or("task") {
        "project" | "architecture" => true,
        "task" => false,
        "module" => {
            let prefix = match v.get("module").and_then(Value::as_str) {
                Some(prefix) if !prefix.is_empty() => prefix.trim_end_matches('/'),
                _ => return false,
            };
            task.files
                .iter()
                .any(|path| path == prefix || path.starts_with(&format!("{prefix}/")))
        }
        _ => false,
    }
}

impl State {
    /// Applicable accepted decisions for a task, used when deciding whether a
    /// registry change invalidates work.
    pub(super) fn applicable_decisions(&self, task: &Task) -> BTreeSet<String> {
        let Some(defs) = self.registry.get("decisions").and_then(Value::as_object) else {
            return task.decisions.iter().cloned().collect();
        };
        let mut applicable: BTreeSet<String> = defs
            .iter()
            .filter(|(id, v)| {
                status(v) == "accepted" && (task.decisions.contains(*id) || scope_matches(v, task))
            })
            .map(|(id, _)| id.clone())
            .collect();
        let successors: BTreeMap<&str, &str> = defs
            .iter()
            .filter_map(|(id, value)| {
                value
                    .get("supersedes")
                    .and_then(Value::as_str)
                    .map(|prior| (prior, id.as_str()))
            })
            .collect();
        for linked in &task.decisions {
            let mut current = linked.as_str();
            let mut seen = BTreeSet::new();
            while seen.insert(current.to_owned()) {
                let Some(next) = successors.get(current).copied() else {
                    break;
                };
                current = next;
            }
            if defs.get(current).is_some_and(|v| status(v) == "accepted") {
                applicable.insert(current.to_owned());
            }
        }
        if self.mapped() {
            applicable.retain(|id| {
                defs[id]
                    .get("project")
                    .is_none_or(|p| p == self.owner(&task.id))
            });
        }
        applicable
    }

    pub(crate) fn decision_lookup(&self, args: &Value) -> Result<Value> {
        let defs = self.registry.get("decisions").and_then(Value::as_object);
        let id = args.get("id").and_then(Value::as_str);
        let query = args
            .get("q")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();
        let task = args
            .get("task")
            .and_then(Value::as_str)
            .map(|id| self.tasks.get(id).context("unknown task"))
            .transpose()?;
        let applicable = task.map(|t| self.applicable_decisions(t));
        let ids: Vec<String> = if let Some(id) = id {
            ensure!(defs.is_some_and(|d| d.contains_key(id)), "unknown decision");
            vec![id.to_owned()]
        } else {
            defs.into_iter()
                .flat_map(|d| d.iter())
                .filter_map(|(id, v)| {
                    if !query.is_empty()
                        && !v.to_string().to_lowercase().contains(&query)
                        && !id.to_lowercase().contains(&query)
                    {
                        return None;
                    }
                    if let Some(applicable) = &applicable {
                        if !applicable.contains(id) {
                            return None;
                        }
                    }
                    Some(id.clone())
                })
                .collect()
        };
        let mut decisions = serde_json::Map::new();
        for key in &ids {
            let value = record(self, key).context("decision disappeared")?;
            if id.is_some() && value.is_object() {
                let mut chain = Vec::new();
                let mut cursor = value.get("supersedes").and_then(Value::as_str);
                let mut seen = BTreeSet::new();
                while let Some(current) = cursor {
                    if !seen.insert(current.to_owned()) {
                        break;
                    }
                    let Some(item) = record(self, current) else {
                        break;
                    };
                    chain.push(json!({"id":current,"record":item}));
                    cursor = item.get("supersedes").and_then(Value::as_str);
                }
                let mut detailed = value.clone();
                detailed["history"] = json!(chain);
                decisions.insert(key.clone(), detailed);
            } else if id.is_some() {
                decisions.insert(key.clone(), value.clone());
            } else {
                decisions.insert(key.clone(), compact(value));
            }
        }
        let mut warnings = Vec::new();
        if task.is_some() {
            let applicable = applicable.as_ref().expect("computed for task");
            let mut pairs = BTreeSet::new();
            for key in applicable {
                if let Some(conflicts) = record(self, key)
                    .and_then(|v| v.get("conflicts_with"))
                    .and_then(Value::as_array)
                {
                    for other in conflicts.iter().filter_map(Value::as_str) {
                        if applicable.contains(other) {
                            let pair = if &key[..] < other {
                                (key.clone(), other.to_owned())
                            } else {
                                (other.to_owned(), key.clone())
                            };
                            if pairs.insert(pair.clone()) {
                                warnings.push(json!({"type":"decision_conflict","decisions":pair}));
                            }
                        }
                    }
                }
            }
        }
        Ok(json!({"decisions":decisions,"warnings":warnings}))
    }
}

fn compact(value: &Value) -> Value {
    if value.is_string() {
        return value.clone();
    }
    let mut out = serde_json::Map::new();
    out.insert(
        "decision".into(),
        value.get("decision").cloned().unwrap_or(Value::Null),
    );
    for key in ["status", "scope", "module", "supersedes"] {
        if let Some(v) = value.get(key) {
            out.insert(key.into(), v.clone());
        }
    }
    Value::Object(out)
}
