use super::*;
use std::path::Path;

pub(super) fn method(m: &Value) -> bool {
    matches!(
        m.as_str(),
        Some("profile_v1" | "design_v1" | "deterministic" | "specialist" | "model" | "human")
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
            ensure!(
                v["method"] != "profile_v1" || c["method"] == "profile_v1",
                "missing profile contract"
            );
            if c["method"] == "profile_v1" {
                event["source"] = json!(nonempty(v, "profile_source")?);
            }
            if c["method"] == "design_v1" || c["method"] == "profile_v1" {
                let obs = &v["observation"];
                let producer = nonempty(obs, "producer")?;
                let actor = nonempty(v, "actor")?;
                ensure!(
                    [&producer, &actor]
                        .iter()
                        .all(|s| s.trim() == s.as_str() && !s.chars().any(char::is_control))
                        && producer != actor
                        && !self
                            .handoffs
                            .get(&id)
                            .and_then(Value::as_object)
                            .is_some_and(|m| m.values().any(|h| h["contributors"]
                                .as_array()
                                .is_some_and(|a| a.contains(&v["actor"])))),
                    "independent review required"
                );
                ensure!(obs["target"] == r["revision"], "stale intent target");
                event["observation"] = obs.clone();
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
            let design = c["method"] == "design_v1";
            let profile = c["method"] == "profile_v1";
            let missing: Vec<Value> = if design || profile {
                super::intentions::design::references(base, r)
                    .into_iter()
                    .filter(|a| a["availability"] != "available")
                    .collect()
            } else {
                c["artifacts"].as_array().into_iter().flatten().filter(|a|{
 let args=json!({"action":"verify","plan_id":r["plan_id"],"id":a["id"],"revision":a["revision"]});
 !crate::artifacts::run(base,&args).is_ok_and(|v|v["availability"]=="available")
 }).cloned().collect()
            };
            let comparison = if profile {
                proof.map(|p| {
                    super::intentions::profiles::compare(base, r, &p["observation"])
                        .unwrap_or_else(|e| json!({"passed":false,"error":e.to_string()}))
                })
            } else if design {
                proof.map(|p| {
                    super::intentions::design::compare(base, r, &p["observation"])
                        .unwrap_or_else(|e| json!({"passed":false,"error":e.to_string()}))
                })
            } else {
                None
            };
            let valid = proof.is_some_and(|p| {
                (!(design || profile)
                    || (comparison.as_ref().is_some_and(|v| v["passed"] == true)
                        && self.require_current(base, id).is_ok()))
                    && (!profile || self.source_key(base, id).is_ok_and(|s| p["source"] == s))
                    && p["outcome"] == "passed"
                    && p["report"] == json!(self.report_keys.get(id))
                    && self.contract_key(id).is_ok_and(|k| p["contract"] == k)
            });
            let required = super::constraints::required(c);
            if required && (!missing.is_empty() || (!valid && !exception)) {
                passed = false;
            }
            requirements[key] = json!({"revision":r["revision"],"content":c,"required":required,"validation":proof,"valid":valid,"exception":exception,"missing":missing});
            if let Some(report) = comparison {
                requirements[key]["comparison"] = report;
            }
        }
        json!({"conflict":conflict,"passed":passed,"requirements":requirements})
    }
}
