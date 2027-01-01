//! Stateless advice only. The caller owns discovery, permissions and dispatch.
use crate::calibration::{Calibration, Route};
use anyhow::{ensure, Result};
use serde_json::{json, Value};

pub fn advise(args: &Value) -> Result<Value> {
    advise_prepared(args, false)
}
pub(crate) fn advise_prepared(args: &Value, prepared: bool) -> Result<Value> {
    let task = &args["task"];
    ensure!(task.is_object(), "task object required");
    if crate::budget::Budget::resolve(args)?.is_some()
        || args.get("role").is_some()
        || task.get("routing").is_some()
    {
        return resolve(args, prepared);
    }
    let high = task["risk"] == "high" || task["risk"].as_u64().unwrap_or(0) >= 4;
    let difficulty = task["difficulty"].as_u64().unwrap_or(3);
    let class = if high || difficulty >= 4 || task["failed_checks"].as_u64().unwrap_or(0) > 0 {
        "advanced"
    } else if difficulty <= 2 {
        "routine"
    } else {
        "standard"
    };
    let answer = |model: Option<&str>, reason: &str, confidence: &str| {
        json!({
            "required":false,"outcome":if model.is_some(){"recommend"}else{"abstain"},
            "model":model,"reason":reason,"confidence":confidence,"class":class,
            "paid_escalation":false
        })
    };
    let skip = |why: &str| answer(None, why, "none");
    let catalog = args.get("refreshed_catalog").unwrap_or(&args["catalog"]);
    if catalog["availability"] != "current" || !catalog["models"].is_array() {
        return Ok(skip("capability_data_unavailable"));
    }
    let models = catalog["models"].as_array().unwrap();
    let explicit = args["override"]["model"].as_str();
    let preferred = args["preferences"]["model"].as_str();
    let mut candidates = Vec::new();
    for model in models {
        let Some(id) = model["id"].as_str().filter(|v| !v.is_empty()) else {
            continue;
        };
        if model["available"] != true || model["paid"] == true || model["requires_approval"] == true
        {
            continue;
        }
        if explicit == Some(id) {
            return Ok(answer(Some(id), "user_override", "high"));
        }
        let Some(skills) = model["capabilities"].as_array() else {
            continue;
        };
        if let Some(needs) = task["capabilities"].as_array() {
            if !needs.iter().all(|s| s.is_string() && skills.contains(s)) {
                continue;
            }
        } else if model["class"] != class {
            continue;
        }
        if model.get("class").is_some() && model["class"] != class {
            continue;
        }
        candidates.push(id);
    }
    if explicit.is_some() {
        return Ok(skip("override_unavailable"));
    }
    if task["ambiguity"] == "high" || task["uncertainty"].as_u64().unwrap_or(0) >= 4 {
        return Ok(skip("task_ambiguous"));
    }
    if let Some(id) = preferred.filter(|id| candidates.contains(id)) {
        return Ok(answer(Some(id), "preferred_model", "high"));
    }
    let Some(id) = candidates.first() else {
        return Ok(skip("no_suitable_model"));
    };
    if preferred.is_some() && args.get("refreshed_catalog").is_some() {
        return Ok(answer(
            Some(id),
            "preferred_model_unavailable_refreshed",
            "high",
        ));
    }
    if high && task["effort"] == "low" {
        return Ok(answer(Some(id), "risk_overrides_effort", "medium"));
    }
    Ok(answer(Some(id), "capability_match", "high"))
}

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const ROLES: [&str; 11] = [
    "research",
    "planning",
    "architecture",
    "implementation",
    "test_design",
    "test_implementation",
    "verification",
    "debugging",
    "review",
    "replanning",
    "documentation",
];
pub(crate) const EFFORTS: [&str; 5] = ["minimal", "low", "medium", "high", "xhigh"];

#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, default)]
pub struct Rule {
    #[serde(skip_serializing_if = "Option::is_none")]
    tier: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    context_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    capabilities: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    independent: bool,
}
pub type Policy = BTreeMap<String, Rule>;

pub fn validate(policy: &Policy) -> Result<()> {
    for (role, rule) in policy {
        ensure!(
            ROLES.contains(&role.as_str()),
            "unknown routing role {role}"
        );
        if let Some(tier) = rule.tier {
            ensure!((1..=5).contains(&tier), "model tier must be 1..5");
        }
        if let Some(effort) = &rule.reasoning {
            ensure!(
                EFFORTS.contains(&effort.as_str()),
                "unsupported reasoning effort"
            );
        }
        ensure!(
            rule.capabilities.iter().all(|c| !c.trim().is_empty()),
            "empty capability"
        );
    }
    Ok(())
}

