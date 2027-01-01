//! Bounded, deterministic maintenance for the optional daemon.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex, OnceLock,
};
use std::time::{Duration, Instant};

struct Service {
    id: &'static str,
    interval: Duration,
    timeout: Duration,
    dependencies: &'static [&'static str],
    workers: usize,
    side_effects: &'static str,
}

const UPDATE: Service = Service {
    id: "update_discovery",
    interval: Duration::from_secs(3600),
    timeout: Duration::from_secs(30),
    dependencies: &[],
    workers: 1,
    side_effects: "policy-controlled release metadata",
};

#[derive(Default)]
struct State {
    failures: u32,
    runs: u64,
    last_error: bool,
}
static STATUS: OnceLock<Mutex<State>> = OnceLock::new();

pub fn status() -> serde_json::Value {
    let state = STATUS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    serde_json::json!({"id":UPDATE.id,"runs":state.runs,"consecutive_failures":state.failures,
        "last_error":state.last_error,"interval_seconds":UPDATE.interval.as_secs(),
        "timeout_seconds":UPDATE.timeout.as_secs(),"dependencies":UPDATE.dependencies,
        "workers":UPDATE.workers,"side_effects":UPDATE.side_effects})
}

fn delay(failures: u32) -> Duration {
    if failures == 0 {
        UPDATE.interval
    } else {
        Duration::from_secs(
            (60u64.saturating_mul(1u64 << failures.min(6))).min(UPDATE.interval.as_secs()),
        )
    }
}

pub fn run(stop: &AtomicBool) {
    while !stop.load(Ordering::SeqCst) {
        // Discovery itself enforces the user's existing update policy and
        // bounded network timeout. A disabled policy performs no network I/O.
        let result = crate::updates::background_check();
        let failures = {
            let mut state = STATUS
                .get_or_init(Default::default)
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            state.runs = state.runs.saturating_add(1);
            state.last_error = result.is_err();
            state.failures = if result.is_err() {
                state.failures.saturating_add(1)
            } else {
                0
            };
            state.failures
        };
        let deadline = Instant::now() + delay(failures);
        // The owner unparks this thread during shutdown.
        while !stop.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::park_timeout(deadline.saturating_duration_since(Instant::now()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retry_is_bounded() {
        assert_eq!(delay(0), UPDATE.interval);
        assert!(delay(1) < UPDATE.interval);
        assert!(delay(u32::MAX) <= UPDATE.interval);
    }
}
