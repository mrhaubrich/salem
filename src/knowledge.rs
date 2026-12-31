//! Read-only, task-scoped host advice. Never open provider URLs or persist responses.
use super::*;
#[path = "providers.rs"]
mod providers;

fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|x| x.is_ascii_alphanumeric() || b"._-".contains(&x))
}

impl State {
    pub(crate) fn knowledge(&self, args: &Value) -> Result<Value> {
        let id = nonempty(args, "id")?;
        let task = self.tasks.get(&id).context("unknown task")?;
        let k = &args["knowledge"];
        let rev = k["source_revision"].as_str().filter(|s| safe_id(s));
        let mut evidence = Vec::new();
        let mut degraded = BTreeSet::new();
        let mut calls = BTreeMap::new();
        let mut covered = BTreeSet::new();
        let mut risks: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut seen = BTreeSet::new();
        let catalog = k["providers"].as_array();
        if catalog.is_none_or(Vec::is_empty) || k["offline"] == true {
            degraded.insert("offline");
        }
        if rev.is_none() {
            degraded.insert("missing_source_revision");
        }
        let caps: Vec<String> = serde_json::from_value(
            k.get("capabilities")
                .cloned()
                .unwrap_or_else(|| json!(["risk"])),
        )?;
        ensure!(
            caps.len() <= 8
                && caps.iter().all(|s| matches!(
                    s.as_str(),
                    "symbol"
                        | "semantic"
                        | "calls"
                        | "dependency"
                        | "risk"
                        | "health"
                        | "overview"
                        | "architecture"
                )),
            "invalid capabilities"
        );
        let paths: BTreeSet<_> = task
            .files
            .iter()
            .chain(&task.read_files)
            .filter(|s| planning::scope(s).is_some())
            .collect();
        if let (Some(providers), Some(revision)) = (catalog.filter(|_| k["offline"] != true), rev) {
            ensure!(providers.len() <= 32, "too many providers");
            for p in providers {
                let name = nonempty(p, "id")?;
                ensure!(
                    safe_id(&name) && seen.insert(name.clone()),
                    "invalid or duplicate provider"
                );
                if p["available"] != true {
                    degraded.insert("unavailable");
                    continue;
                }
                if p["indexed_revision"] != revision {
                    degraded.insert("stale");
                    continue;
                }
                let scope: Vec<_> = paths
                    .iter()
                    .filter(|path| {
                        p["scope"]
                            .as_array()
                            .is_some_and(|a| a.iter().any(|v| v.as_str() == Some(path.as_str())))
                    })
                    .map(|s| (*s).clone())
                    .collect();
                if scope.is_empty() {
                    degraded.insert("no_granted_scope");
                    continue;
                }
                let kind = p["kind"].as_str().unwrap_or_default();
                let cost = p["cost"].as_u64().unwrap_or(u64::MAX);
                let tools = p["tools"].as_array().map(Vec::as_slice).unwrap_or_default();
                ensure!(tools.len() <= 128, "too many provider tools");
                let mut tool_names = BTreeSet::new();
                if tools
                    .iter()
                    .filter_map(|t| t["name"].as_str())
                    .any(|n| !tool_names.insert(n))
                {
                    degraded.insert("ambiguous_catalog");
                    continue;
                }
                for (priority, cap) in caps.iter().enumerate() {
                    for tool in tools {
                        let Some(arguments) = providers::resolve(
                            kind,
                            cap,
                            tool,
                            &k["query"],
                            &scope,
                            p["workspace"] == true,
                        ) else {
                            continue;
                        };
                        if !p["grants"]
                            .as_array()
                            .is_some_and(|g| g.contains(&tool["name"]))
                        {
                            degraded.insert("not_granted");
                            continue;
                        }
                        calls.insert((priority,cost,name.clone()),json!({"provider":name,"capability":cap,"tool":tool["name"],"arguments":arguments,"scope":scope,"indexed_revision":revision}));
                        let entries = p["evidence"]
                            .as_array()
                            .map(Vec::as_slice)
                            .unwrap_or_default();
                        ensure!(entries.len() <= 256, "too many evidence records");
                        for item in entries.iter().filter(|e| e["tool"] == tool["name"]) {
                            if item["indexed_revision"] != revision {
                                degraded.insert("stale_evidence");
                                continue;
                            }
                            if matches!(
                                cap.as_str(),
                                "semantic" | "symbol" | "calls" | "dependency"
                            ) && item["arguments"] != arguments
                            {
                                degraded.insert("query_mismatch");
                                continue;
                            }
                            let Ok(files) =
                                serde_json::from_value::<Vec<String>>(item["scope"].clone())
                            else {
                                degraded.insert("invalid_scope");
                                continue;
                            };
                            if files.is_empty() || files.iter().any(|f| !scope.contains(f)) {
                                degraded.insert("invalid_scope");
                                continue;
                            }
                            let confidence = item["confidence"]
                                .as_f64()
                                .filter(|n| (0.0..=1.0).contains(n));
                            if item.get("confidence").is_some() && confidence.is_none() {
                                degraded.insert("invalid_confidence");
                                continue;
                            }
                            let mut row = json!({"provider":name,"kind":kind,"tool":tool["name"],"capability":cap,"scope":files,"indexed_revision":revision,"confidence":confidence,"untrusted":true});
                            if cap == "risk" {
                                let Some(level) = item["risk"]
                                    .as_str()
                                    .filter(|s| matches!(*s, "low" | "medium" | "high"))
                                else {
                                    degraded.insert("invalid_risk");
                                    continue;
                                };
                                row["risk"] = json!(level);
                                for f in files {
                                    risks.entry(f).or_default().insert(level.to_string());
                                }
                            } else {
                                let Some(count) = item["count"].as_u64() else {
                                    degraded.insert("missing_count");
                                    continue;
                                };
                                row["count"] = json!(count);
                                if let Some(reference) = item["ref"].as_str().filter(|s| safe_id(s))
                                {
                                    row["ref"] = json!(reference);
                                }
                            }
                            evidence.push(row);
                            covered.insert(priority);
                        }
                    }
                }
            }
        }
        let next = calls
            .iter()
            .find(|((i, _, _), _)| !covered.contains(i))
            .map(|(_, v)| v);
        if covered.len() < caps.len() && next.is_none() {
            degraded.insert("missing_capability");
        }
        let conflicts: Vec<_> = risks
            .iter()
            .filter_map(|(f, r)| (r.len() > 1).then_some(f))
            .collect();
        let high_risk = risks.values().any(|r| r.contains("high"));
        Ok(
            json!({"id":id,"high_risk":high_risk,"conflicts":conflicts,"evidence":evidence,"degraded":degraded,"next_call":next,"host_dispatch_required":next.is_some()}),
        )
    }
}
