use super::{nonempty, State, Task};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::BTreeSet;

impl State {
    pub(super) fn contracts(&mut self, v: &Value, tasks: &[Task]) -> Result<()> {
        self.original = tasks.to_vec();
        self.registry = v["registry"].clone();
        if self.registry.is_null() {
            return Ok(());
        }
        for kind in ["requirements", "decisions"] {
            let defs = self.registry[kind]
                .as_object()
                .context("registry requires requirements and decisions maps")?;
            let mut used = BTreeSet::new();
            for task in tasks {
                let ids = if kind == "requirements" {
                    &task.requirements
                } else {
                    &task.decisions
                };
                for id in ids {
                    ensure!(
                        defs.get(id)
                            .and_then(Value::as_str)
                            .is_some_and(|s| !s.trim().is_empty())
                            || kind == "decisions" && defs.get(id).is_some_and(Value::is_object),
                        "undefined or invalid {kind}: {id}"
                    );
                    used.insert(id);
                }
            }
            if kind == "requirements" {
                ensure!(defs.keys().all(|k| used.contains(k)), "unreferenced {kind}");
            }
            if kind == "decisions" {
                validate_decisions(defs)?;
                if self.mapped() {
                    for record in defs.values() {
                        if let Some(project) = record.get("project") {
                            ensure!(
                                project
                                    .as_str()
                                    .is_some_and(|name| self.projects.contains_key(name)),
                                "unknown decision project"
                            );
                        }
                    }
                }
                ensure!(
                    defs.iter().all(|(id, value)| {
                        used.contains(id)
                            || value.as_str().is_none()
                                && (value["scope"].as_str().unwrap_or("task") != "task"
                                    || value["status"].as_str().unwrap_or("accepted")
                                        == "superseded")
                    }),
                    "unreferenced task decision"
                );
            }
        }
        Ok(())
    }

    pub(super) fn registry_changed_for(&self, next: &State, task: &Task) -> bool {
        [
            ("requirements", &task.requirements),
            ("decisions", &task.decisions),
        ]
        .into_iter()
        .any(|(kind, ids)| {
            let relevant: BTreeSet<String> = if kind == "decisions" {
                self.applicable_decisions(self.tasks.get(&task.id).unwrap_or(task))
                    .union(&next.applicable_decisions(task))
                    .cloned()
                    .collect()
            } else {
                ids.iter().cloned().collect()
            };
            if kind == "decisions"
                && (self.mapped() || next.mapped())
                && self.applicable_decisions(self.tasks.get(&task.id).unwrap_or(task))
                    != next.applicable_decisions(task)
            {
                return true;
            }
            relevant
                .iter()
                .any(|id| self.registry[kind].get(id) != next.registry[kind].get(id))
        })
    }

    pub(super) fn validate_registry_update(&self, next: &State) -> Result<()> {
        let Some(old) = self.registry.get("decisions").and_then(Value::as_object) else {
            return Ok(());
        };
        let new = next.registry.get("decisions").and_then(Value::as_object);
        for (id, prior) in old {
            // Legacy string decisions predate immutable structured records.
            if prior.is_string() {
                continue;
            }
            let replacement = new.and_then(|defs| defs.get(id));
            let status = prior
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("accepted");
            if status == "superseded" {
                ensure!(
                    replacement == Some(prior),
                    "superseded decision {id} is immutable"
                );
            } else if status == "accepted" && replacement != Some(prior) {
                let replacement =
                    replacement.context("accepted decisions cannot be removed; supersede them")?;
                ensure!(
                    replacement["status"] == "superseded",
                    "accepted decision {id} is immutable; supersede it"
                );
                if let Some(obj) = prior.as_object() {
                    let mut expected = obj.clone();
                    expected.insert("status".into(), json!("superseded"));
                    ensure!(
                        replacement == &Value::Object(expected),
                        "decision {id} fields cannot change when superseded"
                    );
                }
                ensure!(
                    new.is_some_and(|defs| defs.iter().any(|(_, v)| v["supersedes"] == *id)),
                    "superseded decision {id} requires replacement"
                );
            }
        }
        Ok(())
    }

    pub(super) fn patch(&mut self, v: &Value) -> Result<BTreeSet<String>> {
        let mut tasks = self.original.clone();
        if let Some(remove) = v.get("remove") {
            for id in serde_json::from_value::<Vec<String>>(remove.clone())? {
                let pos = tasks
                    .iter()
                    .position(|t| t.id == id)
                    .context("missing task to remove")?;
                tasks.remove(pos);
            }
        }
        if let Some(upsert) = v.get("upsert") {
            let mut seen = BTreeSet::new();
            for t in serde_json::from_value::<Vec<Task>>(upsert.clone())? {
                ensure!(seen.insert(t.id.clone()), "duplicate task patch");
                if let Some(target) = tasks.iter_mut().find(|old| old.id == t.id) {
                    *target = t;
                } else {
                    tasks.push(t);
                }
            }
        }
        let mut change = v.clone();
        change["tasks"] = json!(tasks);
        self.revise(&change)
    }

