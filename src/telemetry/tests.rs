use super::*;
use provider::Response;
struct Fixture(Store);
impl Fixture {
    fn new() -> Self {
        Self(Store(
            env::temp_dir().join(format!("salem-test-{}", uuid().unwrap())),
        ))
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0 .0);
    }
}

#[test]
fn lifecycle() {
    let f = Fixture::new();
    let store = &f.0;
    assert!(PostHog::configured().is_none());
    assert!(!store.record("plan", &Value::Null, None, "cli").unwrap());
    assert!(!store.0.exists());
    store.enable().unwrap();
    let id = store.load().unwrap().id;
    store.enable().unwrap();
    assert!(store.consent(&id));
    store.disable().unwrap();
    assert!(!store.consent(&id));
    store.enable().unwrap();
    assert!(!store.consent(&id));
    fs::write(store.file(), b"{\"version\":1,\"version\":1}").unwrap();
    assert!(store.load().is_err());
    assert!(store.enable().is_err());
    store.disable().unwrap();
}

#[test]
fn projection_and_strict_disk_schema() {
    let mut s = State::enable().unwrap();
    let data = json!({"actor":"SECRET","path":"/home/SECRET","prompt":"SECRET","output":{"changes":"fn SECRET(){}"},"role":"implementation","measurements":{"actual_model_tier":1,"input_tokens":2}});
    for _ in 0..2 {
        s.collect(100, "handoff", &data, Some(&data), "mcp")
            .unwrap();
    }
    s.collect(
        102,
        "handoff",
        &json!({"role":"implementation"}),
        Some(&data),
        "mcp",
    )
    .unwrap();
    s.collect(102, "SECRET", &data, None, "mcp").unwrap();
    s.collect(102, "plan", &data, None, "SECRET").unwrap();
    let events = s.payloads(LIMIT);
    assert_eq!(events.len(), 3);
    assert_eq!(events[1]["properties"]["input_tokens"], 4);
    assert_eq!(events[1]["properties"]["execution_count"], 2);
    assert!(events[2]["properties"].get("input_tokens").is_none());
    assert!(events
        .iter()
        .all(|e| e["properties"]["$geoip_disable"] == true
            && e["properties"]["$process_person_profile"] == false));
    let mut disk = serde_json::to_value(&s).unwrap();
    assert!(!disk.to_string().contains("SECRET"));
    for bad in [
        json!({"input_tokens":-1}),
        json!({"model":"SECRET"}),
        json!({"retry_count":1001}),
        json!({"input_tokens":1,"cached_input_tokens":2}),
        json!({"actual_reasoning_effort":"SECRET"}),
    ] {
        assert!(!valid_measurements(&bad));
    }
    disk["queue"][0]["dimensions"]["secret"] = json!("SECRET");
    assert!(serde_json::from_value::<State>(disk.clone())
        .unwrap()
        .validate()
        .is_err());
    disk["queue"][0]["other"] = json!(true);
    assert!(serde_json::from_value::<State>(disk).is_err());
}

#[test]
fn outcomes_and_advice() {
    let mut s = State::enable().unwrap();
    let role = json!({"role":"implementation","model":"SECRET","tier":2,"requested_reasoning":"low","outcome":"recommend","mode":"inline","escalated":false});
    s.collect(1, "advise", &Value::Null, Some(&role), "cli")
        .unwrap();
    s.collect(
        1,
        "intention",
        &json!({"action":"validate","outcome":"failed"}),
        Some(&Value::Null),
        "cli",
    )
    .unwrap();
    s.collect(
        1,
        "handoff",
        &json!({"role":"review","delegation":true,"output":{"verdict":"failed"}}),
        Some(&Value::Null),
        "cli",
    )
    .unwrap();
    let batch = s.payloads(LIMIT);
    assert_eq!(batch[1]["properties"]["recommended_model_tier"], 2);
    assert!(!json!(batch).to_string().contains("SECRET"));
    assert_eq!(batch[3]["properties"]["failure_count"], 1);
    assert_eq!(batch[6]["event"], "review_completed");
    assert_eq!(batch[6]["properties"]["failure_count"], 1);
}

type Handler<'a> = dyn Fn(&[Value], &dyn Fn() -> bool) -> Response + 'a;
struct Mock<'a>(&'a Handler<'a>);
impl Provider for Mock<'_> {
    fn upload(&self, batch: &[Value], consent: &dyn Fn() -> bool) -> Response {
        (self.0)(batch, consent)
    }
}
#[test]
fn bounded_retry_and_revocation() {
    let f = Fixture::new();
    let store = &f.0;
    store.enable().unwrap();
    let mut s = store.load().unwrap();
    for i in 0..LIMIT + 8 {
        s.collect(
            now() - ((LIMIT + 8 - i) as u64) * INTERVAL,
            "plan",
            &Value::Null,
            None,
            "cli",
        )
        .unwrap();
    }
    assert_eq!(s.queue.len(), LIMIT);
    store.save(&s).unwrap();
    let frozen = s.payloads(BATCH);
    store
        .flush(&Mock(&|batch, _| {
            assert_eq!(batch, frozen);
            Response::Limited(7200)
        }))
        .unwrap();
    let mut s = store.load().unwrap();
    assert_eq!(s.attempts, 1);
    assert!(s.next >= now() + 7199);
    store.flush(&Mock(&|_, _| panic!())).unwrap();
    s.next = 0;
    store.save(&s).unwrap();
    store
        .flush(&Mock(&|batch, _| {
            assert_eq!(batch, frozen);
            Response::Accepted
        }))
        .unwrap();
    let mut s = store.load().unwrap();
    assert_eq!(s.queue.len(), LIMIT - BATCH);
    for n in 1..=5 {
        s.next = 0;
        store.save(&s).unwrap();
        store.flush(&Mock(&|_, _| Response::Retry)).unwrap();
        s = store.load().unwrap();
        assert!(s.next >= now() + (60 << (n - 1)) - 1);
    }
    assert_eq!(s.queue.len(), LIMIT - 2 * BATCH);
    s.next = 0;
    store.save(&s).unwrap();
    store
        .flush(&Mock(&|_, consent| {
            assert!(consent());
            store.disable().unwrap();
            assert!(!consent());
            Response::Retry
        }))
        .unwrap();
    assert!(!store.file().exists());
    s.prune(now() + RETENTION);
    assert!(s.queue.is_empty());
}
