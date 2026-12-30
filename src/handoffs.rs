//! Host attestations supplement, but cannot replace, actual Salem verification.
//! Actor and worker names are coordination hints, not authenticated identities.
use super::*;

impl State {
    pub(crate) fn handoff(&mut self, v: &Value, now: u64) -> Result<()> {
        ensure!(
            v["version"].as_u64() == Some(1),
            "unsupported handoff version"
        );
        let id = nonempty(v, "id")?;
        let task = self.tasks.get(&id).context("unknown task")?;
        ensure!(!self.pending_review(&id), "resolve task hold first");
        ensure!(
            v["contract"] == self.contract_key(&id)?,
            "stale handoff contract"
        );
        let role = nonempty(v, "role")?;
        let field = match role.as_str() {
            "research" => "findings",
            "planning" => "plan",
            "architecture" => "decision",
            "implementation" => "changes",
            "test_design" => "cases",
            "test_implementation" => "tests",
            "verification" => "checks",
            "review" => "verdict",
            "debugging" => "diagnosis",
            "replanning" => "revision_plan",
            "documentation" => "docs",
            _ => bail!("unknown handoff role"),
        };
        let input = &v["input"];
        let output = &v["output"];
        ensure!(
            input.as_object().is_some_and(|m| m.len() == 3)
                && output.as_object().is_some_and(|m| m.len() == 1),
            "invalid handoff fields"
        );
        let actor = nonempty(input, "actor")?;
        ensure!(
            actor.trim() == actor && !actor.chars().any(char::is_control),
            "invalid actor"
        );
        nonempty(input, "summary")?;
        nonempty(v, "evidence")?;
        let result = nonempty(output, field)?;
        let scope: Vec<String> = serde_json::from_value(input["scope"].clone())?;
        let gate = matches!(role.as_str(), "verification" | "review");
        ensure!(
            scope.is_empty() == task.files.is_empty()
                && (!gate || scope.len() == task.files.len())
                && scope.iter().collect::<BTreeSet<_>>().len() == scope.len()
                && scope
                    .iter()
                    .all(|p| planning::scope(p).is_some() && task.files.contains(p)),
            "handoff outside declared scope"
        );
        ensure!(
            v.get("delegation").is_none_or(Value::is_boolean),
            "delegation must be boolean"
        );
        let entries = self.handoffs.get(&id);
        let mut actors = BTreeSet::new();
        if gate {
            ensure!(
                self.status[&id] == "reported" && entries.is_some() && v.get("worker").is_none(),
                "handoff requires a reported role workflow"
            );
            if role == "review" && v["delegation"] == false {
                ensure!(result == "pending", "independent review pending");
            } else {
                ensure!(
                    matches!(result.as_str(), "passed" | "failed"),
                    "invalid gate outcome"
                );
                if role == "review" {
                    ensure!(
                        v["delegation"] == true,
                        "explicit independent delegation required"
                    );
                    for record in entries
                        .and_then(Value::as_object)
                        .context("missing roles")?
                        .values()
                    {
                        ensure!(
                            !record["contributors"]
                                .as_array()
                                .is_some_and(|ids| ids.contains(&input["actor"])),
                            "reviewer contributed to task"
                        );
                    }
                }
            }
        } else {
            ensure!(
                self.status[&id] == "running",
                "handoff requires running task"
            );
            let owner = if let Some(claim) = self.claims.get(&id) {
                ensure!(now < claim.until, "expired claim");
                Some(&claim.worker)
            } else {
                ensure!(self.active.as_ref() == Some(&id), "inactive task");
                self.worker.as_ref()
            };
            ensure!(
                owner.map_or_else(|| v.get("worker").is_none(), |s| v["worker"] == *s),
                "wrong worker"
            );
            if let Some(old) = entries.and_then(|e| e.get(&role)) {
                actors = serde_json::from_value(old["contributors"].clone())?;
            }
            actors.insert(actor);
            actors.extend(owner.cloned());
        }
        let entry = self.handoffs.entry(id).or_insert_with(|| json!({}));
        entry[&role] = json!({"version":1,"contract":v["contract"],"revision":self.revision+1,
 "input":input,"output":output,"contributors":actors,"evidence":v["evidence"],"delegation":v["delegation"]});
        Ok(())
    }
    pub(crate) fn require_handoffs(&self, id: &str) -> Result<()> {
        if let Some(records) = self.handoffs.get(id) {
            let contract = self.contract_key(id)?;
            ensure!(
                records["verification"]["output"]["checks"] == "passed"
                    && records["verification"]["contract"] == contract,
                "role verification pending"
            );
            ensure!(
                records["review"]["output"]["verdict"] == "passed"
                    && records["review"]["contract"] == contract,
                "independent role review pending"
            );
        }
        Ok(())
    }
}