fn resolve(args: &Value, prepared: bool) -> Result<Value> {
    let task = &args["task"];
    let policy: Policy = serde_json::from_value(task.get("routing").cloned().unwrap_or(json!({})))?;
    validate(&policy)?;
    for k in ["delegation", "switching", "reasoning_control"] {
        ensure!(
            args["runtime"].get(k).is_none_or(Value::is_boolean),
            "invalid runtime control"
        );
    }
    if let Some(values) = args.get("failures") {
        ensure!(
            values.as_object().is_some_and(|counts| counts
                .iter()
                .all(|(k, v)| ROLES.contains(&k.as_str()) && v.is_u64())),
            "invalid role failures"
        );
    }
    let profile = args.get("profile").map_or(Some("balanced"), Value::as_str);
    ensure!(
        matches!(
            profile,
            Some("balanced" | "economy" | "quality" | "performance")
        ),
        "invalid profile"
    );
    let role = args.get("role").map_or(Some("all"), Value::as_str);
    let calibration = args
        .get("calibration")
        .map(Calibration::parse)
        .transpose()?;
    let mut results = json!({});
    for name in ROLES {
        if role == Some("all") || role == Some(name) {
            let rule = policy.get(name).cloned().unwrap_or_default();
            let result = select(args, name, &rule, calibration.as_ref(), prepared)?;
            if role != Some("all") {
                return Ok(result);
            }
            results[name] = result;
        }
    }
    ensure!(role == Some("all"), "unknown role");
    Ok(json!({"roles":results,"required":false,"paid_escalation":false}))
}

fn rating(model: &Value, skill: &str) -> u64 {
    let fallback = match model["class"].as_str() {
        Some("routine") => 1,
        Some("standard") => 2,
        Some("advanced") => 3,
        _ => 0,
    };
    model["ratings"][skill]
        .as_u64()
        .or_else(|| model["capabilities"][skill].as_u64())
        .or_else(|| model["tier"].as_u64())
        .unwrap_or(fallback)
}

struct Candidate<'a> {
    id: &'a str,
    version: Option<&'a str>,
    catalog_tier: Option<u64>,
    band: Option<u64>,
    level: u64,
    cost: u64,
    latency: u64,
    score: (u64, u64, u64),
    reuse: bool,
    effort: Option<usize>,
    supported_efforts: Option<&'a [Value]>,
}

impl<'a> Candidate<'a> {
    fn route(&self, effort: usize) -> Option<Route<'a>> {
        Some(Route {
            model: self.id,
            version: self.version?,
            effort: EFFORTS[effort],
        })
    }
}

