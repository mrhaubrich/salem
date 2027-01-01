//! Calibrates advice against a bounded, caller-supplied snapshot of local history.
use crate::routing::{EFFORTS, ROLES};
use anyhow::{ensure, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
};

const POLICY_VERSION: u8 = 1;
const MAX_HISTORY: usize = 1024;
const DAY: u64 = 86_400;
const MAX_AGE: u64 = 90 * DAY;
const RECENT_AGE: u64 = 30 * DAY;
const MIN_SAMPLES: u64 = 20;
const MIN_ACCEPTED: u64 = 10;
const MIN_RECENT_SAMPLES: u64 = 10;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation<'a> {
    receipt: &'a str,
    observed_at: u64,
    role: &'a str,
    model: &'a str,
    model_version: &'a str,
    domain: &'a str,
    effort: &'a str,
    attempts: u64,
    total_cost_micros: u64,
    accepted: bool,
    quality_bps: u64,
}

fn valid_label(label: &str) -> bool {
    !label.trim().is_empty() && label.len() <= 256
}

#[derive(Default)]
struct Cohort {
    samples: u64,
    accepted: u64,
    recent: u64,
    cost: u64,
    retries: u64,
    quality: u64,
}

impl Cohort {
    fn sufficient(&self) -> bool {
        self.samples >= MIN_SAMPLES
            && self.accepted >= MIN_ACCEPTED
            && self.recent >= MIN_RECENT_SAMPLES
    }

    fn compare_cost(&self, other: &Self) -> Ordering {
        (self.cost * other.accepted).cmp(&(other.cost * self.accepted))
    }

    fn improves(&self, baseline: &Self) -> bool {
        // Cross-multiplication compares exact ratios before display rounding.
        self.compare_cost(baseline).is_lt()
            && u128::from(self.cost) * u128::from(baseline.accepted) * 10
                <= u128::from(baseline.cost) * u128::from(self.accepted) * 9
            && self.accepted * baseline.samples >= baseline.accepted * self.samples
            && self.quality * baseline.samples >= baseline.quality * self.samples
            && self.retries * baseline.accepted <= baseline.retries * self.accepted
    }

    fn evidence(&self, route: Route<'_>) -> Value {
        json!({
            "model": route.model,
            "model_version": route.version,
            "effort": route.effort,
            "samples": self.samples,
            "accepted": self.accepted,
            "recent_samples": self.recent,
            "total_cost_micros": self.cost,
            "retries": self.retries,
            "expected_cost_per_accepted_micros": self.cost.div_ceil(self.accepted),
            "mean_quality_bps": self.quality / self.samples,
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Route<'a> {
    pub(crate) model: &'a str,
    pub(crate) version: &'a str,
    pub(crate) effort: &'static str,
}

type CohortKey<'a> = (&'a str, &'a str, &'a str, &'a str, &'a str);

pub(crate) struct Calibration<'a> {
    as_of: u64,
    cohorts: BTreeMap<CohortKey<'a>, Cohort>,
}

impl<'a> Calibration<'a> {
    pub(crate) fn parse(input: &'a Value) -> Result<Self> {
        ensure!(
            input.as_object().is_some_and(|object| object.len() == 2),
            "calibration requires as_of and history"
        );
        let as_of = input["as_of"]
            .as_u64()
            .ok_or_else(|| anyhow::anyhow!("calibration as_of must be Unix seconds"))?;
        let history = input["history"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("calibration history must be an array"))?;
        ensure!(
            history.len() <= MAX_HISTORY,
            "calibration history exceeds 1024 observations"
        );
        let mut cohorts = BTreeMap::<_, Cohort>::new();
        let mut receipts = BTreeSet::new();
        for row in history {
            let observation = Observation::deserialize(row)?;
            ensure!(
                valid_label(observation.receipt) && receipts.insert(observation.receipt),
                "missing or duplicate calibration receipt"
            );
            ensure!(
                ROLES.contains(&observation.role)
                    && EFFORTS.contains(&observation.effort)
                    && valid_label(observation.model)
                    && valid_label(observation.model_version)
                    && valid_label(observation.domain),
                "invalid calibration observation cohort"
            );
            ensure!(
                (1..=32).contains(&observation.attempts)
                    && observation.total_cost_micros <= 1_000_000_000_000
                    && observation.quality_bps <= 10_000,
                "invalid calibration observation metrics"
            );
            let Some(age) = as_of.checked_sub(observation.observed_at) else {
                continue;
            };
            if age > MAX_AGE {
                continue;
            }
            let cohort = cohorts
                .entry((
                    observation.role,
                    observation.model,
                    observation.model_version,
                    observation.domain,
                    observation.effort,
                ))
                .or_default();
            cohort.samples += 1;
            cohort.accepted += u64::from(observation.accepted);
            cohort.recent += u64::from(age <= RECENT_AGE);
            cohort.cost += observation.total_cost_micros;
            cohort.retries += observation.attempts - 1;
            cohort.quality += observation.quality_bps;
        }
        Ok(Self { as_of, cohorts })
    }

    pub(crate) fn choose(
        &self,
        role: &'a str,
        domain: &'a str,
        baseline: Route<'a>,
        alternatives: impl Iterator<Item = (usize, Route<'a>)>,
    ) -> Option<(usize, &'static str, Value)> {
        let evidence = |route: Route<'a>| {
            self.cohorts
                .get(&(role, route.model, route.version, domain, route.effort))
                .filter(|cohort| cohort.sufficient())
        };
        let prior = evidence(baseline)?;
        let (index, route, selected) = alternatives
            .filter_map(|(index, route)| Some((index, route, evidence(route)?)))
            .filter(|(_, _, cohort)| cohort.improves(prior))
            .min_by(|(_, _, left), (_, _, right)| left.compare_cost(right))?;
        Some((
            index,
            route.effort,
            json!({
                "policy_version": POLICY_VERSION,
                "as_of": self.as_of,
                "domain": domain,
                "baseline": prior.evidence(baseline),
                "selected": selected.evidence(route),
            }),
        ))
    }
}
