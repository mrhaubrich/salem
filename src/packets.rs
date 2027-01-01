//! Role views are projections of the current contract, never new authority.
use super::*;

impl State {
    pub(super) fn packet(&self, base: &Path, args: &Value, mut data: Value) -> Result<Value> {
        let id = args["id"].as_str().context("task required")?;
        let role = args["role"].as_str().context("role required")?;
        let (output, upstream): (&str, &[&str]) = match role {
            "research" => ("findings", &["planning"]),
            "planning" => ("plan", &["research", "replanning"]),
            "architecture" => ("decision", &["research", "planning"]),
            "implementation" => (
                "changes",
                &["planning", "architecture", "debugging", "replanning"],
            ),
            "test_design" => ("cases", &["architecture", "planning", "implementation"]),
            "test_implementation" => ("tests", &["test_design", "implementation"]),
            "verification" => ("checks", &["implementation", "test_implementation"]),
            "review" => (
                "verdict",
                &[
                    "implementation",
                    "test_design",
                    "test_implementation",
                    "verification",
                ],
            ),
            "debugging" => ("diagnosis", &["implementation", "verification", "review"]),
            "replanning" => (
                "revision_plan",
                &["planning", "debugging", "review", "verification"],
            ),
            "documentation" => ("docs", &["architecture", "implementation", "verification"]),
            _ => anyhow::bail!("unknown context role"),
        };
        let task = &self.tasks[id];
        let mut working = json!({"step":data["step"],"note":data["note"],"state":data["state"]});
        let mut proof = json!({});
        let mut stale = Vec::new();
        if let Some(entries) = self.handoffs.get(id).and_then(Value::as_object) {
            let recovery = self.recovery(base)?;
            for (name, h) in entries {
                let point = &recovery["tasks"][id][name];
                if point["delivery_valid"] != true
                    || point["point"]["revision"] != h["revision"]
                    || !self.pending_effect.is_null()
                {
                    stale.push(name);
                    continue;
                }
                proof[name] = h["evidence"].clone();
                if upstream.contains(&name.as_str()) || name == role {
                    working["handoffs"][name] = h["output"].clone();
                }
            }
        }
        let mut dependencies = json!({});
        for dep in &task.requires {
            dependencies[dep] = json!({"state":self.status.get(dep),"provides":self.tasks.get(dep).map(|t|&t.provides),"check":self.evidence.get(dep)});
        }
        let mut packet = json!({"id":id,"revision":self.revision,"role":role,"output_field":output,
            "contract":self.contract_key(id)?,"objective":task.objective,"acceptance":task.acceptance,
            "constraints":task.constraints,"ancestors":data["ancestors"],"registry":data["registry"],
            "intent":self.fidelity(base,id),"working":working,"evidence":proof,"stale_handoffs":stale,
            "prerequisites":dependencies,"files":task.files,"check":task.check,"last_check":data["last_check"]});
        for key in [
            "needs_review",
            "requirements",
            "decisions",
            "dependencies",
            "read_files",
            "execution",
            "shared_resources",
            "claim",
            "integration",
            "decision_warnings",
            "project",
            "verification",
            "resources",
            "forbid_imports",
            "uses",
            "provides",
            "excerpts",
        ] {
            if let Some(value) = data
                .as_object_mut()
                .unwrap()
                .remove(key)
                .filter(|v| !v.as_array().is_some_and(Vec::is_empty))
            {
                packet[key] = value;
            }
        }
        match role {
            "planning" | "replanning" | "architecture" => {
                packet["milestones"] = json!(task.milestones);
                packet["risk"] = json!(task.risk);
                packet["steps"] = json!(task.steps);
            }
            "review" | "verification" | "debugging" | "test_design" | "test_implementation" => {
                packet["failed_checks"] = data["failed_checks"].clone();
                packet["steps"] = json!(task.steps);
            }
            _ => packet["steps"] = json!(task.steps),
        }
        if role == "planning" {
            packet["recipe_pin"] = json!(self.recipe_pin(base, id).ok());
        }
        if matches!(role, "implementation" | "test_implementation") {
            if let Some(h) = packet["working"]
                .get_mut("handoffs")
                .and_then(Value::as_object_mut)
            {
                if h.get("planning").unwrap_or(&Value::Null)["plan"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("recipe/v1 "))
                {
                    h.remove("planning");
                }
            }
            if let Some(recipe) = self.recipe(base, id) {
                packet["recipe"] = recipe;
            }
        }
        Ok(packet)
    }
}
