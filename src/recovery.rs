//! Evidence travels with journal events. Replay never samples the destination tree.
use super::*;
use std::path::Path;

fn digest(v: &Value) -> String {
    blake3::hash(v.to_string().as_bytes()).to_hex().to_string()
}

impl State {
    pub(crate) fn source_key(&self, base: &Path, id: &str) -> Result<String> {
        let task = self.tasks.get(id).context("unknown task")?;
        let mut files = BTreeMap::new();
        for name in task.files.iter().chain(&task.read_files) {
            let path = check::scoped(base, name)?;
            let mut hasher = blake3::Hasher::new();
            std::io::copy(&mut std::fs::File::open(path)?, &mut hasher)?;
            files.insert(name, hasher.finalize().to_hex().to_string());
        }
        Ok(digest(&json!(files)))
    }

    fn deliveries(&self, id: &str) -> Value {
        let mut plan = json!({});
        self.export_releases(&mut plan);
        let mut groups = json!({});
        for r in plan["releases"].as_array().into_iter().flatten() {
            let milestones: Vec<_> = r["milestones"]
                .as_object()
                .unwrap()
                .iter()
                .filter(|(_, ids)| ids.as_array().unwrap().iter().any(|k| k == id))
                .map(|(m, _)| m)
                .collect();
            if !milestones.is_empty()
                || r["gates"]
                    .as_object()
                    .is_some_and(|g| g.values().any(|k| k == id))
                || r["optional"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|k| k == id))
            {
                groups[r["id"].as_str().unwrap()] =
                    json!({"contract":digest(r),"milestones":milestones});
            }
        }
        groups
    }

    pub(crate) fn bind_point(
        &mut self,
        base: &Path,
        op: &str,
        args: &Value,
        active: Option<&str>,
    ) -> Result<Value> {
        let role = op == "handoff";
        if !role && !matches!(op, "checkpoint" | "progress" | "finish" | "complete") {
            return Ok(Value::Null);
        }
        let id = if role {
            nonempty(args, "id")?
        } else {
            active.context("task required")?.to_owned()
        };
        if !role
            && args["durable"] != true
            && !self.points.contains_key(&id)
            && self.applicable(&id).next().is_none()
        {
            return Ok(Value::Null);
        }
        let slot = if role {
            nonempty(args, "role")?
        } else {
            "task".into()
        };
        let point = json!({"id":id,"slot":slot,"revision":self.revision,"contract":self.contract_key(&id)?,"source":self.source_key(base,&id).ok(),"deliveries":self.deliveries(&id),"step":self.progress.get(&id)});
        let mut point = point;
        if slot == "planning"
            && args["output"]["plan"]
                .as_str()
                .is_some_and(|s| s.starts_with("recipe/v1 "))
        {
            point["recipe_source"] = json!(self.recipe_source(base, &id)?);
        }
        self.restore_point(&point)?;
        Ok(point)
    }

    pub(crate) fn restore_point(&mut self, p: &Value) -> Result<()> {
        let id = nonempty(p, "id")?;
        let slot = nonempty(p, "slot")?;
        ensure!(
            self.tasks.contains_key(&id) && p["revision"] == self.revision,
            "invalid checkpoint"
        );
        self.points.entry(id).or_default().insert(slot, p.clone());
        Ok(())
    }

    pub(crate) fn recovery(&self, base: &Path) -> Result<Value> {
        let mut rows = json!({});
        let mut stale = BTreeSet::new();
        for (id, slots) in &self.points {
            let source = self.source_key(base, id).ok();
            let contract = self.contract_key(id)?;
            let releases = self.deliveries(id);
            // A later task snapshot supersedes earlier intermediate roles.
            let task_revision = slots
                .get("task")
                .and_then(|p| p["revision"].as_u64())
                .unwrap_or(0);
            for (slot, p) in slots {
                let current = if slot == "planning" && p.get("recipe_source").is_some() {
                    self.recipe_source(base, id)
                        .is_ok_and(|key| p["recipe_source"] == key)
                } else {
                    source.is_some() && p["source"] == json!(source)
                };
                let valid = current && p["contract"] == contract && !self.pending_review(id);
                let group_valid = valid && p["deliveries"] == releases;
                if !group_valid
                    && (p["revision"].as_u64().unwrap_or_default() >= task_revision
                        || matches!(slot.as_str(), "verification" | "review"))
                {
                    stale.insert(id);
                }
                rows[id][slot] = json!({"point":p,"valid":valid,"delivery_valid":group_valid});
            }
        }
        Ok(
            json!({"revision":self.revision,"tasks":rows,"stale":stale,"project_valid":stale.is_empty()&&!self.points.is_empty()&&self.pending_effect.is_null(),"pending_effect":self.pending_effect}),
        )
    }
    pub(crate) fn require_current(&self, base: &Path, id: &str) -> Result<()> {
        if let Some(slots) = self.points.get(id) {
            let source = self.source_key(base, id)?;
            let contract = self.contract_key(id)?;
            for (slot, p) in slots {
                if matches!(slot.as_str(), "task" | "verification" | "review") {
                    ensure!(
                        p["source"] == source && p["contract"] == contract,
                        "stale checkpoint: {id}/{slot}"
                    );
                }
            }
        }
        Ok(())
    }
}
