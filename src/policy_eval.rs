//! Offline, paired policy evaluation. A replay returns configuration, not
//! permission to execute it. Guard, intent and task checks remain authoritative.
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const OPTIONAL: &[&str] = &[
    "research",
    "planning",
    "architecture",
    "test_design",
    "test_implementation",
    "debugging",
    "replanning",
    "documentation",
];
const EFFORTS: &[&str] = &["minimal", "low", "medium", "high", "xhigh"];
const MIN_PAIRS: usize = 10;
const MEASUREMENT_LIMIT: u64 = 1_000_000_000_000;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Bounds {
    contract: String,
    approved_intent: String,
    mandatory_steps: BTreeSet<String>,
    permissions: BTreeSet<String>,
    // Full guard ceilings, including a missing (unlimited) ceiling.
    cost_ceiling_micros: Option<u64>,
    credits_ceiling: Option<u64>,
    concurrency_ceiling: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    version: u64,
    bounds: Bounds,
    optional_steps: BTreeSet<String>,
    provider_calls: u64,
    compression: String,
    reuse: bool,
    context_tokens: u64,
    reasoning: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Trial {
    accepted: bool,
    checks_passed: bool,
    intent_passed: bool,
    cost_micros: u64,
    retries: u64,
    provider_calls: u64,
    context_tokens: u64,
    cache_hits: u64,
    duration_ms: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    case: String,
    baseline: Trial,
    candidate: Trial,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    action: String,
    baseline: Policy,
    candidate: Policy,
    pairs: Vec<Pair>,
    proposal: Option<String>,
    approved: Option<bool>,
}

fn label(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 128
        && v.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.:".contains(&c))
}

impl Policy {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.version > 0 && label(&self.bounds.contract) && label(&self.bounds.approved_intent),
            "invalid policy identity"
        );
        ensure!(
            self.bounds.mandatory_steps.len() <= 128
                && self.bounds.permissions.len() <= 128
                && self
                    .bounds
                    .mandatory_steps
                    .iter()
                    .chain(&self.bounds.permissions)
                    .all(|v| label(v)),
            "invalid policy bounds"
        );
        for required in ["implementation", "verification", "review"] {
            ensure!(
                self.bounds.mandatory_steps.contains(required),
                "missing mandatory step"
            );
        }
        ensure!(self.optional_steps.iter().all(|s| OPTIONAL.contains(&s.as_str())
            && !self.bounds.mandatory_steps.contains(s)), "invalid optional step");
        ensure!(
            matches!(
                self.compression.as_str(),
                "none" | "compact" | "role_packet"
            ) && self.provider_calls <= MEASUREMENT_LIMIT
                && (1..=MEASUREMENT_LIMIT).contains(&self.context_tokens),
            "invalid optimization parameters"
        );
        ensure!(
            self.reasoning
                .iter()
                .all(|(role, effort)| (OPTIONAL.contains(&role.as_str())
                    || role == "implementation"
                    || role == "review")
                    && EFFORTS.contains(&effort.as_str())),
            "invalid reasoning policy"
        );
        Ok(())
    }
}

impl Trial {
    fn validate(&self) -> Result<()> {
        ensure!(
            !self.accepted || self.checks_passed && self.intent_passed,
            "inconsistent acceptance"
        );
        ensure!(
            self.metrics().iter().all(|n| *n <= MEASUREMENT_LIMIT) && self.retries <= 64,
            "invalid trial metrics"
        );
        Ok(())
    }
    fn metrics(&self) -> [u64; 6] {
        [
            self.cost_micros,
            self.retries,
            self.provider_calls,
            self.context_tokens,
            self.cache_hits,
            self.duration_ms,
        ]
    }
}

#[derive(Default)]
struct Totals {
    accepted: u64,
    checks: u64,
    intent: u64,
    metrics: [u64; 6],
}
impl Totals {
    fn add(&mut self, t: &Trial) {
        self.accepted += u64::from(t.accepted);
        self.checks += u64::from(t.checks_passed);
        self.intent += u64::from(t.intent_passed);
        for (sum, metric) in self.metrics.iter_mut().zip(t.metrics()) {
            *sum += metric;
        }
    }
    fn report(&self, n: usize) -> Value {
        let names = [
            "cost_micros",
            "retries",
            "provider_calls",
            "context_tokens",
            "cache_hits",
            "duration_ms",
        ];
        let sums: BTreeMap<_, _> = names.into_iter().zip(self.metrics).collect();
        let per_accepted: BTreeMap<_, _> = names
            .into_iter()
            .zip(
                self.metrics
                    .map(|m| (self.accepted > 0).then_some(m as f64 / self.accepted as f64)),
            )
            .collect();
        json!({"pairs":n,"accepted":self.accepted,"checks_passed":self.checks,
            "intent_passed":self.intent,"totals":sums,"per_accepted":per_accepted})
    }
}

