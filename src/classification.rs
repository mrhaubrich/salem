//! Only normalized signals are memoized. Never cache catalog IDs or task text.
use super::*;
use std::cell::RefCell;
thread_local! {
 static CACHE:RefCell<BTreeMap<String,Value>>=const {RefCell::new(BTreeMap::new())};
}
impl State {
    pub(super) fn classify(&self, id: &str, args: &Value, knowledge: &Value, stale: bool) -> Value {
        let t = &self.tasks[id];
        let contract = self.contract_key(id).ok();
        let failed = self.failures.get(id).copied().unwrap_or_default();
        let evidence = self
            .evidence
            .get(id)
            .filter(|_| !stale && self.status[id] == "verified")
            .map(|e| e["passed"].clone());
        let inputs = json!([
            contract,
            knowledge["evidence"].as_array().filter(|a| !a.is_empty()),
            stale,
            failed,
            evidence,
            self.pending_review(id),
            t.requires,
            t.dependencies
        ]);
        let key = blake3::hash(inputs.to_string().as_bytes())
            .to_hex()
            .to_string();
        let cached = CACHE.with(|cache| cache.borrow().get(&key).cloned());
        let mut result = if let Some(hit) = cached {
            hit
        } else {
            let text =
                format!("{} {} {}", t.objective, t.acceptance, t.steps.join(" ")).to_lowercase();
            let has = |words: &[&str]| {
                words
                    .iter()
                    .any(|w| text.split(|c: char| !c.is_alphanumeric()).any(|v| v == *w))
            };
            let security = has(&[
                "auth",
                "authentication",
                "autenticação",
                "oauth",
                "password",
                "credentials",
                "security",
                "login",
                "authorization",
                "jwt",
            ]);
            let destructive = has(&[
                "drop",
                "delete",
                "migration",
                "migrate",
                "truncate",
                "irreversible",
                "excluir",
                "migração",
            ]);
            let api = has(&["endpoint", "api", "http", "rest"]);
            let typo = has(&["typo", "spelling", "ortografia", "misspelling"]);
            let scope = t.files.len() + t.read_files.len();
            let domain = if security {
                "security"
            } else if destructive {
                "data"
            } else if api {
                "api"
            } else if typo {
                "copy"
            } else {
                "general"
            };

            let signals = json!({"difficulty":t.difficulty,"risk":t.risk,"uncertainty":t.uncertainty,"scope":scope,
 "domain":domain,"reversibility":if destructive{"low"}else{"unspecified"},"dependencies":t.requires.len()+t.dependencies.len(),
 "context":t.constraints.len()+t.requirements.len()+t.decisions.len()+self.pinned(id).len(),"testable":t.check.is_some(),
 "failed_checks":failed,"contract":contract,"evidence":evidence,"hold":self.pending_review(id)});
            let high = knowledge["high_risk"] == true
                || knowledge["conflicts"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty())
                || stale
                || security
                || destructive
                || t.risk >= 4
                || t.uncertainty >= 4
                || t.difficulty >= 4
                || failed > 0;
            let simple = domain == "copy"
                && t.difficulty <= 2
                && scope <= 2
                && t.risk <= 2
                && t.uncertainty <= 2
                && t.requires.is_empty()
                && t.dependencies.is_empty()
                && t.constraints.is_empty()
                && t.requirements.is_empty()
                && self.pinned(id).is_empty();
            let class = if high {
                "critical"
            } else if simple {
                "routine"
            } else {
                "standard"
            };
            let gap = evidence != Some(json!(true))
                && domain == "general"
                && (t.uncertainty >= 3 || t.files.is_empty() && t.check.is_none());
            let value = json!({"fingerprint":key.clone(),"class":class,"signals":signals,"interpretation_needed":gap});
            CACHE.with(|cache| {
                let mut map = cache.borrow_mut();
                if map.len() >= 512 {
                    map.clear();
                }
                map.insert(key, value.clone());
            });
            value
        };
        if result["interpretation_needed"] == true {
            let catalog = args.get("refreshed_catalog").unwrap_or(&args["catalog"]);
            result["lightweight"] = lightweight(catalog, args);
        }
        result
    }
}
fn lightweight(catalog: &Value, args: &Value) -> Value {
    let limited = !matches!(crate::budget::Budget::resolve(args), Ok(None));
    let mut options = Vec::new();
    let openai = |s: &Value| {
        s.as_str()
            .is_some_and(|v| v.eq_ignore_ascii_case("openai") || v.eq_ignore_ascii_case("codex"))
    };
    if catalog["availability"] == "current" {
        for m in catalog["models"].as_array().into_iter().flatten() {
            let Some(id) = m["id"].as_str().filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            if limited
                && (crate::budget::band(catalog, m) != Some(0)
                    || args["runtime"]["reasoning_control"] == false
                    || !m
                        .get("reasoning_efforts")
                        .unwrap_or(&m["reasoning"])
                        .as_array()
                        .is_some_and(|opts| {
                            opts.iter().any(|v| {
                                matches!(v.as_str(), Some("low" | "medium" | "high" | "xhigh"))
                            })
                        })
                    || (args["runtime"]["switching"] == false
                        && args["runtime"]["current_model"] != id)
                    || (args["override"].get("model").is_some() && args["override"]["model"] != id))
            {
                continue;
            }
            if m["available"] != true
                || ["paid", "requires_approval"]
                    .iter()
                    .any(|k| m.get(k).is_some_and(|v| v != false))
            {
                continue;
            }
            let tier = m["tier"].as_u64().unwrap_or(0);
            if !limited
                && (openai(&catalog["provider"])
                    || openai(&m["provider"])
                    || id.eq_ignore_ascii_case("terra")
                    || id.eq_ignore_ascii_case("astra"))
                && !m["tier_name"]
                    .as_str()
                    .unwrap_or(id)
                    .eq_ignore_ascii_case("luna")
            {
                continue;
            }
            if m.get("capabilities").is_some_and(|c| {
                c["reasoning"] != true
                    && c["reasoning"].as_u64().unwrap_or(0) == 0
                    && !c
                        .as_array()
                        .is_some_and(|a| a.iter().any(|x| x == "reasoning"))
            }) {
                continue;
            }
            if tier > 0 {
                options.push((tier, m["relative_cost"].as_u64().unwrap_or(tier), id));
            }
        }
    }
    json!({"model":options.into_iter().min().map(|x|x.2),"dispatch":false,"paid_escalation":false})
}
