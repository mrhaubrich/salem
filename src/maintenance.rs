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

// Validate the declared graph before starting any maintenance work.
fn validate_services(services: &[&Service], capacity: usize) -> Result<(), &'static str> {
    use std::collections::{HashMap, HashSet};
    fn visit<'a>(
        id: &'a str,
        services: &HashMap<&'a str, &'a Service>,
        visiting: &mut HashSet<&'a str>,
        done: &mut HashSet<&'a str>,
    ) -> Result<(), &'static str> {
        if done.contains(id) {
            return Ok(());
        }
        if !visiting.insert(id) {
            return Err("maintenance dependency cycle");
        }
        let service = services.get(id).ok_or("unknown maintenance dependency")?;
        for dependency in service.dependencies {
            visit(dependency, services, visiting, done)?;
        }
        visiting.remove(id);
        done.insert(id);
        Ok(())
    }
    let mut by_id = HashMap::new();
    for service in services {
        if service.workers == 0 || service.workers > capacity {
            return Err("maintenance resource limit exceeded");
        }
        if by_id.insert(service.id, *service).is_some() {
            return Err("duplicate maintenance service");
        }
    }
    let (mut visiting, mut done) = (HashSet::new(), HashSet::new());
    for id in by_id.keys() {
        visit(id, &by_id, &mut visiting, &mut done)?;
    }
    Ok(())
}

// Time is supplied by the caller so missed deadlines and retries can be tested
// without sleeping. One service runs at a time and missed intervals coalesce.
#[derive(Default)]
struct Schedule {
    failures: u32,
    runs: u64,
    last_error: bool,
    next: Duration,
    running: bool,
    update: Option<serde_json::Value>,
    validation_error: Option<&'static str>,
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

impl Schedule {
    fn begin(&mut self, now: Duration, dependencies_ready: bool, cancelled: bool) -> bool {
        if cancelled || self.running || now < self.next || !dependencies_ready {
            return false;
        }
        self.running = true;
        true
    }

    fn finish(&mut self, now: Duration, failed: bool) {
        self.running = false;
        self.runs = self.runs.saturating_add(1);
        self.last_error = failed;
        self.failures = if failed {
            self.failures.saturating_add(1)
        } else {
            0
        };
        self.next = now.saturating_add(delay(self.failures));
    }
}

static STATUS: OnceLock<Mutex<Schedule>> = OnceLock::new();

pub fn status() -> serde_json::Value {
    let state = STATUS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    serde_json::json!({"id":UPDATE.id,"runs":state.runs,"consecutive_failures":state.failures,
        "last_error":state.last_error,"running":state.running,"interval_seconds":UPDATE.interval.as_secs(),
        "timeout_seconds":UPDATE.timeout.as_secs(),"dependencies":UPDATE.dependencies,
        "workers":UPDATE.workers,"side_effects":UPDATE.side_effects,"update":state.update,
        "validation_error":state.validation_error})
}

pub fn run(stop: &AtomicBool) {
    if let Err(error) = validate_services(&[&UPDATE], 1) {
        STATUS
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .validation_error = Some(error);
        return;
    }
    let started = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        let due = {
            let mut state = STATUS
                .get_or_init(Default::default)
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            state.begin(
                started.elapsed(),
                UPDATE.dependencies.is_empty(),
                stop.load(Ordering::SeqCst),
            )
        };
        if due {
            // Discovery enforces user policy and its own bounded I/O timeout.
            // A disabled policy performs no network I/O.
            let failed = crate::updates::background_check(stop, UPDATE.timeout).is_err();
            if stop.load(Ordering::SeqCst) {
                STATUS
                    .get_or_init(Default::default)
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .running = false;
                break;
            }
            let update = crate::updates::cached_status().ok();
            let mut state = STATUS
                .get_or_init(Default::default)
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            state.update = update;
            state.finish(started.elapsed(), failed);
        }
        let next = STATUS
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .next;
        if !stop.load(Ordering::SeqCst) {
            // Shutdown unparks this thread. No catch-up loop is needed.
            std::thread::park_timeout(
                next.saturating_sub(started.elapsed())
                    .max(Duration::from_millis(1)),
            );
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

    #[test]
    fn service_graph_rejects_cycles_missing_dependencies_and_exhaustion() {
        let a = Service {
            id: "a",
            dependencies: &["b"],
            ..UPDATE
        };
        let b = Service {
            id: "b",
            dependencies: &["a"],
            ..UPDATE
        };
        let root = Service {
            id: "b",
            dependencies: &[],
            ..UPDATE
        };
        assert!(validate_services(&[&a, &b], 1).is_err());
        assert!(validate_services(&[&a], 1).is_err());
        assert!(validate_services(&[&a, &root], 1).is_ok());
        assert!(validate_services(&[&a, &root], 0).is_err());
        assert!(validate_services(&[&root, &root], 1).is_err());
    }

    #[test]
    fn fake_clock_coalesces_and_backs_off() {
        let mut s = Schedule::default();
        let second = Duration::from_secs(1);
        assert!(!s.begin(second, false, false));
        assert!(s.begin(second, true, false));
        assert!(!s.begin(second, true, false));
        s.finish(second, true);
        assert!(!s.begin(second * 2, true, false));
        assert!(s.begin(second * 10000, true, false));
        s.finish(second * 10000, true);
        assert_eq!(s.next, second * 10240);
        assert!(!s.begin(second * 10239, true, false));
        assert!(s.begin(second * 10240, true, false));
        s.finish(second * 10240, false);
        assert_eq!(s.failures, 0);
        assert_eq!(s.runs, 3);
        assert_eq!(s.next, second * 13840);
        assert!(!s.begin(second * 20000, true, true));
        assert!(!s.running);
        assert_eq!(s.runs, 3);
    }
}
