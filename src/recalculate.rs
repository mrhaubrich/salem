//! Read-only proposal. Only role tiers, never runtime catalog data, enter upserts.
use super::*;
impl State {
    pub(crate) fn recalculate(&self, base: &std::path::Path, args: &Value) -> Result<Value> {
        let budget = crate::budget::Budget::resolve(args)?;
        let ids: Option<Vec<String>> = args
            .get("ids")
            .map(|v| serde_json::from_value(v.clone()))
            .transpose()?;
        if let Some(list) = &ids {
            ensure!(
                list.iter().all(|s| self.tasks.contains_key(s)),
                "unknown task filter"
            );
        }
        let audit = self.audit(base)?;
        let mut upserts = Vec::new();
        let mut rows = json!({});
        let mut skipped = json!({});
        for t in &self.original {
            let id = &t.id;
            if ids.as_ref().is_some_and(|a| !a.contains(id))
                || args.get("phase").is_some_and(|p| p != &t.phase)
            {
                continue;
            }
            if self.status[id] != "pending"
                || audit["stale"]
                    .as_array()
                    .is_some_and(|keys| keys.iter().any(|k| k == id))
                || self.pending_review(id)
                || self.contradiction(id)
                || self.progress.contains_key(id)
            {
                skipped[id] = json!(self.status[id]);
                continue;
            }
            let knowledge = if let Some(k) = args.get("knowledge") {
                self.knowledge(&json!({"id":id,"knowledge":k}))?
            } else {
                Value::Null
            };
            let class = self.classify(id, args, &knowledge, false);
            if args.get("class").is_some_and(|k| *k != class["class"]) {
                continue;
            }
            let pipeline = self.pipeline(id, &class, args);
            let mut request = args.clone();
            request["role"] = json!("all");
            request["task"] = self.context(id)?;
            if request.get("calibration").is_some() {
                request["task"]["domain"] = class["signals"]["domain"].clone();
            }
            if class["class"] == "critical" {
                request["task"]["risk"] = json!(5);
            }
            let routing = if budget.is_some() {
                let mut a = args.clone();
                a["id"] = json!(id);
                a["role"] = json!("all");
                self.preflight(base, &a, false)?["routing"].clone()
            } else {
                crate::routing::advise(&request)?
            };
            let mut task = json!(t);
            let mut selected = json!({});
            for wave in pipeline["waves"].as_array().unwrap() {
                for role in wave.as_array().unwrap() {
                    let name = role.as_str().unwrap();
                    let advice = &routing["roles"][name];
                    selected[name] = advice.clone();
                    if budget.is_some()
                        || t.routing.contains_key(name)
                        || advice["tier"] == 0
                        || advice["escalated"] == true
                    {
                        continue;
                    }
                    task["routing"][name] = json!({"tier":advice["tier"]});
                }
            }
            rows[id] = json!({"classification":class,"pipeline":pipeline,"roles":selected});
            if !knowledge.is_null() {
                rows[id]["knowledge"] = knowledge;
            }
            if task != json!(t) {
                upserts.push(task);
            }
        }
        let mut patch = json!({"revision":self.revision,"upsert":upserts});
        if let Some(plan) = args.get("plan_id") {
            patch["plan_id"] = plan.clone();
        }
        let mut preview = Value::Null;
        let mut deferred = None;
        if !upserts.is_empty() {
            if self.active.is_some() || self.has_claims() || !self.pending_effect.is_null() {
                deferred = Some("active_work");
            } else {
                preview = self.preview_change(&patch)?;
                if preview["progress_at_risk"] != json!({}) {
                    deferred = Some("progress_at_risk");
                }
            }
        }
        if deferred.is_some() {
            patch = Value::Null;
        }
        Ok(
            json!({"revision":self.revision,"dry_run":true,"dispatch":false,"tasks":rows,"skipped":skipped,"patch":patch,"preview":preview,"deferred":deferred}),
        )
    }
}
