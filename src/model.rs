#[path = "adapt.rs"]
mod adapt;
#[path = "advanced.rs"]
mod advanced;
#[path = "baselines.rs"]
mod baselines;
#[path = "capabilities.rs"]
pub(crate) mod capabilities;
#[path = "check.rs"]
pub(crate) mod check;
#[path = "claims.rs"]
mod claims;
#[path = "constraints.rs"]
mod constraints;
#[path = "decisions.rs"]
mod decisions;
#[path = "fidelity.rs"]
mod fidelity;
#[path = "handoffs.rs"]
mod handoffs;
#[path = "intentions.rs"]
mod intentions;
#[path = "relations.rs"]
mod relations;

#[path = "classification.rs"]
mod classification;
#[path = "knowledge.rs"]
mod knowledge;
#[path = "merge.rs"]
mod merge;
#[path = "offline.rs"]
mod offline;
#[path = "pipeline.rs"]
mod pipeline;
#[path = "planning.rs"]
mod planning;
#[path = "policy.rs"]
mod policy;
#[path = "preflight.rs"]
mod preflight;
#[path = "recalculate.rs"]
mod recalculate;

#[path = "projects.rs"]
mod projects;
#[path = "recovery.rs"]
mod recovery;
#[path = "releases.rs"]
mod releases;
#[path = "source.rs"]
pub(crate) mod source;
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Task {
    id: String,
    phase: String,
    objective: String,
    acceptance: String,
    steps: Vec<String>,
    requires: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    dependencies: Vec<capabilities::Edge>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    shared_resources: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    read_files: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    read_symbols: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    write_symbols: Vec<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    execution: Option<capabilities::Platforms>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    routing: crate::routing::Policy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    verification: Option<capabilities::Platforms>,
    importance: u8,
    difficulty: u8,
    #[serde(default)]
    check: Option<String>,
    #[serde(default)]
    urgency: u8,
    #[serde(default)]
    risk: u8,
    #[serde(default)]
    uncertainty: u8,
    #[serde(default)]
    milestones: Vec<String>,
    #[serde(default)]
    requirements: Vec<String>,
    #[serde(default)]
    decisions: Vec<String>,
    #[serde(default)]
    parent: Option<String>,
    #[serde(default = "unit_effort")]
    effort: u32,
    #[serde(default)]
    provides: Vec<String>,
    #[serde(default)]
    uses: Vec<String>,
    #[serde(default)]
    constraints: Vec<String>,
    #[serde(default)]
    files: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    resources: Vec<String>,
    #[serde(default)]
    forbid_imports: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin: Option<Value>,
}

fn unit_effort() -> u32 {
    1
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct State {
    #[serde(skip)]
    pub(crate) replay_choice: Option<String>,
    #[serde(skip)]
    pub(crate) grant_machine: Option<String>,
    #[serde(default)]
    tracking: adapt::Tracking,
    #[serde(default)]
    claims: BTreeMap<String, claims::Claim>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    projects: BTreeMap<String, projects::Project>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    project_owners: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    proofs: BTreeMap<String, BTreeMap<String, Value>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    report_keys: BTreeMap<String, String>,
    #[serde(default)]
    roadmap: releases::Roadmap,
    import_base: Vec<Task>,
    registry: Value,
    #[serde(skip)]
    pub(crate) legacy_registry_reset: bool,
    original: Vec<Task>,
    pending_effect: Value,
    effects: BTreeSet<String>,
    pub lease_until: Option<u64>,
    failures: BTreeMap<String, u32>,
    evidence: BTreeMap<String, Value>,
    imported: Option<(usize, String)>,
    policy: String,
    phases: Vec<String>,
    // Required so snapshots predating parallel age are rebuilt from the journal.
    parallel_age: BTreeMap<String, u64>,
    age: BTreeMap<String, u64>,
    worker: Option<String>,
    groups: BTreeSet<String>,
    requests: BTreeMap<String, String>,
    tasks: BTreeMap<String, Task>,
    status: BTreeMap<String, String>,
    progress: BTreeMap<String, (usize, String)>,
    active: Option<String>,
    pub revision: usize,
    #[serde(default)]
    pub(crate) schema: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    handoffs: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    points: BTreeMap<String, BTreeMap<String, Value>>,
    #[serde(default)]
    intentions: intentions::Intentions,
    pub digest: String,
}

fn nonempty(v: &Value, k: &str) -> Result<String> {
    Ok(v[k]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| anyhow::anyhow!("missing {k}"))?
        .to_owned())
}

