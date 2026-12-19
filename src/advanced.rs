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
                            .is_some_and(|s| !s.trim().is_empty()),
                        "undefined {kind}: {id}"
                    );
                    used.insert(id);
                }
            }
            ensure!(defs.keys().all(|k| used.contains(k)), "unreferenced {kind}");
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
            ids.iter()
                .any(|id| self.registry[kind].get(id) != next.registry[kind].get(id))
        })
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
