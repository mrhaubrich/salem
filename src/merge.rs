use super::{State, Task};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

// Source positions and whole-file hashes can move without changing a contract.
fn same_contract(a: &Value, b: &Value) -> bool {
    let mut a = a.clone();
    a["origin"] = b["origin"].clone();
    a == *b
}

fn map(tasks: &[Task]) -> Result<BTreeMap<String, Value>> {
    let mut out = BTreeMap::new();
    for t in tasks {
        ensure!(
            out.insert(t.id.clone(), json!(t)).is_none(),
            "duplicate source task"
        );
    }
    Ok(out)
}
impl State {
    pub(crate) fn reimport(&self, preview: &Value, args: &Value) -> Result<Value> {
        let mut incoming: Vec<Task> = serde_json::from_value(preview["tasks"].clone())?;
        let source = incoming
            .first()
            .context("empty source")?
            .origin
            .as_ref()
            .context("origin required")?["source"]
            .clone();
        let markdown = source.as_str().is_some_and(|s| s.ends_with(".md"));
        let base = map(&self.import_base)?;
        ensure!(
            !base.is_empty() && base.values().all(|t| t["origin"]["source"] == source),
            "not the original source"
        );
        let local = map(&self.original)?;
        if markdown && args.get("mapping").is_none() {
            return Ok(
                json!({"mapping_required":true,"duplicate_candidates":preview["duplicate_candidates"],"reported_claims":preview["reported_claims"],"revision":self.revision,
                "digest":preview["digest"],"previous":self.import_base,"incoming":incoming}),
            );
        }
        if markdown {
            let mapping = args["mapping"]
                .as_object()
                .context("provide mapping from each incoming line ID to a Salem ID")?;
            let removed: Vec<String> = serde_json::from_value(args["removed"].clone())
                .context("provide removed ID list")?;
            ensure!(
                mapping.len() == incoming.len(),
                "mapping must cover exactly the incoming rows"
            );
            let mut accounted = BTreeSet::new();
            for id in removed {
                ensure!(
                    base.contains_key(&id) && accounted.insert(id),
                    "unknown or duplicate removal"
                );
            }
            for task in &mut incoming {
                let id = mapping
                    .get(&task.id)
                    .and_then(Value::as_str)
                    .context("unmapped line")?;
                ensure!(
                    !id.is_empty()
                        && id
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)),
                    "invalid mapped ID"
                );
                ensure!(
                    accounted.insert(id.to_owned()),
                    "duplicate or removed mapped ID"
                );
                ensure!(
                    base.contains_key(id) || !local.contains_key(id),
                    "mapped ID collides with local task"
                );
                task.id = id.to_owned();
            }
            ensure!(
                base.keys().all(|id| accounted.contains(id)),
                "explicitly map or remove every prior ID"
            );
        } else {
            ensure!(
                args.get("mapping").is_none() && args.get("removed").is_none(),
                "stable sources do not accept line mappings"
            );
        }
        let upstream = map(&incoming)?;
        let mut merged = vec![];
        let mut conflicts = vec![];
        let mut seen = BTreeSet::new();
        for item in self.original.iter().chain(incoming.iter()) {
            let id = &item.id;
            if !seen.insert(id) {
                continue;
            }
            let b = base.get(id);
            let l = local.get(id);
            let r = upstream.get(id);
            match (b, l, r) {
                (Some(old), Some(here), Some(there)) => {
                    let mut record = here.clone();
                    for (field, new) in there.as_object().unwrap() {
                        if field == "origin" {
                            continue;
                        }
                        if old[field] == *new || here[field] == *new {
                            continue;
                        }
                        if old[field] == here[field] {
                            record[field] = new.clone();
                        } else {
                            conflicts.push(json!({"id":id,"field":field}));
                        }
                    }
                    if record != *here
                        || old["origin"]["reported_complete"]
                            != there["origin"]["reported_complete"]
                    {
                        record["origin"] = there["origin"].clone();
                    }
                    merged.push(record);
                }
                (None, Some(here), None) => merged.push(here.clone()),
                (None, None, Some(there)) => merged.push(there.clone()),
                (Some(old), Some(here), None)
                    if same_contract(old, here) && self.status[id] == "pending" => {}
                (Some(old), None, Some(there)) if same_contract(old, there) => {}
                _ => conflicts.push(json!({"id":id,"field":"existence"})),
            }
        }
        let (duplicates, _) = crate::import::reconciliation(&merged);
        let (_, claims) =
            crate::import::reconciliation(&incoming.iter().map(|t| json!(t)).collect::<Vec<_>>());
        let mut result = json!({"duplicate_candidates":duplicates,"reported_claims":claims,"revision":self.revision,"tasks":merged,"conflicts":conflicts,
            "digest":preview["digest"],"unchanged":self.import_base == incoming,"baseline":incoming});
        if markdown || args.get("field_map").is_some() {
            let review = json!([self.digest, args["plan_id"], &result]);
            result["review"] = json!(blake3::hash(review.to_string().as_bytes())
                .to_hex()
                .to_string());
        }
        Ok(result)
    }
}
