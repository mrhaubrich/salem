use super::State;
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

fn bound(args: &Value, name: &str, default: u64, max: u64) -> Result<u64> {
    let value = match args.get(name) {
        None => default,
        Some(v) => v.as_u64().unwrap_or_default(),
    };
    ensure!((1..=max).contains(&value), "{name} outside 1..{max}");
    Ok(value)
}

// Declared paths are lexical scopes. Do not resolve a worker's future files on disk.
pub(super) fn scope(raw: &str) -> Option<PathBuf> {
    let name = raw.replace('\\', "/").to_lowercase();
    let mut out = PathBuf::new();
    if name.starts_with('/') || name.contains(':') || name.chars().any(char::is_control) {
        return None;
    }
    for part in name.split('/') {
        match part {
            "" | "." => continue,
            ".." | ".git" | ".salem" => return None,
            _ => out.push(part),
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

impl State {
    pub(super) fn preview_change(&self, args: &Value) -> Result<Value> {
        ensure!(args["revision"] == self.revision, "revision mismatch");
        ensure!(
            self.pending_effect.is_null(),
            "reconcile the pending intent first"
        );
        ensure!(
            !self.has_claims(),
            "finish reservations before previewing revisions"
        );
        let full = args.get("tasks").is_some();
        let partial = !full && args.get("projects").is_some()
            || args.get("upsert").is_some()
            || args.get("remove").is_some();
        ensure!(full != partial, "provide tasks or a patch");
        let mut next = self.clone();
        let affected = if full {
            next.revise(args)?
        } else {
            next.patch(args)?
        };
        let mut added = Vec::new();
        let mut changed = Vec::new();
        let mut downstream = Vec::new();
        for id in &affected {
            match self.tasks.get(id) {
                None => added.push(id),
                Some(old)
                    if old != &next.tasks[id]
                        || self.registry_changed_for(&next, &next.tasks[id]) =>
                {
                    changed.push(id)
                }
                _ => downstream.push(id),
            }
        }
        let removed: Vec<_> = self
            .tasks
            .keys()
            .filter(|k| !next.tasks.contains_key(*k))
            .collect();
        // Keep all causal edges instead of enumerating exponentially many paths.
        let mut causes = BTreeMap::new();
        for id in &affected {
            let task = &next.tasks[id];
            let before = json!(self.tasks.get(id));
            let after = json!(task);
            let mut fields = BTreeMap::new();
            if let Some(old) = before.as_object() {
                let keys = old
                    .keys()
                    .chain(after.as_object().unwrap().keys())
                    .collect::<BTreeSet<_>>();
                for key in keys {
                    if before[key] != after[key] {
                        fields.insert(
                            key.clone(),
                            json!({"before":before[key],"after":after[key]}),
                        );
                    }
                }
            }
            let via: BTreeSet<_> = task
                .requires
                .iter()
                .chain(
                    task.dependencies
                        .iter()
                        .filter(|e| e.kind == "invalidating")
                        .map(|e| &e.id),
                )
                .filter(|k| affected.contains(*k))
                .collect();
            causes.insert(id,json!({"fields":fields,"via":via,
                "inherited_from":self.changed_ancestor(&next,task),"registry":self.registry_changed_for(&next,task)}));
        }
        let mut lost = BTreeMap::new();
        for id in affected.iter().chain(removed.iter().copied()) {
            if let Some(status) = self.status.get(id) {
                if status != "pending"
                    || self.progress.contains_key(id)
                    || self.evidence.contains_key(id)
                    || self.failures.contains_key(id)
                {
                    lost.insert(id,json!({"state":status,"steps":self.progress.get(id).map_or(0,|p|p.0),
                        "check_evidence":self.evidence.contains_key(id),"failed_checks":self.failures.get(id).copied().unwrap_or_default()}));
                }
            }
        }
        Ok(
            json!({"preview":true,"operation":if full {"revise"} else {"patch"},
            "projects":if next.mapped(){next.project_view(&json!(next.ready()?))}else{Value::Null},"causes":causes,"added":added,"removed":removed,"changed":changed,"indirect":downstream,
            "registry_changed":self.registry != next.registry,"policy":next.policy,
            "progress_at_risk":lost,"ready":next.ready()?}),
        )
    }

    pub(super) fn batch(&self, args: &Value) -> Result<Value> {
        let mut report = self.constrained_batch(args, 32, &BTreeSet::new())?;
        if args["profile"] == "portable" {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs();
            let expired: Vec<_> = self
                .claims
                .iter()
                .filter(|(_, c)| c.until <= now)
                .map(|(id, c)| json!({"id":id,"until":c.until,"next":"reconcile_before_takeover"}))
                .collect();
            report["expired_claims"] = json!(expired);
        }
        Ok(report)
    }

    fn constrained_batch(
        &self,
        args: &Value,
        workers: u64,
        unavailable: &BTreeSet<&str>,
    ) -> Result<Value> {
        let limit = bound(args, "limit", 4, 32)?.min(workers);
        let budget = bound(args, "effort_budget", u64::MAX, u64::MAX)?;
        let mut ranking = self.ranked()?;
        let project = args["project"].as_str();
        let phase = args
            .get("phase")
            .map(|p| p.as_str().context("invalid phase"))
            .transpose()?;
        if let Some(p) = phase {
            ensure!(self.phases.iter().any(|v| v == p), "unknown phase");
        }
        let matches = |id: &str| {
            project.is_none_or(|p| p == "*" || self.owner(id) == p)
                && phase.is_none_or(|p| self.tasks[id].phase == p)
        };
        ensure!(
            self.active.as_deref().is_none_or(matches),
            "another task active, finish or block it first"
        );
        ranking.retain(|r| matches(r["id"].as_str().unwrap()));
        match args.get("profile").map(Value::as_str) {
            None | Some(Some("default")) => {}
            Some(Some("portable")) => self.portable_rank(&mut ranking),
            Some(Some("shortest")) => {
                ranking.sort_by_key(|row| self.tasks[row["id"].as_str().unwrap()].effort)
            }
            Some(Some("critical")) => {
                ranking.sort_by_key(|row| std::cmp::Reverse(row["path_effort"].as_u64()))
            }
            _ => anyhow::bail!("unknown batch profile"),
        }
        self.select_batch(ranking, limit, budget, unavailable)
    }

    pub(super) fn can_reserve(&self, id: &str) -> Result<bool> {
        Ok(
            self.select_batch(vec![json!({"id":id})], 1, u64::MAX, &BTreeSet::new())?["ids"][0]
                == id,
        )
    }

    fn select_batch(
        &self,
        ranking: Vec<Value>,
        limit: u64,
        budget: u64,
        unavailable: &BTreeSet<&str>,
    ) -> Result<Value> {
        let mut ids = Vec::new();
        let mut blocked = BTreeMap::new();
        let mut skipped = Vec::new();
        let host = self
            .grant_machine
            .clone()
            .unwrap_or_else(super::capabilities::machine);
        let mut occupied: Vec<(&str, bool)> = self
            .claims
            .iter()
            .map(|(id, c)| (id.as_str(), c.machine.as_ref().is_none_or(|m| m == &host)))
            .collect();
        let mut effort: u64 = self
            .claims
            .keys()
            .map(|id| u64::from(self.tasks[id].effort))
            .sum();
        let mut tiers = BTreeMap::new();
        for id in self
            .active
            .iter()
            .map(String::as_str)
            .chain(ranking.iter().map(|r| r["id"].as_str().unwrap()))
        {
            let task = &self.tasks[id];

            let reason = if !self.pending_effect.is_null() {
                Some(json!({"reason":"pending_effect"}))
            } else if task.files.is_empty() {
                Some(json!({"reason":"missing_files"}))
            } else if task.files.iter().any(|s| scope(s).is_none()) {
                Some(json!({"reason":"unsafe_scope"}))
            } else if let Some(key) = task
                .exclusive()
                .chain(&task.shared_resources)
                .find(|key| unavailable.contains(key.as_str()))
            {
                Some(json!({"reason":"unavailable_resource","resource":key}))
            } else if u64::from(task.effort) > budget.saturating_sub(effort) {
                Some(json!({"reason":"effort_budget"}))
            } else if let Some(reason) = occupied
                .iter()
                .find_map(|(other, _)| task.relation_conflict(&self.tasks[*other]))
            {
                Some(reason)
            } else if let Some((path, owner)) = occupied.iter().find_map(|(other, _)| {
                task.file_conflict(&self.tasks[*other])
                    .map(|path| (path, *other))
            }) {
                Some(json!({"reason":"path_conflict","with":owner,"scope":path}))
            } else if let Some((key, owner)) = occupied.iter().find_map(|(other, same)| {
                task.conflict(&self.tasks[*other], *same)
                    .map(|key| (key, *other))
            }) {
                Some(json!({"reason":"resource_conflict","with":owner,"resource":key}))
            } else {
                None
            };
            if let Some(reason) = reason {
                skipped.push(id);
                blocked.insert(id, reason);
                if self.active.as_deref() == Some(id) {
                    break;
                }
                continue;
            }
            occupied.push((id, true));
            effort += u64::from(task.effort);
            tiers.insert(id, self.tier(task));
            ids.push(id);
            if ids.len() as u64 >= limit {
                break;
            }
        }
        Ok(
            json!({"ids":ids,"skipped":skipped,"reasons":blocked,"effort":effort,"tiers":tiers,"preview":true}),
        )
    }

    pub(super) fn waves(&self, args: &Value) -> Result<Value> {
        let limit = bound(args, "waves", 1, 100)?;
        let workers = bound(args, "workers", 32, 32)?;
        let mut unavailable = BTreeSet::new();
        if let Some(resources) = args.get("unavailable_resources") {
            for item in resources
                .as_array()
                .context("unavailable_resources must be an array")?
            {
                let key = item
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .context("expected nonempty resource name")?;
                ensure!(unavailable.insert(key), "duplicate unavailable resource");
            }
        }
        let mut forecast = self.clone();
        ensure!(
            !self.has_claims(),
            "finish reservations before forecasting waves"
        );
        let mut waves = Vec::new();
        let mut effort = 0u64;
        let mut stopped = Value::Null;
        for _ in 0..limit {
            let mut batch = forecast.constrained_batch(args, workers, &unavailable)?;
            let ids = batch["ids"].as_array().context("missing batch")?;
            if ids.is_empty() {
                stopped = batch["reasons"].take();
                break;
            }
            // One round per new wave. Resuming an active task alone costs no turn.
            if (forecast.policy == "adaptive" || args["profile"] == "portable")
                && ids.len() > usize::from(forecast.active.is_some())
            {
                for (candidate, _) in forecast.eligible() {
                    *forecast.age.entry(candidate).or_default() += 1;
                }
            }
            for id in ids {
                forecast
                    .status
                    .insert(id.as_str().unwrap().to_owned(), "verified".into());
            }
            forecast.active = None;
            effort += batch["effort"].as_u64().unwrap();
            waves.push(batch);
        }
        let mut remaining = BTreeMap::new();
        for (id, status) in &forecast.status {
            if status == "verified" {
                continue;
            }
            let waiting: Vec<_> = forecast.tasks[id]
                .requires
                .iter()
                .filter(|k| forecast.status[*k] != "verified")
                .collect();
            remaining.insert(id, json!({"state":status,"waiting_for":waiting}));
        }
        Ok(
            json!({"preview":true,"assumes_success":true,"waves":waves,"effort":effort,
            "remaining":remaining,"stopped":stopped,"limit_reached":waves.len() as u64==limit && !remaining.is_empty()}),
        )
    }
}

impl State {
    /// Build a reviewable, non-journaled proposal. Only infer paths explicitly
    /// marked with backticks, never probe the filesystem or execute draft text.
    pub(crate) fn draft(input: &Value) -> Result<Value> {
        let mut proposal = json!({"revision":0,"tasks":input["tasks"]});
        for field in ["policy", "registry"] {
            if let Some(v) = input.get(field) {
                proposal[field] = v.clone();
            }
        }
        let tasks = proposal["tasks"].as_array_mut().context("expected tasks")?;
        let mut ids: BTreeSet<_> = tasks
            .iter()
            .filter_map(|t| t["id"].as_str().map(String::from))
            .collect();
        let mut next = 1;
        let mut hints = Vec::new();
        for t in tasks {
            let objective = super::nonempty(t, "objective")?;
            let acceptance = super::nonempty(t, "acceptance")?;
            if t.get("id").is_none() {
                while !ids.insert(format!("T{next}")) {
                    next += 1;
                }
                t["id"] = json!(format!("T{next}"));
            }
            let mut inferred = Vec::new();
            let mut default = |key: &str, val: Value| {
                if t.get(key).is_none() {
                    t[key] = val;
                    inferred.push(key.to_string());
                }
            };
            default("phase", json!("development"));
            default("importance", json!(3));
            default("steps", json!([objective, format!("Verify {acceptance}")]));
            default("requires", json!([]));
            let paths: BTreeSet<_> = [&objective, &acceptance]
                .into_iter()
                .flat_map(|s| {
                    let parts: Vec<_> = s.split('`').collect();
                    parts[1..]
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|p| p[0])
                        .collect::<Vec<_>>()
                })
                .filter(|s| {
                    (s.contains('/') || s.contains('.'))
                        && !s.contains(char::is_whitespace)
                        && scope(s).is_some()
                })
                .collect();
            default("files", json!(paths));
            let count = |k: &str| t[k].as_array().map_or(0, Vec::len);
            let files = count("files");
            let links = count("requires") + count("uses");
            let risk = t["risk"].as_u64().unwrap_or(0);
            let uncertainty = t["uncertainty"].as_u64().unwrap_or(0);
            if t.get("difficulty").is_none() {
                let score = 1
                    + usize::from(files != 1)
                    + usize::from(files > 3)
                    + usize::from(links > 0)
                    + usize::from(uncertainty >= 3);
                t["difficulty"] = json!(score.max(risk as usize).min(5));
                inferred.push("difficulty".into());
            }
            hints.push(json!({"id":t["id"],"inferred":inferred,"file_count":files,
                "scope_unknown":files==0,"dependency_signals":links,"risk":risk,"uncertainty":uncertainty}));
        }
        let mut preview = State::default();
        preview.apply("plan", &proposal)?;
        for hint in &mut hints {
            let id = hint["id"].as_str().context("expected task ID")?;
            hint["effective_requires"] = json!(preview.tasks[id].requires);
        }
        Ok(json!({"preview":true,"plan":proposal,"review":hints,"ready":preview.ready()?}))
    }
}