    pub(crate) fn effect_receipt(&self, op: &str, args: &Value, appended: bool) -> Result<Value> {
        let key = nonempty(args, "key")?;
        let state = if self.effects.contains(&key) {
            "applied"
        } else if self.pending_effect["key"] == key {
            "pending"
        } else {
            "absent"
        };
        Ok(
            json!({"key":key,"state":state,"may_start":op=="intent" && appended && state=="pending"}),
        )
    }

    pub(super) fn intent(&mut self, op: &str, v: &Value) -> Result<()> {
        let task = self.active.as_ref().context("no active task")?;
        let key = nonempty(v, "key")?;
        ensure!(!self.effects.contains(&key), "effect already applied");
        if op == "intent" {
            ensure!(self.pending_effect.is_null(), "unresolved intent");
            self.pending_effect = json!({"key":key,"note":nonempty(v,"note")?,"task":task});
        } else {
            ensure!(
                self.pending_effect["key"] == key && self.pending_effect["task"] == task.as_str(),
                "intent mismatch"
            );
            nonempty(v, "evidence")?;
            match v["outcome"].as_str() {
                Some("applied") => {
                    self.effects.insert(key);
                }
                Some("absent") => {}
                _ => anyhow::bail!("outcome must be applied or absent"),
            }
            self.pending_effect = Value::Null;
        }
        Ok(())
    }
}

fn validate_decisions(defs: &serde_json::Map<String, Value>) -> Result<()> {
    let mut successors = std::collections::BTreeMap::<String, String>::new();
    for (id, v) in defs {
        ensure!(!id.trim().is_empty(), "decision ID cannot be blank");
        if let Some(s) = v.as_str() {
            ensure!(!s.trim().is_empty(), "empty decision {id}");
            continue;
        }
        let o = v
            .as_object()
            .with_context(|| format!("decision {id} must be a string or object"))?;
        for field in [
            "decided_by",
            "date",
            "status",
            "scope",
            "module",
            "supersedes",
        ] {
            if let Some(value) = o.get(field) {
                ensure!(value.is_string(), "{field} for {id} must be a string");
            }
        }
        for field in ["decision", "why"] {
            ensure!(
                o.get(field)
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty()),
                "decision {id} requires nonempty {field}"
            );
        }
        let status = o
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("accepted");
        ensure!(
            matches!(status, "accepted" | "proposed" | "superseded"),
            "invalid decision status: {id}"
        );
        ensure!(
            status != "proposed" || !o.contains_key("supersedes"),
            "proposed decision {id} cannot supersede a record"
        );
        let scope = o.get("scope").and_then(Value::as_str).unwrap_or("task");
        ensure!(
            matches!(scope, "task" | "project" | "architecture" | "module"),
            "invalid decision scope: {id}"
        );
        ensure!(
            scope != "module"
                || o.get("module")
                    .and_then(Value::as_str)
                    .is_some_and(valid_module_prefix),
            "module decision {id} requires module prefix"
        );
        if let Some(module) = o.get("module") {
            ensure!(
                module.as_str().is_some_and(valid_module_prefix),
                "invalid module prefix for {id}"
            );
        }
        for field in ["alternatives", "conflicts_with"] {
            if let Some(a) = o.get(field) {
                ensure!(
                    a.as_array().is_some_and(|a| a.iter().all(Value::is_string)),
                    "{field} for {id} must be strings"
                );
            }
        }
        if let Some(s) = o.get("supersedes") {
            ensure!(
                s.as_str().is_some_and(|s| defs.contains_key(s)),
                "dangling supersedes reference in {id}"
            );
            let predecessor = s.as_str().unwrap();
            ensure!(predecessor != id, "decision {id} cannot supersede itself");
            ensure!(
                successors
                    .insert(predecessor.to_owned(), id.to_owned())
                    .is_none(),
                "decision {predecessor} has multiple successors"
            );
            let prior_status = defs[predecessor]
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("accepted");
            ensure!(
                prior_status == "superseded",
                "predecessor {predecessor} must be marked superseded"
            );
        }
        if let Some(a) = o.get("conflicts_with") {
            for x in a.as_array().unwrap() {
                let conflict = x.as_str().unwrap();
                ensure!(defs.contains_key(conflict), "dangling conflict in {id}");
                ensure!(conflict != id, "decision {id} cannot conflict with itself");
            }
        }
    }
    for (id, v) in defs {
        if v.get("status").and_then(Value::as_str) == Some("superseded") {
            ensure!(
                successors.contains_key(id),
                "superseded decision {id} has no successor"
            );
        }
    }
    let mut completed = BTreeSet::new();
    for id in defs.keys() {
        if completed.contains(id) {
            continue;
        }
        let mut path = BTreeSet::new();
        let mut current = id.as_str();
        while let Some(previous) = defs[current].get("supersedes").and_then(Value::as_str) {
            ensure!(
                path.insert(current.to_owned()),
                "decision reference cycle at {current}"
            );
            if completed.contains(previous) {
                break;
            }
            current = previous;
        }
        completed.insert(current.to_owned());
        completed.extend(path);
    }
    Ok(())
}

fn valid_module_prefix(path: &str) -> bool {
    !path.trim().is_empty()
        && !path.starts_with('/')
        && !path.starts_with('\\')
        && !path.contains('\\')
        && !path
            .split('/')
            .next()
            .is_some_and(|part| part.contains(':'))
        && !path.ends_with('/')
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}
