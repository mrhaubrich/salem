//! Delivery groups are independent of scheduling phases. Only journal mutations
//! persist definitions and manual receipts. Filesystem evidence is read at query time.
use super::*;
use std::path::Path;

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Roadmap {
    entries: Vec<Release>,
    history: Vec<Value>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Release {
    id: String,
    objective: String,
    version: Option<String>,
    milestones: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    optional: Vec<String>,
    #[serde(default)]
    gates: BTreeMap<String, String>,
    #[serde(default)]
    requires: Vec<String>,
}

impl Release {
    fn required(&self) -> BTreeSet<&String> {
        self.milestones
            .values()
            .flatten()
            .chain(self.gates.values())
            .collect()
    }
}

impl Roadmap {
    pub(super) fn validate(&self, tasks: &BTreeMap<String, Task>) -> Result<()> {
        let mut seen = BTreeSet::new();
        for r in &self.entries {
            ensure!(
                !r.id.trim().is_empty()
                    && !r.objective.trim().is_empty()
                    && r.version.as_ref().is_none_or(|v| !v.trim().is_empty()),
                "invalid release"
            );
            ensure!(
                r.requires.iter().all(|id| seen.contains(id)) && seen.insert(r.id.clone()),
                "duplicate release, cycle or missing earlier prerequisite"
            );
            ensure!(
                !r.milestones.is_empty()
                    && r.milestones.iter().all(|(k, v)| !k.trim().is_empty()
                        && !v.is_empty()
                        && v.iter().collect::<BTreeSet<_>>().len() == v.len()),
                "invalid milestone"
            );
            let required = r.required();
            ensure!(
                r.gates.keys().all(|k| !k.trim().is_empty())
                    && required.iter().all(|id| tasks.contains_key(*id))
                    && r.optional
                        .iter()
                        .all(|id| tasks.contains_key(id) && !required.contains(id))
                    && r.optional.iter().collect::<BTreeSet<_>>().len() == r.optional.len(),
                "unknown task or conflicting release membership"
            );
        }
        Ok(())
    }

    fn terminal(&self, id: &str) -> Option<&str> {
        self.history
            .iter()
            .rev()
            .find(|h| h["id"] == id && h["action"] != "checkpoint")
            .and_then(|h| h["action"].as_str())
    }
}

impl State {
    pub(super) fn delivery(&mut self, op: &str, v: &Value) -> Result<bool> {
        ensure!(self.active.is_none(), "finish or block active work first");
        if op == "release-set" {
            let entries: Vec<Release> = serde_json::from_value(v["releases"].clone())?;
            if entries == self.roadmap.entries {
                return Ok(false);
            }
            for old in &self.roadmap.entries {
                if self.roadmap.history.iter().any(|h| h["id"] == old.id) {
                    ensure!(
                        entries.iter().any(|r| r.id == old.id
                            && (self.roadmap.terminal(&old.id).is_none() || old == r)),
                        "retain historical releases and freeze terminal contracts"
                    );
                }
            }
            self.roadmap.entries = entries;
            self.roadmap.validate(&self.tasks)?;
            return Ok(true);
        }
        let id = nonempty(v, "id")?;
        let action = nonempty(v, "action")?;
        let prior = self.roadmap.terminal(&id);
        ensure!(
            self.roadmap.entries.iter().any(|r| r.id == id),
            "unknown release"
        );
        ensure!(
            match action.as_str() {
                "superseded" => prior == Some("published"),
                "cancelled" | "checkpoint" => prior.is_none(),
                "published" =>
                    prior.is_none()
                        && v["authorized"] == true
                        && v["receipt_verified"] == true
                        && nonempty(v, "receipt").is_ok(),
                _ => false,
            },
            "invalid release transition or missing authorization and verified receipt"
        );
        let evidence = nonempty(v, "evidence")?;
        self.roadmap.history.push(json!({"revision":self.revision+1,"id":id,"action":action,"evidence":evidence,"receipt":v["receipt"],"references":v["references"],"snapshot":v["snapshot"]}));
        Ok(true)
    }

    pub(super) fn export_releases(&self, plan: &mut Value) {
        if !self.roadmap.entries.is_empty() {
            plan["releases"] = json!(self.roadmap.entries);
        }
    }

    pub(super) fn release_contains(&self, release: &str, id: &str) -> bool {
        self.roadmap.entries.iter().any(|r| {
            r.id == release
                && (r.required().into_iter().any(|k| k == id) || r.optional.iter().any(|k| k == id))
        })
    }
    pub(crate) fn roadmap(&self, base: &Path, v: &Value) -> Result<Value> {
        let audit = self.audit(base)?;
        let changes = self.observe(base, true, self.active_id().as_deref())?;
        let recovery = self.recovery(base)?;
        let stale: BTreeSet<_> = ["stale", "affected", "stale"]
            .iter()
            .zip([&audit, &changes, &recovery])
            .flat_map(|(k, x)| {
                x[*k]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
            })
            .collect();
        let failed: BTreeSet<_> = self
            .tasks
            .keys()
            .filter(|id| self.fidelity(base, id)["passed"] != true)
            .collect();
        let valid = |id: &String| {
            !failed.contains(id)
                && self.status[id] == "verified"
                && !self.pending_review(id)
                && !stale.contains(id.as_str())
        };
        let mut rows = Vec::new();
        let mut satisfied = BTreeSet::new();
        let mut next = None;
        for r in &self.roadmap.entries {
            let required = r.required();
            let remaining: Vec<_> = required.iter().copied().filter(|id| !valid(id)).collect();
            let waiting: Vec<_> = r
                .requires
                .iter()
                .filter(|d| !satisfied.contains(*d))
                .collect();
            let mut milestones = json!({});
            for (name, ids) in &r.milestones {
                milestones[name] =
                    json!({"total":ids.len(),"verified":ids.iter().filter(|id|valid(id)).count()});
            }
            let ready = remaining.is_empty() && waiting.is_empty() && self.pending_effect.is_null();
            let status = self.roadmap.terminal(&r.id).unwrap_or_else(|| {
                if ready {
                    "ready"
                } else if required
                    .iter()
                    .all(|id| matches!(self.status[*id].as_str(), "reported" | "verified"))
                {
                    "validating"
                } else if required.iter().any(|id| self.status[*id] != "pending") {
                    "active"
                } else {
                    "planned"
                }
            });
            if matches!(status, "ready" | "published" | "superseded") {
                satisfied.insert(r.id.clone());
            }
            if next.is_none() && waiting.is_empty() && self.roadmap.terminal(&r.id).is_none() {
                next = Some(&r.id);
            }
            let blockers: BTreeMap<_, _> = remaining
                .iter()
                .map(|id| {
                    (
                        *id,
                        if failed.contains(id) {
                            "fidelity"
                        } else if stale.contains(id.as_str()) {
                            "stale"
                        } else if self.pending_review(id) {
                            "review"
                        } else {
                            self.status[*id].as_str()
                        },
                    )
                })
                .collect();
            let gates: BTreeMap<_, _> = r.gates.iter().map(|(k, id)| (k, valid(id))).collect();
            let mut row = json!({"id":r.id,"version":r.version,"objective":r.objective,"status":status,
                "total":required.len(),"verified":required.len()-remaining.len(),"remaining":remaining,"waiting_for":waiting,
                "blockers":blockers,"optional":r.optional,"milestones":milestones,"gates":gates,"pending_effect":!self.pending_effect.is_null()});
            if v["id"] == r.id {
                let mut members = required;
                members.extend(&r.optional);
                row["contract"] = json!(r);
                row["changelog"] = json!(members
                    .iter()
                    .filter(|id| valid(id))
                    .map(|id| &self.tasks[*id].objective)
                    .collect::<Vec<_>>());
                if let Some(other) = v.get("compare") {
                    let prev = self
                        .roadmap
                        .entries
                        .iter()
                        .find(|old| other == &old.id)
                        .context("unknown comparison release")?;
                    let mut old = prev.required();
                    old.extend(&prev.optional);
                    row["added"] = json!(members.difference(&old).collect::<Vec<_>>());
                    row["removed"] = json!(old.difference(&members).collect::<Vec<_>>());
                }
            }
            rows.push(row);
        }
        ensure!(
            v.get("compare").is_none() || v.get("id").is_some(),
            "comparison requires id"
        );
        if let Some(id) = v.get("id") {
            rows.retain(|row| &row["id"] == id);
            ensure!(!rows.is_empty(), "unknown release");
        }
        let history: Vec<_> = self
            .roadmap
            .history
            .iter()
            .filter(|h| v.get("id").is_none_or(|id| id == &h["id"]))
            .collect();
        Ok(
            json!({"revision":self.revision,"next":next,"releases":rows,"history":history,"stale":stale}),
        )
    }
}
