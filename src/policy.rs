use super::{State, Task};
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

impl State {
    pub(super) fn configure(&mut self, v: &Value, tasks: &[Task]) -> Result<()> {
        self.policy = v["policy"].as_str().unwrap_or("global").to_string();
        ensure!(
            matches!(self.policy.as_str(), "strict" | "adaptive" | "global"),
            "unknown scheduling policy"
        );
        for t in tasks {
            if !self.phases.contains(&t.phase) {
                self.phases.push(t.phase.clone());
            }
            ensure!(
                t.urgency <= 5 && t.risk <= 5 && t.uncertainty <= 5,
                "classification outside 0..5"
            );
            ensure!(
                t.milestones.iter().all(|m| !m.trim().is_empty()),
                "empty milestone"
            );
        }
        Ok(())
    }

    pub(super) fn gates(&mut self) -> Result<()> {
        if self.policy != "strict" {
            return Ok(());
        }
        let mut prior = Vec::new();
        for phase in &self.phases {
            let mut current = Vec::new();
            for task in self.tasks.values_mut().filter(|t| &t.phase == phase) {
                for id in &prior {
                    if !task.requires.contains(id) {
                        task.requires.push(id.clone());
                    }
                }
                current.push(task.id.clone());
            }
            prior = current;
        }
        Ok(())
    }

    pub(super) fn ranked(&self) -> Result<Vec<Value>> {
        let mut paths: BTreeMap<String, u64> = BTreeMap::new();
        for id in self.order()?.into_iter().rev() {
            let t = &self.tasks[&id];
            let cost = if self.status[&id] == "verified" || self.groups.contains(&id) {
                0
            } else {
                u64::from(t.effort)
            };
            let duration = paths.get(&id).copied().unwrap_or(0) + cost;
            paths.insert(id, duration);
            for dep in &t.requires {
                let entry = paths.entry(dep.clone()).or_default();
                *entry = (*entry).max(duration);
            }
        }
        let phase = self.phases.iter().find(|p| {
            self.tasks
                .values()
                .any(|t| &t.phase == *p && self.status[&t.id] != "verified")
        });
        let mut ranking = Vec::new();
        for (id, unlocks) in self.eligible()? {
            let t = &self.tasks[&id];
            let bonus = if self.policy == "adaptive" && phase == Some(&t.phase) {
                10
            } else {
                0
            };
            let age = self.age.get(&id).copied().unwrap_or_default();
            let score = if self.policy == "adaptive" {
                25 * u64::from(t.importance)
                    + 4 * u64::from(t.urgency)
                    + unlocks.min(10) * 2
                    + paths[&id].min(20)
                    + bonus
                    + age.min(20)
            } else {
                u64::from(t.importance)
            };
            let starvation = if self.policy == "adaptive" && age >= 40 {
                age
            } else {
                0
            };
            ranking.push((std::cmp::Reverse((starvation, score, unlocks)), id));
        }
        ranking.sort();
        Ok(ranking.into_iter().map(|(std::cmp::Reverse((_,score,unlocks)),id)|
            json!({"id":id,"score":score,"unlocks":unlocks,"path_effort":paths[&id],
                "phase":self.tasks[&id].phase,"wait":self.age.get(&id).copied().unwrap_or_default()})).collect())
    }

    pub(super) fn revise(&mut self, v: &Value) -> Result<()> {
        ensure!(
            self.active.is_none(),
            "checkpoint and block active work before revising"
        );
        let mut next = State::default();
        let mut candidate = v.clone();
        if candidate.get("policy").is_none() {
            candidate["policy"] = json!(self.policy);
        }
        if candidate.get("registry").is_none() {
            candidate["registry"] = self.registry.clone();
        }
        next.plan(&candidate)?;
        let mut changed = BTreeSet::new();
        for id in next.order()? {
            let task = &next.tasks[&id];
            let inherited = task.parent.as_ref().is_some_and(|parent| {
                let mut p = Some(parent);
                while let Some(key) = p {
                    if self.tasks.get(key) != next.tasks.get(key) {
                        return true;
                    }
                    p = next.tasks[key].parent.as_ref();
                }
                false
            });
            if self.registry != next.registry
                || self.tasks.get(&id) != Some(task)
                || inherited
                || task.requires.iter().any(|k| changed.contains(k))
            {
                changed.insert(id);
            } else {
                next.status.insert(id.clone(), self.status[&id].clone());
                if let Some(p) = self.progress.get(&id) {
                    next.progress.insert(id.clone(), p.clone());
                }
                if let Some(ev) = self.evidence.get(&id) {
                    next.evidence.insert(id.clone(), ev.clone());
                }
                if let Some(n) = self.failures.get(&id) {
                    next.failures.insert(id.clone(), *n);
                }
                if let Some(age) = self.age.get(&id) {
                    next.age.insert(id, *age);
                }
            }
        }
        next.effects = std::mem::take(&mut self.effects);
        next.import_base = std::mem::take(&mut self.import_base);
        next.requests = std::mem::take(&mut self.requests);
        next.revision = self.revision;
        next.digest = std::mem::take(&mut self.digest);
        *self = next;
        Ok(())
    }

    pub(super) fn milestones(&self) -> Value {
        let mut counts: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
        for task in self.tasks.values() {
            for name in task.milestones.iter().collect::<BTreeSet<_>>() {
                let entry = counts.entry(name).or_default();
                entry.0 += 1;
                if self.status[&task.id] == "verified" {
                    entry.1 += 1;
                }
            }
        }
        Value::Object(
            counts
                .into_iter()
                .map(|(key, (total, verified))| {
                    (key.to_owned(), json!({"total":total,"verified":verified}))
                })
                .collect(),
        )
    }
}