pub(crate) fn run(input: &Value) -> Result<Value> {
    let request: Request = serde_json::from_value(input.clone())?;
    let Request {
        action,
        baseline,
        candidate,
        mut pairs,
        proposal,
        approved,
    } = request;
    baseline.validate()?;
    candidate.validate()?;
    ensure!(
        baseline.version.checked_add(1) == Some(candidate.version),
        "candidate must increment policy version"
    );
    ensure!(
        baseline.bounds == candidate.bounds,
        "policy cannot alter mandatory checks, intent, permissions or ceilings"
    );
    // Reasoning on mandatory steps cannot be reduced or implicitly changed.
    for (role, effort) in &baseline.reasoning {
        if baseline.bounds.mandatory_steps.contains(role) {
            ensure!(
                candidate.reasoning.get(role) == Some(effort),
                "mandatory reasoning changed"
            );
        }
    }
    for (role, effort) in &candidate.reasoning {
        if candidate.bounds.mandatory_steps.contains(role) {
            ensure!(
                baseline.reasoning.get(role) == Some(effort),
                "mandatory reasoning changed"
            );
        }
    }
    ensure!(pairs.len() <= 1024, "too many policy trial pairs");
    pairs.sort_by(|a, b| a.case.cmp(&b.case));
    let mut cases = BTreeSet::new();
    let (mut before, mut after) = (Totals::default(), Totals::default());
    let mut quality_regressions = 0;
    for pair in &pairs {
        ensure!(
            label(&pair.case) && cases.insert(&pair.case),
            "invalid or duplicate trial pair"
        );
        pair.baseline.validate()?;
        pair.candidate.validate()?;
        let a = &pair.baseline;
        let b = &pair.candidate;
        before.add(a);
        after.add(b);
        if (a.accepted && !b.accepted)
            || (a.checks_passed && !b.checks_passed)
            || (a.intent_passed && !b.intent_passed)
        {
            quality_regressions += 1;
        }
    }
    let digest = blake3::hash(&serde_json::to_vec(&json!([
        1, baseline, candidate, pairs
    ]))?)
    .to_hex()
    .to_string();
    // Compare per-accepted costs with cross multiplication, including failures.
    let lower = |i: usize| {
        u128::from(after.metrics[i]) * u128::from(before.accepted)
            < u128::from(before.metrics[i]) * u128::from(after.accepted)
    };
    let non_increase = |i: usize| {
        u128::from(after.metrics[i]) * u128::from(before.accepted)
            <= u128::from(before.metrics[i]) * u128::from(after.accepted)
    };
    let reason = if pairs.len() < MIN_PAIRS
        || before.accepted < MIN_PAIRS as u64
        || after.accepted < MIN_PAIRS as u64
    {
        "insufficient_evidence"
    } else if quality_regressions != 0 {
        "quality_regression"
    } else if !non_increase(0) || !non_increase(1) {
        "cost_or_retry_regression"
    } else if ![0, 1, 2, 3, 5].into_iter().any(lower) {
        "no_measured_improvement"
    } else {
        "eligible_for_review"
    };
    let eligible = reason == "eligible_for_review";
    let selected = match action.as_str() {
        "compare" => {
            ensure!(
                proposal.is_none() && approved.is_none(),
                "compare does not activate a policy"
            );
            None
        }
        "replay" => {
            ensure!(
                proposal.as_deref() == Some(&digest) && approved == Some(true),
                "replay requires matching reviewed proposal"
            );
            ensure!(eligible, "proposal is not eligible for review");
            Some(&candidate)
        }
        "revert" => {
            ensure!(
                proposal.as_deref() == Some(&digest),
                "revert requires matching proposal"
            );
            Some(&baseline)
        }
        _ => anyhow::bail!("unknown policy evaluation action"),
    };
    Ok(
        json!({"schema":1,"proposal":digest,"action":action,"reason":reason,
        "eligible_for_review":eligible,"quality_regressions":quality_regressions,
        "baseline":before.report(pairs.len()),"candidate":after.report(pairs.len()),
        "versions":{"baseline":baseline.version,"candidate":candidate.version},
        "selected":selected,"dispatch":false,"persisted":false,"requires_host_enforcement":true}),
    )
}