impl State {
    fn new_report(&mut self, id: &str) {
        self.proofs.remove(id);
        if !self.tasks[id].targets().is_empty() || self.applicable(id).next().is_some() {
            self.report_keys.insert(id.to_owned(), self.digest.clone());
        }
    }
    fn plan(&mut self, v: &Value) -> Result<()> {
        ensure!(self.tasks.is_empty(), "plan already exists");
        let tasks: Vec<Task> = serde_json::from_value(v["tasks"].clone())?;
        ensure!(!tasks.is_empty(), "empty plan");
        self.map_projects(v, &tasks)?;
        self.contracts(v, &tasks)?;
        for task in &tasks {
            crate::routing::validate(&task.routing)?;
        }
        self.configure(v, &tasks)?;
        for mut t in tasks {
            t.prepare()?;
            ensure!(
                !t.id.is_empty()
                    && t.id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)),
                "invalid ID"
            );
            ensure!(
                !t.steps.is_empty() && t.steps.iter().all(|s| !s.trim().is_empty()),
                "invalid steps"
            );
            ensure!(
                [&t.phase, &t.objective, &t.acceptance]
                    .iter()
                    .all(|s| !s.trim().is_empty()),
                "incomplete contract"
            );
            ensure!(
                (1..=5).contains(&t.importance) && (1..=5).contains(&t.difficulty),
                "score outside 1..5"
            );
            ensure!(
                t.requires.iter().collect::<BTreeSet<_>>().len() == t.requires.len(),
                "duplicate prerequisite"
            );
            self.status.insert(t.id.clone(), "pending".into());
            ensure!(self.tasks.insert(t.id.clone(), t).is_none(), "duplicate ID");
        }
        let mut producers = BTreeMap::new();
        let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for t in self.tasks.values() {
            ensure!(
                t.check
                    .as_ref()
                    .is_none_or(|name| !name.is_empty() && !t.files.is_empty()),
                "checks require an ID and inputs"
            );
            ensure!(
                t.resources.iter().all(|key| !key.is_empty()
                    && key.trim() == key
                    && !key.chars().any(char::is_control)),
                "invalid resource name"
            );
            ensure!(t.effort > 0, "zero effort");
            ensure!(
                t.forbid_imports
                    .iter()
                    .all(|s| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_')),
                "expected import identifiers"
            );
            for symbol in &t.provides {
                ensure!(
                    !symbol.trim().is_empty()
                        && producers.insert(symbol.clone(), t.id.clone()).is_none(),
                    "empty or duplicate producer"
                );
            }
            if let Some(parent) = &t.parent {
                ensure!(self.tasks.contains_key(parent), "unknown parent {parent}");
                children
                    .entry(parent.clone())
                    .or_default()
                    .push(t.id.clone());
                self.groups.insert(parent.clone());
            }
        }
        for t in self.tasks.values_mut() {
            for symbol in &t.uses {
                let id = producers
                    .get(symbol)
                    .ok_or_else(|| anyhow::anyhow!("no producer for {symbol}"))?;
                if id != &t.id && !t.requires.contains(id) {
                    t.requires.push(id.clone());
                }
            }
        }
        // Inherit external prerequisites before adding bottom-up integration gates.
        let mut parents: Vec<_> = self
            .tasks
            .values()
            .filter(|t| t.parent.is_none())
            .map(|t| t.id.clone())
            .collect();
        let mut visited = 0;
        while let Some(id) = parents.pop() {
            visited += 1;
            if let Some(ids) = children.get(&id) {
                let inherited = self.tasks[&id].requires.clone();
                for child in ids {
                    let t = self.tasks.get_mut(child).expect("indexed child");
                    for r in &inherited {
                        if !ids.contains(r) && !t.requires.contains(r) {
                            t.requires.push(r.clone());
                        }
                    }
                    parents.push(child.clone());
                }
                let parent = self.tasks.get_mut(&id).expect("indexed parent");
                for child in ids {
                    if !parent.requires.contains(child) {
                        parent.requires.push(child.clone());
                    }
                }
            }
        }
        ensure!(visited == self.tasks.len(), "parent cycle");
        self.gates()?;
        self.add_gates()?;
        self.order()?;
        if v.get("releases").is_some() {
            self.delivery("release-set", v)?;
        }
        Ok(())
    }

    fn order(&self) -> Result<Vec<String>> {
        let mut count = BTreeMap::new();
        let mut followers: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        let mut ready = BTreeSet::new();
        for t in self.tasks.values() {
            count.insert(t.id.as_str(), t.requires.len());
            if t.requires.is_empty() {
                ready.insert(t.id.as_str());
            }
            for id in &t.requires {
                ensure!(self.tasks.contains_key(id), "unknown prerequisite {id}");
                followers.entry(id.as_str()).or_default().push(&t.id);
            }
        }
        let mut out = Vec::new();
        while let Some(id) = ready.pop_first() {
            out.push(id.to_owned());
            if let Some(ids) = followers.get(id) {
                for &next in ids {
                    let n = count.get_mut(next).expect("indexed follower");
                    *n -= 1;
                    if *n == 0 {
                        ready.insert(next);
                    }
                }
            }
        }
        ensure!(out.len() == self.tasks.len(), "dependency cycle");
        Ok(out)
    }

    fn affected(&self, id: String) -> Result<BTreeSet<String>> {
        ensure!(self.tasks.contains_key(&id), "unknown task");
        let mut ids = BTreeSet::from([id]);
        self.propagate(&mut ids);
        Ok(ids)
    }

    fn tier(&self, task: &Task) -> &'static str {
        let failures = self.failures.get(&task.id).copied().unwrap_or_default();
        match task.difficulty.saturating_add((failures.min(2) * 2) as u8) {
            1 | 2 => "small",
            3 => "medium",
            _ => "review",
        }
    }

    fn context(&self, id: &str) -> Result<Value> {
        let task = self
            .tasks
            .get(id)
            .ok_or_else(|| anyhow::anyhow!("unknown task"))?;
        let (step, note) = self.progress.get(id).cloned().unwrap_or_default();
        let mut ancestors = Vec::new();
        let mut parent = task.parent.as_ref();
        while let Some(key) = parent {
            let t = &self.tasks[key];
            ancestors.push(json!({"id":key,"constraints":t.constraints,"objective":t.objective}));
            parent = t.parent.as_ref();
        }
        let mut data = json!(task);
        if self.mapped() {
            data["project"] = json!(self.owner(id));
        }
        if let Some(review) = self.tracking.review.get(id) {
            data["needs_review"] = json!(review);
        }
        if let Some(claim) = self.claims.get(id) {
            data["claim"] = json!(claim);
        }
        data["ancestors"] = json!(ancestors);
        data["step"] = json!(step);
        let failures = self.failures.get(id).copied().unwrap_or_default();
        data["failed_checks"] = json!(failures);
        data["last_check"] = json!(self.evidence.get(id));
        data["note"] = json!(note);
        data["state"] = json!(self.status[id]);
        data["integration"] = json!(self.groups.contains(id));
        data["tier"] = json!(self.tier(task));
        Ok(data)
    }

    fn queue(&self, args: &Value) -> Result<Value> {
        let limit = args["limit"].as_u64().unwrap_or(20);
        ensure!((1..=200).contains(&limit), "limit outside 1..200");
        let start = usize::try_from(args["offset"].as_u64().unwrap_or(0))?;
        let mut rows = Vec::new();
        let mut lines = Vec::new();
        for t in self.tasks.values().skip(start).take(limit as usize) {
            let status = &self.status[&t.id];
            rows.push(json!({"id":t.id,"state":status,"importance":t.importance,"difficulty":t.difficulty}));
            let id = if matches!(t.id.as_str(), "null" | "true" | "false")
                || !t.id.starts_with(|c: char| c.is_ascii_alphabetic())
            {
                serde_json::to_string(&t.id)?
            } else {
                t.id.clone()
            };
            lines.push(format!("  {id},{status},{},{}", t.importance, t.difficulty));
        }
        let end = start.saturating_add(rows.len());
        let mut toon = format!("tasks[{}]{{id,state,importance,difficulty}}:", rows.len());
        for line in lines {
            toon.push('\n');
            toon.push_str(&line);
        }
        let encoding = args["format"].as_str().unwrap_or("auto");
        ensure!(
            matches!(encoding, "json" | "toon" | "auto" | "tokens"),
            "unknown encoding"
        );
        let costs = if encoding == "tokens" {
            Some((
                source::tokens(&serde_json::to_string(&toon)?),
                source::tokens(&serde_json::to_string(&rows)?),
            ))
        } else {
            None
        };
        let compact = costs.is_some_and(|(a, b)| a < b)
            || encoding == "toon"
            || (encoding == "auto"
                && serde_json::to_vec(&toon)?.len() < serde_json::to_vec(&rows)?.len());
        let (format, data) = if compact {
            ("toon", json!(toon))
        } else {
            ("json", json!(rows))
        };
        Ok(
            json!({"format":format,"rows":data,"row_tokens":costs.map(|(a,b)|a.min(b)),"total":self.tasks.len(),"next_offset":(end<self.tasks.len()).then_some(end)}),
        )
    }

    pub fn inspect(&self, op: &str, args: &Value) -> Result<Value> {
        let mut data = match op {
            "batch" => self.batch(args)?,
            "preview" => self.preview_change(args)?,
            "simulate" if args.get("waves").is_some() => self.waves(args)?,
            "queue" => self.queue(args)?,
            "context" => self.context(&nonempty(args, "id")?)?,
            "impact" => self.impact_report(nonempty(args, "id")?)?,
            "simulate" => {
                let order = self.order()?;
                let ranking = self.rank_order(&order);
                let ready: Vec<_> = ranking.iter().map(|row| &row["id"]).collect();
                json!({"policy":self.policy,"ranking":ranking,"order":order,"ready":ready})
            }
            _ => return self.summary(),
        };
        data["revision"] = json!(self.revision);
        if let Some(limit) = args.get("budget_bytes") {
            ensure!(
                data.to_string().len() as u64 <= limit.as_u64().unwrap_or(0),
                "mandatory context exceeds budget"
            );
        }
        Ok(data)
    }

    fn ready(&self) -> Result<Vec<String>> {
        Ok(self
            .ranked()?
            .into_iter()
            .map(|row| row["id"].as_str().unwrap().to_string())
            .collect())
    }

    fn eligible(&self) -> Vec<(String, u64)> {
        let mut ready = Vec::new();
        let mut unlocks = BTreeMap::new();
        for t in self.tasks.values() {
            if self.status[&t.id] != "pending"
                || self.tracking.review.contains_key(&t.id)
                || self.contradiction(&t.id)
            {
                continue;
            }
            // Only a single outstanding prerequisite can immediately unlock this task.
            let mut missing = t
                .requires
                .iter()
                .filter(|id| self.status[*id] != "verified" && !t.deferred(id));
            match missing.next() {
                None => ready.push(&t.id),
                Some(id) if missing.next().is_none() => *unlocks.entry(id).or_insert(0) += 1,
                Some(_) => {}
            }
        }
        ready
            .into_iter()
            .map(|id| (id.clone(), unlocks.get(id).copied().unwrap_or_default()))
            .collect()
    }

    #[cfg(test)]
    fn eligible_sql(&self) -> Result<Vec<(String, u64)>> {
        let db = rusqlite::Connection::open_in_memory()?;
        db.execute_batch(include_str!("schema.sql"))?;
        for t in self.tasks.values() {
            db.execute(
                "INSERT INTO task VALUES (?1,?2,?3)",
                rusqlite::params![t.id, t.importance, self.status[&t.id]],
            )?;
        }
        for t in self.tasks.values() {
            for id in &t.requires {
                db.execute(
                    "INSERT INTO dependency VALUES (?1,?2)",
                    rusqlite::params![t.id, id],
                )?;
            }
        }
        let mut query = db.prepare("SELECT id,unlocks FROM ranked")?;
        let rows = query.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        rows.map(|row| {
            let (id, unlocks) = row?;
            Ok((id, u64::try_from(unlocks)?))
        })
        .collect()
    }

    pub fn apply(&mut self, op: &str, v: &Value) -> Result<()> {
        self.apply_at(op, v, 0)
    }

    pub(crate) fn apply_at(&mut self, op: &str, v: &Value, now: u64) -> Result<()> {
        if let Some(value) = v.get("operation_id") {
            let key = value
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| anyhow::anyhow!("invalid operation_id"))?;
            let request_op = if op == "_defer" { "next" } else { op };
            let mut request = std::borrow::Cow::Borrowed(v);
            if op == "release-record" {
                request
                    .to_mut()
                    .as_object_mut()
                    .context("expected object")?
                    .remove("snapshot");
            }
            let fingerprint = blake3::hash(json!([request_op, request]).to_string().as_bytes())
                .to_hex()
                .to_string();
            if let Some(old) = self.requests.get(key) {
                ensure!(old == &fingerprint, "operation_id conflict");
                return Ok(());
            }
            self.requests.insert(key.to_owned(), fingerprint);
        }
        ensure!(
            v["revision"].as_u64() == Some(self.revision as u64),
            "revision mismatch"
        );
        let batch_steps = matches!(op, "progress" | "finish");
        let op = match op {
            "finish" => "complete",
            "progress" => "checkpoint",
            other => other,
        };
        if !self.pending_effect.is_null() {
            ensure!(
                matches!(op, "takeover" | "reconcile" | "next"),
                "reconcile the pending intent first"
            );
        }
        if matches!(
            op,
            "intent" | "reconcile" | "next" | "block" | "checkpoint" | "complete"
        ) && self.worker.is_some()
        {
            ensure!(
                self.worker.as_deref() == v["worker"].as_str(),
                "active work belongs to another worker"
            );
        }
        if self.has_claims() {
            ensure!(
                matches!(
                    op,
                    "claim"
                        | "_wave"
                        | "checkpoint"
                        | "block"
                        | "complete"
                        | "takeover"
                        | "verify"
                        | "intention"
                        | "handoff"
                        | "_checked"
                        | "unblock"
                        | "resolve"
                ),
                "finish or block reservations first"
            );
        }
        match op {
            "intention" => self.record_intention(v)?,
            "handoff" => self.handoff(v, now)?,
            "_wave" => {
                ensure!(
                    (!self.has_claims() || self.mapped()) && self.active.is_none(),
                    "work already active"
                );
                let grants = v["grants"].as_array().context("missing grants")?;
                ensure!((1..=32).contains(&grants.len()), "invalid batch");
                for grant in grants {
                    self.reserve("claim", grant, now)?;
                    self.parallel_age.remove(nonempty(grant, "id")?.as_str());
                }
                for (other, _) in self.eligible() {
                    *self.parallel_age.entry(other).or_default() += 1;
                }
            }
            "release-set" | "release-record" => {
                if !self.delivery(op, v)? {
                    return Ok(());
                }
            }
            "claim" => {
                self.reserve(op, v, now)?;
                self.parallel_age.remove(nonempty(v, "id")?.as_str());
                for (other, _) in self.eligible() {
                    *self.parallel_age.entry(other).or_default() += 1;
                }
            }
            "takeover" if self.has_claims() => self.reserve(op, v, now)?,
            "_proof" => self.record_proof(v)?,
            "_report" => self.accept_report(v)?,
            "_defer" => ensure!(self.must_defer(), "invalid deferred claim"),
            "refresh" => {
                ensure!(
                    self.active.is_none(),
                    "finish or block active work before external refresh"
                );
            }
            "resolve" => self.resolve(v)?,
            "patch" => {
                self.patch(v)?;
            }
            "intent" | "reconcile" => self.intent(op, v)?,
            "revise" => {
                self.revise(v)?;
            }
            "takeover" => {
                ensure!(self.active.is_some(), "nothing to reclaim");
                nonempty(v, "note")?;
                self.worker = Some(nonempty(v, "worker")?);
            }
            "plan" => {
                self.plan(v)?;
                if v.get("import_digest").is_some() {
                    self.import_base = self.original.clone();
                }
                self.imported = v["import_digest"]
                    .as_str()
                    .map(|s| (self.revision + 1, s.to_owned()));
            }
            "_merged" => {
                self.revise(v)?;
                self.import_base = serde_json::from_value(v["baseline"].clone())?;
            }
            "rollback" => {
                let digest = nonempty(v, "digest")?;
                ensure!(
                    self.imported.as_ref() == Some(&(self.revision, digest)),
                    "only an unchanged import can be rolled back"
                );
                let fresh = Self {
                    revision: self.revision,
                    digest: self.digest.clone(),
                    requests: std::mem::take(&mut self.requests),
                    ..Self::default()
                };
                *self = fresh;
            }
            "invalidate" => {
                let note = nonempty(v, "note")?;
                for id in self.affected(nonempty(v, "id")?)? {
                    if self.active.as_ref() == Some(&id) {
                        self.active = None;
                        self.worker = None;
                    }
                    if self.status[&id] != "blocked" {
                        self.status.insert(id.clone(), "pending".into());
                    }
                    self.evidence.remove(&id);
                    self.handoffs.remove(&id);
                    self.points.remove(&id);
                    self.progress.insert(id, (0, note.clone()));
                }
            }
            "next" => {
                if self.active.is_some() {
                    return Ok(());
                }
                let (ready, id) = if let Some(selected) = self.replay_choice.take() {
                    let ready: Vec<String> =
                        self.eligible().into_iter().map(|pair| pair.0).collect();
                    ensure!(ready.contains(&selected), "ineligible saved choice");
                    (ready, selected)
                } else {
                    let ready = self.ready()?;
                    ensure!(
                        !ready.is_empty() || self.tracking.review.is_empty(),
                        "review required, inspect needs_review in status"
                    );
                    let id = ready.first().context("no eligible task")?.clone();
                    (ready, id)
                };
                for candidate in ready {
                    *self.age.entry(candidate).or_default() += 1;
                }
                self.age.remove(&id);
                self.parallel_age.remove(&id);
                if v.get("worker").is_some() {
                    self.worker = Some(nonempty(v, "worker")?);
                }
                self.status.insert(id.clone(), "running".into());
                self.active = Some(id);
            }
            "_checked" => {
                self.require_handoffs(&nonempty(v, "id")?)?;
                let id = nonempty(v, "id")?;
                ensure!(
                    self.status.get(&id).is_some_and(|s| s == "reported"),
                    "check requires a report"
                );
                if v["result"]["passed"] == true {
                    self.status.insert(id.clone(), "verified".to_owned());
                }
                if v["result"]["passed"] == true {
                    self.failures.remove(&id);
                } else {
                    *self.failures.entry(id.clone()).or_default() += 1;
                }
                self.evidence.insert(id, v["result"].clone());
            }
            "verify" | "unblock" => {
                let id = nonempty(v, "id")?;
                let (from, to) = if op == "verify" {
                    self.require_handoffs(&id)?;
                    ("reported", "verified")
                } else {
                    ("blocked", "pending")
                };
                ensure!(
                    self.status.get(&id).map(String::as_str) == Some(from),
                    "invalid transition"
                );
                nonempty(v, "evidence")?;
                ensure!(
                    op != "verify" || self.tasks[&id].check.is_none(),
                    "task requires a trusted check"
                );
                self.status.insert(id, to.into());
            }
            "checkpoint" | "block" | "complete" => {
                let id = if self.has_claims() {
                    self.owned_step(op, v, now)?
                } else {
                    let id = self.active.clone().context("no active task")?;
                    ensure!(
                        v.get("id").is_none_or(|given| given == &id),
                        "active task mismatch"
                    );
                    id
                };
                let p = self.progress.entry(id.clone()).or_default();
                let total = self.tasks[&id].steps.len();
                if batch_steps {
                    if let Some(steps) = v.get("steps") {
                        let steps = steps.as_array().context("steps must be an array")?;
                        ensure!(
                            !steps.is_empty() && v.get("step").is_none(),
                            "expected one nonempty step batch"
                        );
                        for item in steps {
                            ensure!(
                                p.0 < total && item["step"].as_u64() == Some((p.0 + 1) as u64),
                                "expected next step"
                            );
                            *p = (p.0 + 1, nonempty(item, "note")?);
                        }
                    } else if op == "complete" {
                        ensure!(v.get("step").is_none(), "use steps for partial evidence");
                        ensure!(
                            self.tasks[&id].check.is_none() || p.0 == total,
                            "explicit check requires step evidence"
                        );
                        p.0 = total;
                    }
                }
                if op == "checkpoint" && !(batch_steps && v.get("steps").is_some()) {
                    ensure!(
                        v["step"].as_u64() == Some((p.0 + 1) as u64) && p.0 < total,
                        "expected next step"
                    );
                    *p = (p.0 + 1, nonempty(v, "note")?);
                } else if op != "checkpoint" {
                    let status = if op == "complete" {
                        ensure!(p.0 == total, "unfinished steps");
                        p.1 = nonempty(v, "evidence")?;
                        "reported"
                    } else {
                        p.1 = nonempty(v, "note")?;
                        "blocked"
                    };
                    if status == "reported" {
                        self.new_report(&id);
                    }
                    self.status.insert(id, status.into());
                    self.active = None;
                    self.worker = None;
                }
            }
            _ => bail!("unknown operation"),
        }
        if self.active.is_none() || op == "takeover" {
            self.lease_until = None;
        }
        self.revision += 1;
        Ok(())
    }

    pub fn summary(&self) -> Result<Value> {
        let active = self
            .active
            .as_deref()
            .map(|id| self.context(id))
            .transpose()?;
        let mut total = 0u64;
        let mut verified = 0u64;
        let mut steps = 0;
        let mut done = 0;
        for t in self.tasks.values() {
            if self.groups.contains(&t.id) {
                continue;
            }
            total += u64::from(t.effort);
            steps += t.steps.len();
            done += self.progress.get(&t.id).map_or(0, |p| p.0);
            if self.status[&t.id] == "verified" {
                verified += u64::from(t.effort);
            }
        }
        let mut summary = json!({"revision":self.revision,"active":active,"ready":self.ready()?,
            "pending_effect":self.pending_effect,"lease_until":self.lease_until,"policy":self.policy,"worker":self.worker,"milestones":self.milestones(),
            "progress":{"total_effort":total,"verified_effort":verified,"total_steps":steps,"recorded_steps":done},
            "complete":!self.tasks.is_empty() && self.status.values().all(|s|s=="verified"),
            "reported":self.status.values().filter(|s|s.as_str()=="reported").count(),
            "states":self.status});
        if !self.handoffs.is_empty() {
            summary["handoffs"] = json!(self.handoffs);
        }
        if self.has_claims() {
            summary["claims"] = json!(self.claims);
        }
        if !self.tracking.review.is_empty() {
            summary["needs_review"] = json!(self.tracking.review);
        }
        if !self.proofs.is_empty() {
            summary["platform_evidence"] = json!(self.proofs);
        }
        if self.mapped() {
            summary["projects"] = self.project_view(&summary["ready"]);
        }
        Ok(summary)
    }
}

