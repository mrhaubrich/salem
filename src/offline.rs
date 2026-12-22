//! Exchange reviewed completion reports, never another machine's executable state.
use super::*;
use std::{fs, path::Path};

fn digest(value: &Value) -> String {
    blake3::hash(value.to_string().as_bytes())
        .to_hex()
        .to_string()
}

fn files(base: &Path, t: &Task) -> Result<Value> {
    ensure!(!t.files.is_empty(), "declare files before offline exchange");
    let mut result = json!({});
    for name in &t.files {
        ensure!(adapt::safe(name), "unsafe file scope");
        let path = base.join(name);
        result[name] = match path.symlink_metadata() {
            Ok(_) => {
                let path = check::scoped(base, name)?;
                let mut hasher = blake3::Hasher::new();
                hasher.update_reader(fs::File::open(path)?)?;
                json!(hasher.finalize().to_hex().to_string())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Value::Null,
            Err(e) => return Err(e.into()),
        };
    }
    Ok(result)
}

impl State {
    pub(crate) fn exchange(
        &self,
        base: &Path,
        ancestor: &State,
        args: &Value,
        export: bool,
    ) -> Result<Value> {
        ensure!(
            self.mapped() && ancestor.mapped(),
            "sync requires a common monorepo plan"
        );
        ensure!(
            ancestor.active.is_none()
                && !ancestor.has_claims()
                && ancestor.pending_effect.is_null(),
            "use a base before work started"
        );
        let source = if export { args } else { &args["report"] };
        let id = nonempty(source, "id")?;
        let task = self.tasks.get(&id).context("unknown task")?;
        ensure!(
            ancestor.status.get(&id).is_some_and(|s| s == "pending")
                && !ancestor.progress.contains_key(&id),
            "start from an untouched base task"
        );
        let contracts = digest(&self.export_plan());
        ensure!(
            contracts == digest(&ancestor.export_plan()),
            "plan changed since split, reconcile contracts first"
        );
        let stamps = files(base, task)?;
        if export {
            ensure!(
                matches!(self.status[&id].as_str(), "reported" | "verified"),
                "finish task before export"
            );
            ensure!(self.audit(base)?["stale"] == json!([]), "stale evidence");
            let changes = self.observe(base, true, None)?;
            ensure!(
                !changes["affected"].as_array().unwrap().contains(&json!(id)),
                "task inputs changed after completion"
            );
            let evidence = &self.progress.get(&id).context("no evidence")?.1;
            return Ok(
                json!({"version":1,"id":id,"base_revision":ancestor.revision,"base_digest":ancestor.digest,"contracts":contracts,
                "source_digest":self.digest,"files":stamps,"evidence":evidence}),
            );
        }
        ensure!(
            source["version"] == 1
                && source["base_digest"] == ancestor.digest
                && source["contracts"] == contracts,
            "unrelated journal or incompatible contracts"
        );
        nonempty(source, "evidence")?;
        let mut conflicts = vec![];
        if source["files"] != stamps {
            conflicts.push(json!({"reason":"source_mismatch","paths":task.files}));
        }
        if self.active.is_some() || self.has_claims() || !self.pending_effect.is_null() {
            conflicts.push(json!({"reason":"finish local work first"}));
        }
        if !self.ready()?.contains(&id) || self.progress.contains_key(&id) {
            conflicts.push(json!({"reason":"already worked, pending review or unmet dependency","state":self.status[&id]}));
        }
        for (key, other) in &self.tasks {
            if key == &id
                || self.status[key] == ancestor.status[key]
                    && self.progress.get(key) == ancestor.progress.get(key)
            {
                continue;
            }
            if task.resources.iter().any(|r| other.resources.contains(r))
                || task.files.iter().any(|a| {
                    other.files.iter().any(|b| {
                        let a = planning::scope(a);
                        let b = planning::scope(b);
                        match (a, b) {
                            (Some(a), Some(b)) => a.starts_with(&b) || b.starts_with(&a),
                            _ => true,
                        }
                    })
                })
            {
                conflicts.push(json!({"reason":"overlapping local work","with":key}));
            }
        }
        let changes = self.observe(base, true, Some(&id))?;
        if self.audit(base)?["stale"] != json!([]) {
            conflicts.push(json!({"reason":"stale local checks"}));
        }
        let review = digest(&json!([self.digest, source, changes]));
        Ok(
            json!({"revision":self.revision,"review":review,"id":id,"evidence":source["evidence"],"conflicts":conflicts,"affected":changes["affected"],"result":"reported"}),
        )
    }
    pub(super) fn accept_report(&mut self, args: &Value) -> Result<()> {
        let id = nonempty(args, "id")?;
        ensure!(
            self.mapped()
                && self.active.is_none()
                && self.ready()?.contains(&id)
                && !self.progress.contains_key(&id),
            "task not ready for offline report"
        );
        self.progress.insert(
            id.clone(),
            (self.tasks[&id].steps.len(), nonempty(args, "evidence")?),
        );
        self.status.insert(id, "reported".into());
        Ok(())
    }
}
