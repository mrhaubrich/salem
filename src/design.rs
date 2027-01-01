//! Design v1 is an opt-in intent contract. No network or tool execution.
use super::*;
use std::path::Path;
#[path = "design_diff.rs"]
mod diff;
#[path = "design_tools.rs"]
mod tools;

pub(crate) fn pin(a: &Value) -> Result<()> {
    nonempty(a, "id")?;
    ensure!(
        a["revision"].as_u64().is_some_and(|v| v > 0),
        "pin the artifact revision"
    );
    let hash = nonempty(a, "blake3")?;
    ensure!(
        blake3::Hash::from_hex(&hash)?.to_hex().as_str() == hash,
        "invalid artifact digest"
    );
    Ok(())
}

pub(crate) fn validate(c: &Value) -> Result<()> {
    let d = &c["design"];
    ensure!(
        d.is_object() && c["method"] == "design_v1",
        "expected design_v1 contract"
    );
    let env = &d["environment"];
    for f in ["platform", "motion"] {
        nonempty(env, f)?;
    }
    for f in ["width", "height"] {
        ensure!(
            env["viewport"][f].as_u64().is_some_and(|v| v > 0),
            "positive viewport required"
        );
    }
    ensure!(
        env["fonts"].as_array().is_some_and(|a| !a.is_empty()
            && a.iter()
                .all(|s| s.as_str().is_some_and(|v| !v.trim().is_empty()))),
        "fonts required"
    );
    let locked = d["locked"]
        .as_object()
        .context("locked observations required")?;
    ensure!(
        !locked.is_empty()
            && locked
                .iter()
                .all(|(k, v)| !k.trim().is_empty() && !v.is_null()),
        "empty locked observation"
    );
    if let Some(f) = d.get("flexible") {
        ensure!(
            f.as_object().is_some_and(|m| m
                .keys()
                .all(|k| !k.trim().is_empty() && !locked.contains_key(k))),
            "ambiguous adaptation"
        );
    }
    if let Some(t) = d.get("tolerance") {
        for (k, n) in t.as_object().context("expected tolerance map")? {
            ensure!(
                d["locked"][k].is_number() && n.as_f64().is_some_and(|v| v >= 0.),
                "invalid numeric tolerance"
            );
        }
    }
    let refs = c["artifacts"]
        .as_array()
        .context("pinned references required")?;
    ensure!((1..=32).contains(&refs.len()), "expected 1..32 references");
    let mut baseline = 0;
    for a in refs {
        pin(a)?;
        match nonempty(a, "kind")?.as_str() {
            "baseline" => baseline += 1,
            "wireframe" | "prototype" | "mockup" | "negative" | "flow" | "tokens" | "component" => {
            }
            _ => bail!("unknown design reference"),
        }
    }
    ensure!(baseline == 1, "pin exactly one baseline per design");
    if let Some(n) = d.get("max_visual_diff") {
        ensure!(
            n.as_f64().is_some_and(|v| (0.0..=1.0).contains(&v)),
            "expected visual difference fraction"
        );
    }
    Ok(())
}

pub(crate) fn resolve(base: &Path, plan: &Value, a: &Value) -> Value {
    let request = json!({"action":"verify","plan_id":plan,"id":a["id"],"revision":a["revision"]});
    let mut result = crate::artifacts::run(base, &request)
        .unwrap_or_else(|_| json!({"availability":"unavailable"}));
    if result["availability"] == "available" && result["blake3"] != a["blake3"] {
        result["availability"] = json!("digest_mismatch");
        result.as_object_mut().unwrap().remove("path");
    }
    result["reference"] = a.clone();
    result
}

pub(crate) fn references(base: &Path, r: &Value) -> Vec<Value> {
    r["content"]["artifacts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| resolve(base, &r["plan_id"], a))
        .collect()
}

impl State {
    pub(crate) fn design_request(&self, base: &Path, v: &Value) -> Result<Value> {
        let id = nonempty(v, "task")?;
        let key = nonempty(v, "key")?;
        let record = self
            .intentions
            .approved
            .get(&key)
            .context("no approved design")?;
        let c = &record["content"];
        ensure!(
            self.tasks.contains_key(&id) && self.applies(c, &id) && c["method"] == "design_v1",
            "wrong task or design"
        );
        let req = &v["design"];
        ensure!(req.is_object(), "expected design request");
        let refs = references(base, record);
        let ready =
            refs.iter().all(|a| a["availability"] == "available") && !self.contradiction(&id);
        let route = tools::route(req, ready)?;
        let mut out = json!({"key":key,"task":id,"target":record["revision"],"contract":self.contract_key(&id)?,"design":c["design"],"references":refs,"ready":ready,"routing":route});
        if let Some(observation) = req.get("observation") {
            let mut report = diff::compare(base, record, observation)?;
            if !ready {
                report["passed"] = json!(false);
            }
            out["comparison"] = report;
        }
        Ok(out)
    }
}
pub(crate) fn compare(base: &Path, r: &Value, o: &Value) -> Result<Value> {
    diff::compare(base, r, o)
}
