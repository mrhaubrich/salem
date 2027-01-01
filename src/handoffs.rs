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

// Keep v1 string handoffs readable by older peers. Only this tagged subset
// qualifies as a prepared implementation. Free-form plans remain ordinary data.
const RECIPE: &str = "recipe/v1 ";

fn decode_recipe(text: &str) -> Result<Value> {
    ensure!(text.len() <= 8192, "split oversized recipe");
    let data = crate::strict::parse(
        text.strip_prefix(RECIPE)
            .context("missing recipe")?
            .as_bytes(),
    )?;
    let fields = [
        "pin",
        "symbols",
        "fixtures",
        "interfaces",
        "algorithm",
        "edge_cases",
        "checks",
        "expected",
        "rollback",
        "stop",
        "rationale",
    ];
    ensure!(
        data.as_object().is_some_and(|m| m.len() == fields.len()),
        "invalid recipe fields"
    );
    for k in fields {
        let s = nonempty(&data, k)?;
        ensure!(
            !s.chars().any(|c| c.is_control() && c != '\n'),
            "invalid recipe text"
        );
        let lower = s.to_ascii_lowercase();
        ensure!(
            ![
                "-----begin ",
                "authorization:",
                "password=",
                "api_key=",
                "bearer ",
                "curl ",
                "wget ",
                "powershell ",
                "token=",
                "api-key:",
                "api_key:",
                "private key",
                "| sh",
                "sudo ",
                "eval(",
                "exec(",
                "os.system(",
                "subprocess.",
                "rm -rf",
                "<think>",
                "sk-proj-",
                "ghp_"
            ]
            .iter()
            .any(|bad| lower.contains(bad)),
            "remove sensitive or unsafe recipe content"
        );
    }
    Ok(data)
}

impl State {
    pub(crate) fn recipe_source(&self, base: &std::path::Path, id: &str) -> Result<String> {
        let t = &self.tasks[id];
        let outputs = if t.files.is_empty() {
            json!({})
        } else {
            offline::files(base, t)?
        };
        let mut inputs = BTreeMap::new();
        for name in &t.read_files {
            let path = check::scoped(base, name)?;
            let mut h = blake3::Hasher::new();
            h.update_reader(std::fs::File::open(path)?)?;
            inputs.insert(name, h.finalize().to_hex().to_string());
        }
        Ok(
            blake3::hash(json!([outputs, inputs]).to_string().as_bytes())
                .to_hex()
                .to_string(),
        )
    }
    pub(crate) fn recipe_pin(&self, base: &std::path::Path, id: &str) -> Result<String> {
        let t = self.tasks.get(id).context("unknown task")?;
        let mut deps = BTreeMap::new();
        for dep in t
            .requires
            .iter()
            .chain(t.dependencies.iter().map(|d| &d.id))
        {
            deps.insert(
                dep,
                json!([
                    self.contract_key(dep)?,
                    self.status[dep],
                    self.report_keys.get(dep),
                    self.source_key(base, dep)?
                ]),
            );
        }
        let upstream = self.handoffs.get(id);
        let stamp = json!([
            self.contract_key(id)?,
            self.recipe_source(base, id)?,
            upstream.map(|h| &h["research"]),
            deps,
            upstream.map(|h| &h["architecture"]),
            upstream.map(|h| &h["replanning"])
        ]);
        Ok(blake3::hash(stamp.to_string().as_bytes())
            .to_hex()
            .to_string())
    }
    pub(crate) fn validate_recipe(&self, base: &std::path::Path, v: &Value) -> Result<()> {
        if let Some(s) = v["output"]["plan"]
            .as_str()
            .filter(|s| s.starts_with(RECIPE))
        {
            let id = nonempty(v, "id")?;
            let data = decode_recipe(s)?;
            ensure!(
                data["pin"] == self.recipe_pin(base, &id)?,
                "stale recipe pin"
            );
            ensure!(
                v["input"]["scope"]
                    .as_array()
                    .is_some_and(|a| a.len() == self.tasks[&id].files.len()),
                "recipe requires full scope"
            );
            ensure!(self.recipe_decisions(&id), "resolve design decisions first");
        }
        Ok(())
    }
    fn recipe_decisions(&self, id: &str) -> bool {
        self.tasks[id].decisions.iter().all(|k| {
            let d = &self.registry["decisions"][k];
            !d.is_null() && d.get("status").is_none_or(|v| v == "accepted")
        }) && !self.contradiction(id)
            && !self.pending_review(id)
    }
    pub(crate) fn recipe(&self, base: &std::path::Path, id: &str) -> Option<Value> {
        let h = &self.handoffs.get(id)?["planning"];
        let data = decode_recipe(h["output"]["plan"].as_str()?).ok()?;
        if h["input"]["scope"].as_array()?.len() != self.tasks[id].files.len() {
            return None;
        }
        if self.pending_effect.is_null()
            && self.recipe_decisions(id)
            && data["pin"] == self.recipe_pin(base, id).ok()?
        {
            let p = &self.recovery(base).ok()?["tasks"][id]["planning"];
            if p["delivery_valid"] == true && p["point"]["revision"] == h["revision"] {
                return Some(data);
            }
        }
        None
    }
}