fn select<'a>(
    args: &'a Value,
    role: &'a str,
    rule: &Rule,
    calibration: Option<&Calibration<'a>>,
    prepared: bool,
) -> Result<Value> {
    let task = &args["task"];
    let hard = task["risk"] == "high" || task["risk"].as_u64().unwrap_or(0) >= 4;
    let uncertain = task["ambiguity"] == "high" || task["uncertainty"].as_u64().unwrap_or(0) >= 4;
    let d = task["difficulty"].as_u64().unwrap_or(3).clamp(1, 5);
    let skill = match role {
        "implementation" | "test_implementation" => "coding",
        "planning" | "replanning" => "reasoning",
        "test_design" => "testing",
        _ => role,
    };
    let budget = crate::budget::Budget::resolve(args)?;
    let execution = matches!(role, "implementation" | "test_implementation");
    let complex = hard || uncertain || d >= 4 || task["failed_checks"].as_u64().unwrap_or(0) > 0;
    let specialist = budget.is_some_and(|b| {
        b.allows_specialist(role, hard || uncertain)
            && (b == crate::budget::Budget::Flexible || role == "review" || (complex && !prepared))
    });
    let reduced = execution && prepared && budget.is_some();
    let base = match role {
        "documentation" | "test_implementation" => d.div_ceil(3),
        "implementation" | "research" => (d - 1).max(1),
        "architecture" | "replanning" => d + 1,
        "verification" => 0,
        _ => d,
    };
    let floor = match role {
        "review" | "architecture" | "planning" | "test_design" | "replanning"
            if hard || uncertain =>
        {
            4
        }
        "implementation" | "debugging" if hard => 3,
        _ => 0,
    };
    let failures = args["failures"][role]
        .as_u64()
        .unwrap_or_else(|| {
            if role == "debugging" {
                task["failed_checks"].as_u64().unwrap_or(0)
            } else {
                0
            }
        })
        .min(5);
    let independent = role == "review" || rule.independent;
    let needs_agent = rule.context_tokens.is_some()
        || independent
        || rule.reasoning.is_some()
        || !rule.capabilities.is_empty();
    let tier = (rule
        .tier
        .map(u64::from)
        .unwrap_or(if reduced { 1 } else { base })
        .max(if reduced { 0 } else { floor })
        .max(u64::from(needs_agent))
        + failures)
        .min(5);
    let effort = rule
        .reasoning
        .as_ref()
        .and_then(|v| EFFORTS.iter().position(|x| x == v))
        .map(|n| (n + failures as usize).min(4))
        .unwrap_or(tier.min(4) as usize);
    let runtime = &args["runtime"];
    let mut out = json!({"role":role,"tier":tier,"skill":skill,"independent":independent,
        "required":false,"paid_escalation":false,"model":null,"reasoning":null,
        "outcome":"abstain","mode":if independent{"delegate"}else{"inline"},
        "activation":if matches!(role,"debugging"|"replanning"){"on_demand"}else{"as_needed"},
        "context_tokens":rule.context_tokens,"escalated":failures>0,"capabilities":rule.capabilities});
    if let Some(b) = budget {
        out["budget"] = json!({"effective":b,"higher_allowed":specialist,"prepared":prepared,
        "next_if_blocked":["split","replan","defer","request_approval"]});
        if complex && execution && !prepared {
            out["reason"] = json!("current_recipe_required");
            return Ok(out);
        }
    }
    if tier == 0 {
        out["mode"] = json!("deterministic");
        out["outcome"] = json!("run_checks");
        return Ok(out);
    }
    out["requested_reasoning"] = json!(EFFORTS[effort]);
    if independent && runtime["delegation"] == false {
        out["reason"] = json!("independent_agent_required");
        return Ok(out);
    }
    let catalog = args.get("refreshed_catalog").unwrap_or(&args["catalog"]);
    let Some(models) = catalog["models"]
        .as_array()
        .filter(|_| catalog["availability"] == "current")
    else {
        out["reason"] = json!("capability_data_unavailable");
        return Ok(out);
    };
    let forced = args["override"]["model"].as_str();
    let preferred = args["preferences"]["model"].as_str();
    let current = runtime["current_model"].as_str();
    let mut candidates = Vec::new();
    let mut ids = BTreeSet::new();
    let mut rejected = json!({});
    for m in models {
        let Some(id) = m["id"].as_str().filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        ensure!(ids.insert(id), "duplicate model id");
        let level = rating(m, skill);
        if budget.is_some() {
            let Some(band) = crate::budget::band(catalog, m) else {
                rejected[id] = json!("unknown_cost_band");
                continue;
            };
            if band > 0
                && (!specialist
                    || runtime["authorized_models"][role] != id
                    || m["relative_cost"].as_u64().is_none())
            {
                rejected[id] = json!("budget_or_authorization");
                continue;
            }
        }
        if independent && runtime["cross_model_review"] == true && current == Some(id) {
            rejected[id] = json!("same_model");
            continue;
        }
        if rule
            .context_tokens
            .is_some_and(|n| m["context_window"].as_u64().unwrap_or(0) < n)
        {
            rejected[id] = json!("context");
            continue;
        }
        if m["available"] != true
            || ["paid", "requires_approval"]
                .iter()
                .any(|k| m.get(k).is_some_and(|v| v != false))
            || !(tier..=5).contains(&level)
            || forced.is_some_and(|v| v != id)
            || (runtime["switching"] == false && current != Some(id))
        {
            rejected[id] = json!(if m["available"] != true {
                "unavailable"
            } else if m["paid"] == true || m["requires_approval"] == true {
                "approval_required"
            } else if !(tier..=5).contains(&level) {
                "skill"
            } else {
                "runtime_or_override"
            });
            continue;
        }
        let caps = &m["capabilities"];
        let supports = |key: &str| {
            caps.as_array().is_some_and(|a| a.iter().any(|v| v == key))
                || caps[key] == true
                || caps[key].as_u64().unwrap_or(0) > 0
        };
        if !rule.capabilities.iter().all(|k| supports(k)) {
            rejected[id] = json!("capabilities");
            continue;
        }
        if let Some(needs) = task.get("capabilities") {
            ensure!(
                needs
                    .as_array()
                    .is_some_and(|a| a.iter().all(Value::is_string)),
                "invalid task capabilities"
            );
            if !needs
                .as_array()
                .unwrap()
                .iter()
                .all(|k| supports(k.as_str().unwrap()))
            {
                rejected[id] = json!("task_capabilities");
                continue;
            }
        }
        let supported_efforts = m
            .get("reasoning_efforts")
            .unwrap_or(&m["reasoning"])
            .as_array()
            .filter(|_| runtime["reasoning_control"] != false)
            .map(Vec::as_slice);
        let chosen = supported_efforts.and_then(|options| {
            (0..EFFORTS.len())
                .filter(|i| (budget.is_none() && rule.reasoning.is_none()) || *i >= effort)
                .filter(|i| options.iter().any(|o| o == EFFORTS[*i]))
                .min_by_key(|i| (i.abs_diff(effort), *i < effort))
        });
        if (rule.reasoning.is_some() || budget.is_some()) && chosen.is_none() {
            rejected[id] = json!("reasoning");
            continue;
        }
        let cost = m["relative_cost"].as_u64().unwrap_or(level);
        let latency = m["relative_latency"].as_u64().unwrap_or(level);
        let reuse = !independent && current == Some(id);
        let score = match args["profile"].as_str() {
            Some("performance") => (latency, cost, level),
            Some("quality") => (5 - level, cost, latency),
            Some("economy") => (cost, level, latency),
            _ => (cost.saturating_add(latency), level, cost),
        };
        candidates.push(Candidate {
            id,
            version: m["version"].as_str(),
            band: crate::budget::band(catalog, m),
            catalog_tier: m["tier"].as_u64(),
            level,
            cost,
            latency,
            score,
            reuse,
            effort: chosen,
            supported_efforts,
        });
    }
    candidates.sort_by_key(|candidate| {
        (
            budget.map(|_| (candidate.band, candidate.cost)),
            preferred != Some(candidate.id),
            candidate.score,
            !candidate.reuse,
            candidate.id,
        )
    });
    if let Some(baseline) = candidates.first() {
        let calibrated = calibration
            .filter(|_| {
                forced.is_none() && preferred.is_none() && !hard && !uncertain && failures == 0
            })
            .and_then(|history| {
                let domain = task["domain"].as_str()?;
                let baseline_effort = baseline.effort?;
                let prior = baseline.route(baseline_effort)?;
                let minimum = if rule.reasoning.is_some() {
                    baseline_effort
                } else {
                    effort
                };
                let alternatives = candidates
                    .iter()
                    .enumerate()
                    .filter(|(_, candidate)| {
                        (budget.is_none() || candidate.id == baseline.id)
                            && candidate.level == baseline.level
                            && match (candidate.catalog_tier, baseline.catalog_tier) {
                                (Some(candidate_tier), Some(baseline_tier)) => {
                                    candidate_tier <= baseline_tier
                                }
                                (None, None) => true,
                                _ => false,
                            }
                            && candidate.cost <= baseline.cost
                            && candidate.latency <= baseline.latency
                            && (!baseline.reuse || candidate.reuse)
                    })
                    .flat_map(|(index, candidate)| {
                        (minimum..=baseline_effort).rev().filter_map(move |effort| {
                            let options = candidate.supported_efforts?;
                            if !options.iter().any(|value| value == EFFORTS[effort]) {
                                return None;
                            }
                            Some((index, candidate.route(effort)?))
                        })
                    });
                history.choose(role, domain, prior, alternatives)
            });
        let (selected, reasoning) = if let Some((index, reasoning, evidence)) = calibrated {
            out["calibration"] = evidence;
            out["reason"] = json!("historical_calibration");
            (index, Some(reasoning))
        } else {
            out["reason"] = json!("capability_match");
            (0, baseline.effort.map(|effort| EFFORTS[effort]))
        };
        for (index, candidate) in candidates.iter().enumerate() {
            if index != selected {
                rejected[candidate.id] = json!("lower_rank");
            }
        }
        let id = candidates[selected].id;
        out["fallback"] = json!(preferred.is_some_and(|v| v != id));
        out["cross_model"] = json!(independent && current.is_some_and(|v| v != id));
        out["model"] = json!(id);
        out["reasoning"] = json!(reasoning);
        out["outcome"] = json!("recommend");
        if current.is_some() && current != Some(id) && runtime["delegation"] == true {
            out["mode"] = json!("delegate")
        }
    } else {
        out["reason"] = json!(if forced.is_some() {
            "override_unavailable"
        } else {
            "no_suitable_model"
        });
    }
    out["rejected"] = rejected;
    Ok(out)
}