/// Project a successful reply only after durable storage. Unknown fields are
/// preserved so new diagnostics cannot silently disappear in compact mode.
pub(crate) fn present(op: &str, mut reply: Value, compact: bool) -> Value {
    if !compact
        || !matches!(
            op,
            "checkpoint"
                | "complete"
                | "block"
                | "next"
                | "claim"
                | "verify"
                | "unblock"
                | "progress"
                | "finish"
                | "start"
                | "resume"
        )
    {
        return reply;
    }
    let Some(map) = reply.as_object_mut() else {
        return reply;
    };
    for field in [
        "states",
        "milestones",
        "policy",
        "progress",
        "reported",
        "worker",
    ] {
        map.remove(field);
    }
    if !matches!(op, "next" | "claim" | "start" | "resume") {
        map.remove("active");
        map.remove("claims");
    }
    if matches!(op, "progress" | "checkpoint") {
        map.remove("ready");
        map.remove("complete");
    }
    for field in ["lease_until", "pending_effect", "linked_tasks"] {
        if map
            .get(field)
            .is_some_and(|v| v.is_null() || v.as_array().is_some_and(Vec::is_empty))
        {
            map.remove(field);
        }
    }
    map.insert("ok".into(), json!(true));
    reply
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str) -> Value {
        json!({"id":id, "phase":"foundation", "objective":"Implement contract",
               "acceptance":"All contract tests pass", "steps":["Run tests"],
               "requires":[], "importance":3, "difficulty":2})
    }

    #[test]
    fn eligibility_matches_sql_for_every_diamond_state() -> Result<()> {
        let mut tasks = ["A", "B", "C", "D"].map(task);
        tasks[1]["requires"] = json!(["A"]);
        tasks[2]["requires"] = json!(["A"]);
        tasks[3]["requires"] = json!(["B", "C"]);
        let mut state = State::default();
        state.apply("plan", &json!({"revision":0,"tasks":tasks}))?;
        let statuses = ["pending", "running", "reported", "verified", "blocked"];
        for mut code in 0..statuses.len().pow(4) {
            for status in state.status.values_mut() {
                *status = statuses[code % statuses.len()].into();
                code /= statuses.len();
            }
            let mut expected = state.eligible_sql()?;
            expected.sort();
            assert_eq!(state.eligible(), expected, "{:?}", state.status);
        }
        Ok(())
    }

    #[test]
    fn planned_symbols_create_edges_and_cycles_are_rejected() {
        let mut producer = task("P");
        let mut consumer = task("C");
        producer["provides"] = json!(["Render"]);
        consumer["uses"] = json!(["Render"]);
        let plan = json!({"revision":0,"tasks":[consumer,producer]});
        let mut s = State::default();
        s.apply("plan", &plan).unwrap();
        assert_eq!(s.ready().unwrap(), vec!["P"]);
        producer["requires"] = json!(["C"]);
        let cycle = json!({"revision":0,"tasks":[consumer,producer]});
        assert!(State::default().apply("plan", &cycle).is_err());
    }

    #[test]
    fn a_report_is_not_verification() {
        let mut s = State::default();
        s.apply("plan", &json!({"revision":0,"tasks":[task("A")]}))
            .unwrap();
        s.apply("next", &json!({"revision":1})).unwrap();
        let step = json!({"revision":2,"operation_id":"first","step":1,"note":"done"});
        s.apply("checkpoint", &step).unwrap();
        s.apply("checkpoint", &step).unwrap();
        assert_eq!(s.revision, 3);
        s.apply("complete", &json!({"revision":3,"evidence":"log"}))
            .unwrap();
        assert_eq!(s.summary().unwrap()["complete"], false);
        s.apply(
            "verify",
            &json!({"revision":4,"id":"A","evidence":"reviewed"}),
        )
        .unwrap();
        assert_eq!(s.summary().unwrap()["complete"], true);
    }
}
