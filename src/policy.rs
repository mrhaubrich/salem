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
        Ok(self.rank_order(&self.order()?))
    }

    pub(super) fn rank_order(&self, order: &[String]) -> Vec<Value> {
        let mut paths: BTreeMap<String, u64> = BTreeMap::new();
        for id in order.iter().rev() {
            let t = &self.tasks[id];
            let cost = if self.status[id] == "verified" || self.groups.contains(id) {
                0
            } else {
                u64::from(t.effort)
            };
            let duration = paths.get(id).copied().unwrap_or(0) + cost;
            paths.insert(id.clone(), duration);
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
        for (id, unlocks) in self.eligible() {
            let t = &self.tasks[&id];
            if !t.portable() {
                continue;
            }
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
            // Once promoted, only wait and stable ID decide the order.
            let preferred = t
                .dependencies
                .iter()
                .all(|d| d.kind != "soft" || self.status[&d.id] == "verified");
            let ordinary = (starvation == 0).then_some((preferred, score, unlocks));
            ranking.push((
                std::cmp::Reverse((starvation, ordinary)),
                id,
                score,
                unlocks,
            ));
        }
        ranking.sort();
        ranking.into_iter().map(|(_,id,score,unlocks)|
            json!({"id":id,"score":score,"unlocks":unlocks,"path_effort":paths[&id],
                "phase":self.tasks[&id].phase,"wait":self.age.get(&id).copied().unwrap_or_default()})).collect()
    }

    pub(super) fn changed_ancestor<'a>(&self, next: &'a State, task: &'a Task) -> Option<&'a str> {
        let mut parent = task.parent.as_deref();
        while let Some(id) = parent {
            if self.tasks.get(id) != next.tasks.get(id)
                || self.registry_changed_for(next, &next.tasks[id])
            {
                return Some(id);
            }
            parent = next.tasks[id].parent.as_deref();
        }
        None
    }

    pub(super) fn revise(&mut self, v: &Value) -> Result<BTreeSet<String>> {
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
        if candidate.get("projects").is_none() && self.mapped() {
            candidate["projects"] = json!(self.projects);
        }
        ensure!(
            candidate.get("releases").is_none(),
            "edit releases with release-set"
        );
        next.plan(&candidate)?;
        self.roadmap.validate(&next.tasks)?;
        next.roadmap = self.roadmap.clone();
        if self.mapped() && !next.mapped() {
            ensure!(
                !next.registry["decisions"]
                    .as_object()
                    .is_some_and(|d| d.values().any(|v| v.get("project").is_some())),
                "cannot remove mappings with project-specific decisions"
            );
        }
        self.validate_registry_update(&next)?;
        let mut changed = BTreeSet::new();
        // Old journals could select any formerly verified task after a registry edit.
        let legacy_reset = self.legacy_registry_reset && self.registry != next.registry;
        for id in next.order()? {
            let task = &next.tasks[&id];
            let inherited = self.changed_ancestor(&next, task).is_some();
            if legacy_reset
                || self.registry_changed_for(&next, task)
                || self.tasks.get(&id) != Some(task)
                || inherited
            {
                changed.insert(id);
            }
        }
        next.propagate(&mut changed);
        for id in next.order()? {
            if !changed.contains(&id) {
                next.status.insert(id.clone(), self.status[&id].clone());
                if let Some(p) = self.proofs.get(&id) {
                    next.proofs.insert(id.clone(), p.clone());
                }
                if let Some(k) = self.report_keys.get(&id) {
                    next.report_keys.insert(id.clone(), k.clone());
                }
                if let Some(p) = self.progress.get(&id) {
                    next.progress.insert(id.clone(), p.clone());
                }
                if let Some(p) = self.points.get(&id) {
                    next.points.insert(id.clone(), p.clone());
                }
                if let Some(h) = self.handoffs.get(&id) {
                    next.handoffs.insert(id.clone(), h.clone());
                }
                if let Some(ev) = self.evidence.get(&id) {
                    next.evidence.insert(id.clone(), ev.clone());
                }
                if let Some(n) = self.failures.get(&id) {
                    next.failures.insert(id.clone(), *n);
                }
                if let Some(age) = self.parallel_age.get(&id) {
                    next.parallel_age.insert(id.clone(), *age);
                }
                if let Some(age) = self.age.get(&id) {
                    next.age.insert(id, *age);
                }
            }
        }
        next.tracking = std::mem::take(&mut self.tracking);
        next.tracking.review.retain(|id, _| {
            next.tasks.contains_key(id) && next.tasks.get(id) == self.tasks.get(id)
        });
        next.intentions = std::mem::take(&mut self.intentions);
        next.effects = std::mem::take(&mut self.effects);
        next.import_base = std::mem::take(&mut self.import_base);
        next.requests = std::mem::take(&mut self.requests);
        next.schema = self.schema;
        next.revision = self.revision;
        next.digest = std::mem::take(&mut self.digest);
        *self = next;
        Ok(changed)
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
