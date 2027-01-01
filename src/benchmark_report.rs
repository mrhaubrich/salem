//! Summarize host-attested paired measurements without inferring missing metrics.
use anyhow::{ensure, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trial {
    case: String,
    repeat: u32,
    variant: String,
    accepted: bool,
    fidelity: Option<bool>,
    metrics: BTreeMap<String, u64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    revision: String,
    fixture: String,
    baseline: String,
    trials: Vec<Trial>,
}
const METRICS: &[&str] = &[
    "elapsed_ms",
    "orchestration_ms",
    "verification_ms",
    "input_tokens",
    "cached_input_tokens",
    "output_tokens",
    "reasoning_tokens",
    "cost_usd_micros",
    "retries",
    "interventions",
];
fn label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

pub(crate) fn run(args: &Value) -> Result<Value> {
    let r: Report = serde_json::from_value(args.clone())?;
    ensure!(
        label(&r.revision) && label(&r.fixture) && label(&r.baseline),
        "invalid report identity"
    );
    ensure!(r.trials.len() <= 100_000, "too many trials");
    let mut seen = BTreeSet::new();
    let mut groups: BTreeMap<&str, Vec<&Trial>> = BTreeMap::new();
    for t in &r.trials {
        ensure!(
            label(&t.case)
                && label(&t.variant)
                && t.repeat < 10000
                && seen.insert((&t.case, t.repeat, &t.variant)),
            "invalid or duplicate trial"
        );
        ensure!(
            t.metrics
                .iter()
                .all(|(k, v)| METRICS.contains(&k.as_str()) && *v <= 1_000_000_000_000),
            "invalid measurement"
        );
        if let Some((cached, total)) = t
            .metrics
            .get("cached_input_tokens")
            .zip(t.metrics.get("input_tokens"))
        {
            ensure!(cached <= total, "invalid cached tokens");
        }
        groups.entry(&t.variant).or_default().push(t);
    }
    let baseline = groups
        .get(r.baseline.as_str())
        .ok_or_else(|| anyhow::anyhow!("missing baseline"))?;
    let keys: BTreeSet<_> = baseline.iter().map(|t| (&t.case, t.repeat)).collect();
    let mut variants = json!({});
    for (name, trials) in groups {
        let actual: BTreeSet<_> = trials.iter().map(|t| (&t.case, t.repeat)).collect();
        ensure!(actual == keys, "unpaired trials");
        let accepted = trials.iter().filter(|t| t.accepted).count();
        let fidelity_measured = trials.iter().filter(|t| t.fidelity.is_some()).count();
        let fidelity_passed = trials.iter().filter(|t| t.fidelity == Some(true)).count();
        let mut metrics = json!({});
        for &metric in METRICS {
            let mut values: Vec<_> = trials
                .iter()
                .filter_map(|t| t.metrics.get(metric).copied())
                .collect();
            values.sort_unstable();
            let total: u64 = values.iter().sum();
            let complete = values.len() == trials.len() && !values.is_empty();
            let median = if values.is_empty() {
                None
            } else {
                let n = values.len();
                Some((values[(n - 1) / 2] as f64 + values[n / 2] as f64) / 2.0)
            };
            let p95 = (!values.is_empty()).then(|| values[(95 * values.len()).div_ceil(100) - 1]);
            metrics[metric] = json!({"measured":values.len(),"total":complete.then_some(total),
                "measured_subtotal":(!values.is_empty()).then_some(total),"median":median,"p95":p95,
                "per_accepted":(complete && accepted>0).then_some(total as f64 / accepted as f64)});
        }
        variants[name] = json!({"runs":trials.len(),"accepted":accepted,"failed":trials.len()-accepted,
            "fidelity_measured":fidelity_measured,"fidelity_passed":fidelity_passed,"metrics":metrics});
    }
    Ok(
        json!({"schema":1,"revision":r.revision,"fixture":r.fixture,"baseline":r.baseline,
        "variants":variants,"automatic_policy_change":false,"provenance":"caller_attested"}),
    )
}
