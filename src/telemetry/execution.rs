//! One host attestation describes one finished task, including failed attempts.
//! Never persist the raw request or forward the idempotency key.
use super::*;
use std::collections::BTreeMap;

pub(super) const EVENT: &str = "execution_summary";
pub(super) const METRICS: &[&str] = &[
    "input_tokens",
    "output_tokens",
    "cached_input_tokens",
    "reasoning_tokens",
    "duration_ms",
    "premium_calls",
    "cost_usd_micros",
    "provider_calls",
    "cache_hits",
    "cache_lookups",
    "review_ms",
    "orchestration_ms",
    "escalations",
    "request_bytes",
    "reply_bytes",
    "rework_ms",
];
pub(super) const COUNTS: &[&str] = &[
    "attempts",
    "retries",
    "first_pass",
    "reworked",
    "escaped_defects",
    "model_tokens",
];

pub(super) fn dimension(k: &str, v: &Value) -> bool {
    let options = match k {
        "model_tier" => return matches!(v.as_u64(), Some(0..=5)),
        "effort" => "minimal low medium high xhigh mixed",
        "domain" => {
            "frontend backend mobile design data infrastructure documentation testing general mixed"
        }
        "pipeline" => "inline delegated parallel deterministic mixed",
        "provider" => "local openai anthropic google github other mixed",
        "review" => "passed failed skipped",
        "fidelity" => "passed failed deviation not_applicable",
        _ => return false,
    };
    options.split_ascii_whitespace().any(|s| v == s)
}

fn limit(k: &str) -> u64 {
    match k {
        "input_tokens" | "output_tokens" | "cached_input_tokens" | "reasoning_tokens" => {
            100_000_000
        }
        "duration_ms" | "review_ms" | "orchestration_ms" | "rework_ms" => 604_800_000,
        "request_bytes" | "reply_bytes" | "cost_usd_micros" => 1_000_000_000,
        _ => 1_000_000,
    }
}

pub(super) fn valid_sum(k: &str, v: u64, n: u64) -> bool {
    let max = match k {
        "first_pass" | "reworked" => 1,
        "attempts" | "retries" => 64,
        "escaped_defects" => 1_000_000,
        "model_tokens" => 200_000_000 * 64,
        _ if METRICS.contains(&k) => limit(k) * 64,
        _ => return false,
    };
    v <= max * n
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    receipt: String,
    completed_at: u64,
    accepted: bool,
    #[serde(default)]
    dimensions: BTreeMap<String, Value>,
    attempts: Vec<BTreeMap<String, u64>>,
    escaped_defects: Option<u64>,
}
impl Observation {
    fn totals(&self) -> Result<BTreeMap<String, u64>> {
        let n = self.attempts.len() as u64;
        ensure!(
            (1..=64).contains(&n) && self.dimensions.iter().all(|(k, v)| dimension(k, v)),
            "invalid execution dimensions or attempts"
        );
        for a in &self.attempts {
            ensure!(
                a.iter()
                    .all(|(k, v)| METRICS.contains(&k.as_str()) && *v <= limit(k)),
                "invalid execution measurement"
            );
            for (sub, total) in [
                ("cached_input_tokens", "input_tokens"),
                ("reasoning_tokens", "output_tokens"),
                ("cache_hits", "cache_lookups"),
                ("review_ms", "duration_ms"),
                ("orchestration_ms", "duration_ms"),
                ("rework_ms", "duration_ms"),
            ] {
                ensure!(
                    a.get(sub).zip(a.get(total)).is_none_or(|(x, y)| x <= y),
                    "invalid execution subset"
                );
            }
        }
        let mut sums = BTreeMap::from([
            ("attempts".into(), n),
            ("retries".into(), n - 1),
            ("first_pass".into(), u64::from(self.accepted && n == 1)),
            ("reworked".into(), u64::from(n > 1)),
        ]);
        if let Some(v) = self.escaped_defects {
            ensure!(v <= 1_000_000, "invalid defect count");
            sums.insert("escaped_defects".into(), v);
        }
        for &k in METRICS {
            if let Some(total) = self.attempts.iter().map(|a| a.get(k)).sum::<Option<u64>>() {
                sums.insert(k.into(), total);
            }
        }
        if let (Some(i), Some(o)) = (sums.get("input_tokens"), sums.get("output_tokens")) {
            sums.insert("model_tokens".into(), i + o);
        }
        Ok(sums)
    }
}

impl Store {
    pub(super) fn observe(&self, input: &Value, transport: &str) -> Result<Value> {
        let disabled = json!({"recorded":false,"reason":"disabled"});
        if ci() || !self.file().is_file() {
            return Ok(disabled);
        }
        let lock = self.lock(false)?;
        let mut state = self.load()?;
        let Some(stats) = state.execution.as_ref() else {
            return Ok(disabled);
        };
        let o: Observation = serde_json::from_value(input.clone())
            .map_err(|_| anyhow::anyhow!("invalid execution observation"))?;
        let t = now();
        ensure!(
            valid_id(&o.receipt)
                && o.completed_at >= stats.since
                && o.completed_at <= t
                && t - o.completed_at < 86400
                && t / 86400 - o.completed_at / 86400 < stats.days,
            "invalid receipt or completion time"
        );
        let sums = o.totals()?;
        state.prune(t);
        let stats = state.execution.as_mut().unwrap();
        if stats.seen.contains_key(&o.receipt) {
            return Ok(json!({"recorded":false,"replayed":true}));
        }
        ensure!(
            stats.seen.len() < 1024,
            "execution receipt capacity reached"
        );
        let mut dims = json!({"command_category":"execution","transport":transport,"salem_version":env!("CARGO_PKG_VERSION"),"os_family":env::consts::OS,"architecture":env::consts::ARCH});
        dims.as_object_mut().unwrap().extend(o.dimensions);
        stats.add(o.completed_at, &sums, o.accepted)?;
        stats.seen.insert(o.receipt, o.completed_at);
        state.enqueue_execution(t, dims, sums, o.accepted)?;
        self.save(&state)?;
        drop(lock);
        if state.due(t) && PostHog::configured().is_some() {
            schedule();
        }
        Ok(json!({"recorded":true}))
    }
}

pub(crate) fn observe(input: &Value, transport: &str) -> Result<Value> {
    if !isolated_test() && PostHog::configured().is_none() {
        return Ok(json!({"recorded":false,"reason":"disabled"}));
    }
    Store::global(!cfg!(any(debug_assertions, test)))?.observe(input, transport)
}
