use super::{State, Task};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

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
    pub(crate) fn reimport(&self, preview: &Value) -> Result<Value> {
        let incoming: Vec<Task> = serde_json::from_value(preview["tasks"].clone())?;
        let source = incoming
            .first()
            .context("empty source")?
            .origin
            .as_ref()
            .context("origin required")?["source"]
            .clone();
        ensure!(
            matches!(
                source.as_str(),
                Some("backlog.json" | ".beads/issues.jsonl" | ".taskmaster/tasks/tasks.json")
            ),
            "incremental migration needs stable task IDs"
        );
        let base = map(&self.import_base)?;
        ensure!(
            !base.is_empty() && base.values().all(|t| t["origin"]["source"] == source),
            "not the original source"
        );
        let local = map(&self.original)?;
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
                (Some(old), Some(here), None) if old == here && self.status[id] == "pending" => {}
                (Some(old), None, Some(there)) if old == there => {}
                _ => conflicts.push(json!({"id":id,"field":"existence"})),
            }
        }
        Ok(
            json!({"revision":self.revision,"tasks":merged,"conflicts":conflicts,"digest":preview["digest"]}),
        )
    }
}
