//! Portable implementation, separate evidence targets and advisory scheduling.
use super::*;
use std::path::Path;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Edge {
    pub(super) id: String,
    pub(super) kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    when: Option<bool>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Platforms {
    platforms: Value,
}

fn os(s: &str) -> bool {
    matches!(s, "linux" | "windows" | "macos")
}
pub(crate) fn machine() -> String {
    let value = ["SALEM_MACHINE_ID", "COMPUTERNAME", "HOSTNAME"]
        .into_iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|s| !s.trim().is_empty());
    value
        .map(|s| blake3::hash(s.as_bytes()).to_hex()[..16].to_owned())
        .unwrap_or_else(|| "local".into())
}
impl Platforms {
    fn names(&self) -> Result<Vec<String>> {
        if self.platforms == "any" {
            return Ok(vec![]);
        }
        let names: Vec<String> = serde_json::from_value(self.platforms.clone())?;
        ensure!(
            !names.is_empty() && names.iter().all(|p| os(p)),
            "expected any or a nonempty list of linux, windows, macos"
        );
        Ok(names)
    }
}
impl Task {
    pub(super) fn targets(&self) -> BTreeSet<String> {
        self.resources
            .iter()
            .filter(|r| os(r))
            .cloned()
            .chain(
                self.verification
                    .iter()
                    .flat_map(|p| p.names().unwrap_or_default()),
            )
            .collect()
    }
    pub(super) fn portable(&self) -> bool {
        self.execution.as_ref().is_none_or(|p| {
            p.platforms == "any"
                || p.platforms
                    .as_array()
                    .is_some_and(|a| a.iter().any(|x| x == std::env::consts::OS))
        })
    }
    pub(super) fn exclusive(&self) -> impl Iterator<Item = &String> {
        self.resources.iter().filter(|r| !os(r))
    }
    pub(super) fn deferred(&self, id: &str) -> bool {
        self.dependencies
            .iter()
            .any(|d| d.id == id && matches!(d.kind.as_str(), "integration" | "verification"))
    }
    pub(super) fn prepare(&mut self) -> Result<()> {
        let mut symbols = BTreeSet::new();
        for s in self.read_symbols.iter().chain(&self.write_symbols) {
            ensure!(
                !s.is_empty()
                    && s.trim() == s
                    && !s.chars().any(char::is_control)
                    && symbols.insert(s),
                "invalid or ambiguous symbol access"
            );
        }
        for p in self.execution.iter().chain(&self.verification) {
            p.names()?;
        }
        for f in &self.read_files {
            ensure!(
                adapt::safe(f)
                    && !self
                        .files
                        .iter()
                        .any(|s| planning::scope(s) == planning::scope(f)),
                "invalid or duplicate read path"
            );
            self.files.push(f.clone());
        }
        ensure!(
            self.shared_resources
                .iter()
                .all(|s| !s.trim().is_empty() && !self.resources.contains(s) && !os(s)),
            "invalid shared resource"
        );
        for d in &self.dependencies {
            ensure!(
                matches!(
                    d.kind.as_str(),
                    "hard"
                        | "verification"
                        | "integration"
                        | "soft"
                        | "conditional"
                        | "blocking"
                        | "related"
                        | "discovered"
                        | "duplicate"
                        | "superseding"
                        | "invalidating"
                        | "conflicting"
                        | "shared-context"
                ) && (d.kind == "conditional") == d.when.is_some(),
                "invalid dependency type or condition"
            );
            if matches!(d.kind.as_str(), "hard" | "blocking") || d.when == Some(true) {
                self.requires.push(d.id.clone())
            }
        }
        Ok(())
    }
}
impl State {
    pub(super) fn add_gates(&mut self) -> Result<()> {
        let ids: BTreeSet<_> = self.tasks.keys().cloned().collect();
        for t in self.tasks.values_mut() {
            let mut seen = BTreeSet::new();
            for d in &t.dependencies {
                ensure!(
                    ids.contains(&d.id) && d.id != t.id && seen.insert(&d.id),
                    "invalid typed dependency"
                );
                if matches!(d.kind.as_str(), "verification" | "integration") {
                    ensure!(
                        !t.requires.contains(&d.id),
                        "cannot weaken a hard dependency"
                    );
                    t.requires.push(d.id.clone());
                }
            }
        }
        Ok(())
    }
    pub(crate) fn can_execute(&self, id: &str) -> Result<()> {
        ensure!(
            self.tasks.get(id).context("unknown task")?.portable(),
            "execution platform unavailable"
        );
        Ok(())
    }
    pub(crate) fn guard(&self, op: &str, id: &str, base: &Path) -> Result<()> {
        ensure!(!self.contradiction(id), "unresolved intention conflict");
        if matches!(op, "verify" | "check") {
            ensure!(
                self.fidelity(base, id)["passed"] == true,
                "missing or failed fidelity evidence"
            );
        }
        let t = self.tasks.get(id).context("unknown task")?;
        for d in &t.dependencies {
            if d.kind == "integration"
                || d.kind == "verification" && matches!(op, "verify" | "check")
            {
                ensure!(
                    self.status[&d.id] == "verified",
                    "{} gate requires {}",
                    d.kind,
                    d.id
                );
            }
        }
        if matches!(op, "verify" | "check") && self.status[id] == "reported" {
            for platform in t.targets() {
                let proof = self
                    .proofs
                    .get(id)
                    .and_then(|m| m.get(&platform))
                    .with_context(|| {
                        format!("missing {platform} evidence: use attest or proof-import")
                    })?;
                ensure!(
                    proof["binding"] == self.binding(base, id)?,
                    "stale platform evidence"
                );
            }
        }
        Ok(())
    }
    fn binding(&self, base: &Path, id: &str) -> Result<String> {
        let task = &self.tasks[id];
        let files = if task.files.is_empty() {
            json!({})
        } else {
            offline::files(base, task)?
        };
        Ok(blake3::hash(
            json!([task, self.progress.get(id), self.report_keys.get(id), files])
                .to_string()
                .as_bytes(),
        )
        .to_hex()
        .to_string())
    }
    pub(crate) fn proof(&self, base: &Path, args: &Value, op: &str) -> Result<Value> {
        let id = nonempty(args, "id")?;
        let t = self.tasks.get(&id).context("unknown task")?;
        ensure!(
            self.status[&id] == "reported"
                || op == "proof-export" && self.status[&id] == "verified",
            "report completion first"
        );
        let platform = std::env::consts::OS;
        let binding = self.binding(base, &id)?;
        if op == "proof-export" {
            let proof = self
                .proofs
                .get(&id)
                .and_then(|m| m.get(platform))
                .context("attest here before exporting")?;
            ensure!(proof["binding"] == binding, "stale evidence");
            return Ok(proof.clone());
        }
        let proof = if op == "attest" {
            json!({"id":id,"platform":platform,"binding":binding,"evidence":nonempty(args,"evidence")?})
        } else {
            ensure!(
                args["approve"] == true,
                "review the peer evidence and explicitly approve it"
            );
            args["proof"].clone()
        };
        let target = nonempty(&proof, "platform")?;
        nonempty(&proof, "evidence")?;
        ensure!(
            proof["binding"] == binding && proof["id"] == id && t.targets().contains(&target),
            "wrong task, platform or stale proof"
        );
        Ok(json!({"id":id,"revision":args["revision"],"proof":proof}))
    }
    pub(super) fn record_proof(&mut self, args: &Value) -> Result<()> {
        let id = nonempty(args, "id")?;
        ensure!(
            self.status.get(&id).is_some_and(|s| s == "reported"),
            "report completion first"
        );
        self.proofs
            .entry(id)
            .or_default()
            .insert(nonempty(&args["proof"], "platform")?, args["proof"].clone());
        Ok(())
    }
    pub(crate) fn capabilities(&self) -> Value {
        let mut rows = json!({});
        for (id, t) in &self.tasks {
            let targets = t.targets();
            if targets.is_empty() && t.execution.is_none() && t.dependencies.is_empty() {
                continue;
            }
            let missing: Vec<_> = targets
                .iter()
                .filter(|p| !self.proofs.get(id).is_some_and(|m| m.contains_key(*p)))
                .collect();
            let waiting: Vec<_> = t
                .requires
                .iter()
                .filter(|k| self.status[*k] != "verified")
                .collect();
            let stage = match self.status[id].as_str() {
                "verified" => "verified",
                "reported" if !waiting.is_empty() => "blocked",
                "reported"
                    if missing.is_empty()
                        || missing.iter().any(|p| p.as_str() == std::env::consts::OS) =>
                {
                    "verifiable"
                }
                "reported" => "awaiting_platform",
                "pending"
                    if !t.portable()
                        || self.tracking.review.contains_key(id)
                        || waiting.iter().any(|d| !t.deferred(d)) =>
                {
                    "blocked"
                }
                "pending"
                    if targets.iter().any(|p| p != std::env::consts::OS) || !waiting.is_empty() =>
                {
                    "implementable"
                }
                "pending" => "ready",
                s => s,
            };
            rows[id] = json!({"state":stage,"waiting":waiting,"targets":targets,"missing":if stage=="verified"{vec![]}else{missing}});
        }
        json!({"os":std::env::consts::OS,"machine":machine(),"revision":self.revision,"tasks":rows})
    }
}

