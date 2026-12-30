use super::*;
use std::path::Path;

pub(super) fn method(m: &Value) -> bool {
    matches!(
        m.as_str(),
        Some("deterministic" | "specialist" | "model" | "human")
    )
}
impl State {
    pub(super) fn record_validation(&self, v: &Value, event: &mut Value, r: &Value) -> Result<()> {
        let id = nonempty(v, "task")?;
        let c = &r["content"];
        ensure!(
            v["target"] == r["revision"] && self.tasks.contains_key(&id) && self.applies(c, &id),
            "wrong scope or baseline"
        );
        event["task"] = json!(id);
        event["target"] = v["target"].clone();
        event["evidence"] = json!(nonempty(v, "evidence")?);
        if v["action"] == "except" {
            ensure!(
                c["strength"] != "immutable" && v["actor"] == c["owner"] && v["authorized"] == true,
                "exception requires owner and mutable baseline"
            );
            ensure!(
                v["expires"]
                    .as_u64()
                    .is_some_and(|n| n > self.revision as u64 + 1),
                "expiry must be a future exclusive journal revision"
            );
            event["expires"] = v["expires"].clone();
        } else {
            ensure!(
                matches!(self.status[&id].as_str(), "reported" | "verified"),
                "report task first"
            );
            ensure!(
                method(&v["method"]) && c.get("method").is_none_or(|m| *m == v["method"]),
                "wrong validation method"
            );
            ensure!(
                matches!(
                    v["outcome"].as_str(),
                    Some("passed" | "failed" | "deviation")
                ),
                "invalid outcome"
            );
            if v["outcome"] == "deviation" {
                nonempty(v, "deviation")?;
            }
            for k in ["method", "outcome", "deviation"] {
                event[k] = v[k].clone();
            }
            event["contract"] = json!(self.contract_key(&id)?);
            event["report"] = json!(self.report_keys.get(&id));
        }
        Ok(())
    }
    pub(super) fn excepted(&self, key: &str, r: &Value, id: &str) -> bool {
        self.intentions.history.iter().rev().any(|e| {
            e["key"] == key
                && e["action"] == "except"
                && e["target"] == r["revision"]
                && e["task"] == id
                && e["expires"].as_u64().unwrap_or(0) > self.revision as u64
        })
    }
    pub(crate) fn fidelity(&self, base: &Path, id: &str) -> Value {
        let conflict = self.contradiction(id);
        let mut passed = !conflict;
        let mut requirements = json!({});
        for (key, r) in self.applicable(id) {
            let c = &r["content"];
            let proof = self.intentions.history.iter().rev().find(|e| {
                e["action"] == "validate"
                    && e["target"] == r["revision"]
                    && e["task"] == id
                    && e["key"] == *key
            });
            let exception = self.excepted(key, r, id);
            let missing:Vec<_>=c["artifacts"].as_array().into_iter().flatten().filter(|a|{
 let args=json!({"action":"verify","plan_id":r["plan_id"],"id":a["id"],"revision":a["revision"]});
 !crate::artifacts::run(base,&args).is_ok_and(|v|v["availability"]=="available")
 }).collect();
            let valid = proof.is_some_and(|p| {
                p["outcome"] == "passed"
                    && p["report"] == json!(self.report_keys.get(id))
                    && self.contract_key(id).is_ok_and(|k| p["contract"] == k)
            });
            let required = super::constraints::required(c);
            if required && (!missing.is_empty() || (!valid && !exception)) {
                passed = false;
            }
            requirements[key] = json!({"revision":r["revision"],"content":c,"required":required,"validation":proof,"valid":valid,"exception":exception,"missing":missing});
        }
        json!({"conflict":conflict,"passed":passed,"requirements":requirements})
    }
}
