//! Each revision is a proposal until an explicit decision pins it.
//! Actors and approvals are host attestations, never inferred from prose.
#[path = "design.rs"]
pub(crate) mod design;
use super::*;
#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Intentions {
    pub(super) history: Vec<Value>,
    pub(super) approved: BTreeMap<String, Value>,
    pub(super) pending: BTreeMap<String, Value>,
    pub(super) conflicts: BTreeMap<String, Value>,
}

impl State {
    pub(crate) fn intentions_empty(&self) -> bool {
        self.intentions.history.is_empty()
    }
    pub(crate) fn intentions(&self, base: &std::path::Path, v: &Value) -> Result<Value> {
        if v.get("design").is_some() {
            return self.design_request(base, v);
        }
        let mut result = json!({"revision":self.revision,"records":self.intentions});
        if let Some(task) = v.get("task") {
            let id = task.as_str().context("invalid task")?;
            ensure!(self.tasks.contains_key(id), "unknown task");
            result["resolved"] = self.fidelity(base, id);
        }
        if let Some(key) = v.get("key") {
            let key = key.as_str().context("invalid key")?;
            let rows: Vec<_> = self
                .intentions
                .history
                .iter()
                .filter(|r| r["key"] == key)
                .collect();
            ensure!(!rows.is_empty(), "unknown intention");
            result["records"] = json!({"history":rows,"approved":self.intentions.approved.get(key),"pending":self.intentions.pending.get(key)});
            if let Some(compare) = v.get("compare") {
                let get = |n: &Value| -> Result<&Value> {
                    rows.iter()
                        .find(|r| r["revision"] == *n && r["action"] == "propose")
                        .map(|r| &r["content"])
                        .context("unknown proposal revision")
                };
                let (a, b) = (get(&compare["from"])?, get(&compare["to"])?);
                let mut diff = json!({});
                for field in a
                    .as_object()
                    .unwrap()
                    .keys()
                    .chain(b.as_object().unwrap().keys())
                {
                    if a[field] != b[field] {
                        diff[field] = json!({"from":a[field],"to":b[field]});
                    }
                }
                result["diff"] = diff;
            }
        }
        Ok(result)
    }

    pub(super) fn record_intention(&mut self, v: &Value) -> Result<()> {
        let key = nonempty(v, "key")?;
        let actor = nonempty(v, "actor")?;
        let reason = nonempty(v, "reason")?;
        let action = nonempty(v, "action")?;
        let mut event = json!({"revision":self.revision+1,"key":key,"actor":actor,"reason":reason,"action":action});
        let previous = self.intentions.approved.get(&key).cloned();
        let proposal = self.intentions.pending.get(&key).cloned();
        match action.as_str() {
            "propose" => {
                ensure!(proposal.is_none(), "decide pending proposal first");
                self.validate_intention(&v["content"])?;
                event["content"] = v["content"].clone();
                event["plan_id"] = json!(v["plan_id"].as_str().unwrap_or("default"));
                self.intentions.pending.insert(key, event.clone());
            }
            "discuss" | "clarify" | "conflict" | "resolve" => {
                let target = if action == "resolve" {
                    self.intentions.conflicts.get(&key)
                } else {
                    proposal.as_ref().or(previous.as_ref())
                }
                .cloned()
                .context("unknown intention")?;
                event["target"] = target["revision"].clone();
                if action == "conflict" {
                    ensure!(
                        !self.intentions.conflicts.contains_key(&key),
                        "conflict already open"
                    );
                    self.intentions
                        .conflicts
                        .insert(key.clone(), target.clone());
                }
                if action == "resolve" {
                    ensure!(
                        actor == target["content"]["owner"]
                            && self.intentions.conflicts.remove(&key).is_some(),
                        "owner must resolve a conflict"
                    );
                }
            }
            "approve" | "reject" | "invalidate" => {
                let target = if action == "invalidate" {
                    previous.as_ref()
                } else {
                    proposal.as_ref()
                }
                .context("no matching revision")?;
                ensure!(
                    v["target"] == target["revision"],
                    "pin the exact target revision"
                );
                event["target"] = v["target"].clone();
                let authority = previous.as_ref().unwrap_or(target);
                ensure!(
                    authority["content"]["owner"] == actor,
                    "owner authorization required"
                );
                ensure!(
                    action != "approve" || !self.intentions.conflicts.contains_key(&key),
                    "resolve conflict before approval"
                );
                if action != "invalidate" {
                    self.intentions.pending.remove(&key);
                }
                if self.intentions.conflicts.get(&key) == Some(target) {
                    self.intentions.conflicts.remove(&key);
                }
                if action != "reject" {
                    ensure!(v["authorized"] == true, "explicit authorization required");
                    ensure!(
                        self.active.is_none() && !self.has_claims(),
                        "finish or block active work first"
                    );
                    if let Some(old) = previous.as_ref() {
                        event["supersedes"] = old["revision"].clone();
                    }
                    if action == "approve" {
                        self.validate_intention(&target["content"])?;
                        self.intentions.approved.insert(key, target.clone());
                    } else {
                        ensure!(
                            proposal.is_none(),
                            "decide proposal before invalidating baseline"
                        );
                        self.intentions.approved.remove(&key);
                    }
                    self.trace_change(
                        &mut event,
                        previous.as_ref(),
                        if action == "approve" {
                            proposal.as_ref()
                        } else {
                            None
                        },
                    )?;
                }
            }
            "validate" | "except" => self.record_validation(
                v,
                &mut event,
                previous.as_ref().context("no approved baseline")?,
            )?,
            _ => bail!("unknown lifecycle action"),
        }
        self.intentions.history.push(event);
        Ok(())
    }
}