impl Task {
    pub(super) fn conflict<'a>(&'a self, other: &Task, same_machine: bool) -> Option<&'a str> {
        self.exclusive()
            .find(|s| {
                (same_machine || !matches!(s.as_str(), "gpu" | "native-editor"))
                    && (other.resources.contains(s) || other.shared_resources.contains(s))
            })
            .or_else(|| {
                self.shared_resources.iter().find(|s| {
                    other.resources.contains(s)
                        && (same_machine || !matches!(s.as_str(), "gpu" | "native-editor"))
                })
            })
            .map(String::as_str)
    }
    pub(super) fn file_conflict(&self, other: &Task) -> Option<String> {
        for a in &self.files {
            for b in &other.files {
                if self.read_files.contains(a) && other.read_files.contains(b) {
                    continue;
                }
                if let (Some(x), Some(y)) = (planning::scope(a), planning::scope(b)) {
                    if x.starts_with(&y) || y.starts_with(&x) {
                        return Some(y.to_string_lossy().into_owned());
                    }
                } else {
                    return Some(b.clone());
                }
            }
        }
        None
    }
}

impl State {
    pub(crate) fn optimize(&self, args: &Value) -> Result<Value> {
        let limits = json!({"limit":32});
        let current = self.batch(&limits)?;
        let mut counts = BTreeMap::<String, usize>::new();
        for t in self
            .tasks
            .values()
            .filter(|t| self.status[&t.id] == "pending")
        {
            for key in &t.requires {
                if !t.deferred(key) && self.status[key] != "verified" {
                    *counts.entry(key.clone()).or_default() += 1;
                }
            }
        }
        let mut hubs: Vec<_> = counts.into_iter().collect();
        hubs.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        let focus = args["id"]
            .as_str()
            .or_else(|| hubs.first().map(|x| x.0.as_str()));
        if let Some(id) = focus {
            ensure!(self.tasks.contains_key(id), "unknown task");
        }
        let mut changes = vec![];
        for original in &self.original {
            if self.status[&original.id] != "pending" {
                continue;
            }
            if let Some(id) = focus.filter(|id| original.requires.iter().any(|k| k == id)) {
                let mut t = original.clone();
                t.requires.retain(|k| k != id);
                t.dependencies.push(Edge {
                    id: id.into(),
                    kind: "verification".into(),
                    when: None,
                });
                changes.push(t);
            }
        }
        let mut proposal = Value::Null;
        let mut estimate = current["ids"].clone();
        if !changes.is_empty() && !self.has_claims() && self.active.is_none() {
            let mut trial = self.clone();
            let mut patch = json!({"revision":self.revision,"upsert":changes});
            if let Some(plan) = args.get("plan_id") {
                patch["plan_id"] = plan.clone();
            }
            if trial.patch(&patch).is_ok() {
                estimate = trial.batch(&limits)?["ids"].clone();
                proposal = patch;
            }
        }
        Ok(
            json!({"preview":true,"revision":self.revision,"focus":focus,"bottlenecks":hubs,"current":current,"estimated_ids":estimate,"estimated_parallel":estimate.as_array().map(Vec::len),"proposal":proposal,"review":"Keep genuine prerequisites hard. Review each proposed verification gate with preview before patch. Consider splitting hubs and marking read-only files or shared resources explicitly."}),
        )
    }
}
