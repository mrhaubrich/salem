//! Aggregate by UTC completion day. Forget individual receipts after the
//! admissible replay window. Nothing here is a source of task verification.
use super::*;
use std::collections::BTreeMap;
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Window {
    tasks: u64,
    accepted: u64,
    totals: BTreeMap<String, (u64, u64)>,
}
impl Window {
    fn add(&mut self, sums: &BTreeMap<String, u64>, accepted: bool) -> Result<()> {
        self.tasks += 1;
        self.accepted += u64::from(accepted);
        for (name, v) in sums {
            let pair = self.totals.entry(name.clone()).or_default();
            pair.0 = pair.0.checked_add(*v).context("metric overflow")?;
            pair.1 += 1;
        }
        Ok(())
    }
    fn report(&self) -> Value {
        let mut totals = json!({});
        let mut coverage = json!({});
        let mut measured = json!({});
        for &name in execution::METRICS.iter().chain(execution::COUNTS) {
            let (sum, count) = self.totals.get(name).copied().unwrap_or_default();
            totals[name] = json!((count > 0 && count == self.tasks).then_some(sum));
            coverage[name] = json!(count);
            measured[name] = json!((count > 0).then_some(sum));
        }
        let mut per = json!({});
        for k in [
            "model_tokens",
            "duration_ms",
            "premium_calls",
            "cost_usd_micros",
            "provider_calls",
            "review_ms",
            "orchestration_ms",
        ] {
            per[k] = json!(totals[k]
                .as_u64()
                .filter(|_| self.accepted > 0)
                .map(|n| n as f64 / self.accepted as f64));
        }
        let ratio = |k: &str, n: u64| {
            totals[k]
                .as_u64()
                .filter(|_| n > 0)
                .map(|v| v as f64 / n as f64)
        };
        json!({"tasks":self.tasks,"accepted":self.accepted,"totals":totals,"measured_tasks":coverage,"measured_subtotals":measured,"per_accepted":per,"first_pass_rate":ratio("first_pass",self.tasks),"rework_rate":ratio("reworked",self.tasks),"context_reuse_rate":ratio("cache_hits",totals["cache_lookups"].as_u64().unwrap_or(0))})
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct History {
    pub(super) since: u64,
    pub(super) days: u64,
    pub(super) seen: BTreeMap<String, u64>,
    daily: BTreeMap<u64, Window>,
}
impl History {
    pub(super) fn new(t: u64) -> Self {
        Self {
            since: t,
            days: 14,
            seen: BTreeMap::new(),
            daily: BTreeMap::new(),
        }
    }
    pub(super) fn valid(&self) -> bool {
        (1..=30).contains(&self.days)
            && self.seen.len() <= 1024
            && self.seen.keys().all(|k| valid_id(k))
            && self.daily.len() <= 30
            && self.daily.values().all(|w| {
                w.tasks <= 2048
                    && w.accepted <= w.tasks
                    && w.totals.iter().all(|(k, (sum, count))| {
                        *count <= w.tasks && execution::valid_sum(k, *sum, *count)
                    })
            })
    }
    pub(super) fn prune(&mut self, t: u64) {
        self.seen
            .retain(|_, stamp| t.saturating_sub(*stamp) < 86400);
        self.daily
            .retain(|day, _| (t / 86400).saturating_sub(*day) < self.days);
    }
    pub(super) fn add(
        &mut self,
        t: u64,
        sums: &BTreeMap<String, u64>,
        accepted: bool,
    ) -> Result<()> {
        self.daily.entry(t / 86400).or_default().add(sums, accepted)
    }
    pub(super) fn report(&self) -> Result<Value> {
        let mut combined = Window::default();
        let mut daily = json!({});
        for (day, w) in &self.daily {
            daily[day.to_string()] = w.report();
            combined.tasks += w.tasks;
            combined.accepted += w.accepted;
            for (k, (n, c)) in &w.totals {
                let entry = combined.totals.entry(k.clone()).or_default();
                entry.0 += n;
                entry.1 += c;
            }
        }
        Ok(json!({"retention_days":self.days,"utc_days":daily,"summary":combined.report()}))
    }
}
