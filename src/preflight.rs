//! Lazy, read-only dispatch guidance. Reuse belongs to the caller holding the
//! matching response. No catalog, inferred task or host secret enters the journal.
use super::*;
use std::path::Path;

fn key(value: Value) -> String {
    blake3::hash(value.to_string().as_bytes())
        .to_hex()
        .to_string()
}

impl State {
    pub(crate) fn contract_key(&self, id: &str) -> Result<String> {
        let task = self.tasks.get(id).context("unknown task")?;
        let decisions: BTreeMap<_, _> = self
            .applicable_decisions(task)
            .into_iter()
            .map(|k| {
                let value = &self.registry["decisions"][&k];
                (k, value)
            })
            .collect();
        let requirements: BTreeMap<_, _> = task
            .requirements
            .iter()
            .map(|k| (k, &self.registry["requirements"][k]))
            .collect();
        let original = key(json!([
            1,
            task,
            decisions,
            requirements,
            self.context(id)?["ancestors"]
        ]));
        let pins = self.pinned(id);
        if pins.is_empty() {
            Ok(original)
        } else {
            Ok(key(json!([original, pins])))
        }
    }

    pub(crate) fn preflight(&self, base: &Path, args: &Value, compact: bool) -> Result<Value> {
        let id = nonempty(args, "id")?;
        let task = self.tasks.get(&id).context("unknown task")?;
        let contract = self.contract_key(&id)?;
        let waiting: Vec<_> = task
            .requires
            .iter()
            .filter(|r| self.status[*r] != "verified" && !task.deferred(r))
            .collect();
        let stale = self.audit(base)?;
        let pending = !self.pending_effect.is_null();
        let executable = self.can_execute(&id).is_ok();
        let review = self.pending_review(&id);
        let eligible = !self.contradiction(&id)
            && matches!(self.status[&id].as_str(), "pending" | "running")
            && !review
            && !pending
            && executable
            && waiting.is_empty()
            && stale["stale"] == json!([]);
        let strategy = if task.check.is_some() {
            "trusted_check"
        } else {
            "manual_verification"
        };
        let mut result = json!({"id":id,"contract":contract,"eligible":eligible,"strategy":strategy,"waiting_for":waiting,"pending_effect":pending,"review_hold":review,"platform_ok":executable,"stale":stale["stale"],"state":self.status[&id],"independent_review":true});
        if !self.intentions.history.is_empty() {
            result["fidelity"] = self.fidelity(base, &id);
        }
        if args.get("knowledge").is_some() {
            result["knowledge"] = self.knowledge(args)?;
        }
        let class = self.classify(
            &id,
            args,
            &result["knowledge"],
            stale["stale"]
                .as_array()
                .is_some_and(|a| a.contains(&args["id"])),
        );
        let pipeline = self.pipeline(&id, &class, args);
        if compact {
            result["pipeline"] = pipeline["waves"].clone();
            result["class"] = class["class"].clone();
            return Ok(result);
        }
        result["pipeline"] = pipeline;
        result["classification"] = class.clone();
        let mut request = args.clone();
        let fields = request.as_object_mut().context("expected request")?;
        for k in ["knowledge", "known", "plan_id", "id", "revision"] {
            fields.remove(k);
        }
        request["task"] = self.context(&id)?;
        if request.get("calibration").is_some() {
            request["task"]["domain"] = class["signals"]["domain"].clone();
        }
        if class["class"] == "critical" {
            request["task"]["risk"] = json!(5);
        }
        if request.get("role").is_none() {
            request["role"] = json!("all");
        }
        let budget = crate::budget::Budget::resolve(args)?;
        let recipe = self.recipe(base, &id);
        if let Some(b) = budget {
            result["budget"] = json!(b);
        }
        if budget.is_some() || class["class"] == "critical" {
            result["recipe"] = json!({"ready":recipe.is_some(),"required":class["class"]=="critical","pin":recipe.as_ref().map(|v|&v["pin"])});
        }
        let fingerprint = key(json!([env!("CARGO_PKG_VERSION"), result, request]));
        result["revision"] = json!(self.revision);
        result["fingerprint"] = json!(fingerprint);
        if args["known"] == fingerprint {
            result["unchanged"] = json!(true);
            return Ok(result);
        }
        result["routing"] =
            crate::routing::advise_prepared(&request, recipe.is_some() && eligible)?;
        result["acceptance"] = json!(task.acceptance);
        result["constraints"] = json!(task.constraints);
        result["ancestors"] = request["task"]["ancestors"].clone();
        result["decisions"] = self.decision_lookup(&json!({"task":id}))?;
        result["check"] = json!(task.check);
        Ok(result)
    }
}
