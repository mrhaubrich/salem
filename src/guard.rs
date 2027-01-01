//! A shared coordinator per checkout. Immediate transactions serialize all
//! decisions, including retries after a lost host response.
use anyhow::{ensure, Result};
use rusqlite::{Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields)]
struct Usage {
    credits: u32,
    usd_micros: u64,
}
#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Limits {
    credits: Option<u64>,
    usd_micros: Option<u64>,
    concurrency: Option<u32>,
}
#[derive(Serialize, Deserialize)]
struct Entry {
    task: String,
    role: String,
    estimate: Usage,
    actual: Option<Usage>,
}
#[derive(Default, Serialize, Deserialize)]
struct Progress {
    failures: u8,
    evidence: BTreeSet<String>,
    last: String,
    decision: String,
}
#[derive(Default, Serialize, Deserialize)]
struct Ledger {
    until: u64,
    limits: Limits,
    entries: BTreeMap<String, Entry>,
    progress: BTreeMap<String, Progress>,
    receipts: BTreeMap<String, (String, String)>,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Status,
    Open {
        until: u64,
        limits: Limits,
    },
    Reserve {
        id: String,
        task: String,
        role: String,
        estimate: Usage,
    },
    Settle {
        id: String,
        actual: Usage,
    },
    Failure {
        id: String,
        task: String,
        kind: String,
        evidence: Option<String>,
        #[serde(default)]
        transient: bool,
        #[serde(default)]
        authorized: bool,
    },
}
fn key(s: &str) -> bool {
    (1..=96).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-:".contains(&b))
}
type Counts = [u128; 3];
fn amounts(u: &Usage) -> Counts {
    [u.credits.into(), u.usd_micros.into(), 1]
}
fn fields(a: [Option<u128>; 3]) -> Value {
    json!({"credits":a[0],"usd_micros":a[1],"concurrency":a[2]})
}
impl Ledger {
    fn totals(&self) -> (Counts, Counts, Counts) {
        let (mut estimated, mut consumed, mut reserved) = ([0; 3], [0; 3], [0; 3]);
        for e in self.entries.values() {
            for i in 0..3 {
                estimated[i] += amounts(&e.estimate)[i];
                if let Some(u) = &e.actual {
                    if i < 2 {
                        consumed[i] += amounts(u)[i]
                    }
                } else {
                    reserved[i] += amounts(&e.estimate)[i]
                }
            }
        }
        (estimated, consumed, reserved)
    }
    fn remaining(&self) -> [Option<u128>; 3] {
        let (_, used, held) = self.totals();
        let l = &self.limits;
        let mut a = [
            l.credits.map(u128::from),
            l.usd_micros.map(u128::from),
            l.concurrency.map(u128::from),
        ];
        for i in 0..3 {
            a[i] = a[i].map(|v| v.saturating_sub(used[i] + held[i]))
        }
        a
    }
    fn apply(&mut self, r: Request, now: u64, cli: bool, digest: String) -> Result<Value> {
        let mut decision = "status".to_string();
        match r {
            Request::Status => {}
            Request::Open { until, limits } => {
                ensure!(
                    cli && until > now
                        && self.until <= now
                        && self.entries.values().all(|e| e.actual.is_some()),
                    "host only, wait for expiry and settle outstanding work"
                );
                *self = Self {
                    until,
                    limits,
                    ..Default::default()
                };
                decision = "opened".into();
            }
            Request::Reserve {
                id,
                task,
                role,
                estimate,
            } => {
                ensure!(
                    estimate.usd_micros <= u64::MAX / 10000,
                    "estimate too large"
                );
                ensure!(key(&task) && key(&id) && key(&role), "invalid key");
                if let Some(e) = self.entries.get(&id) {
                    ensure!(
                        e.task == task && e.role == role && e.estimate == estimate,
                        "reservation conflict"
                    );
                    decision = if e.actual.is_some() {
                        "settled"
                    } else {
                        "already_reserved"
                    }
                    .into();
                } else {
                    let want = amounts(&estimate);
                    let over = self
                        .remaining()
                        .iter()
                        .enumerate()
                        .any(|(i, n)| n.is_some_and(|v| want[i] > v));
                    if self.until <= now || over {
                        decision = "defer".into()
                    } else {
                        ensure!(self.entries.len() < 10000, "window full");
                        self.entries.insert(
                            id,
                            Entry {
                                task,
                                role,
                                estimate,
                                actual: None,
                            },
                        );
                        decision = "reserved".into();
                    }
                }
            }
            Request::Settle { id, actual } => {
                ensure!(actual.usd_micros <= u64::MAX / 10000, "actual too large");
                let e = self
                    .entries
                    .get_mut(&id)
                    .ok_or_else(|| anyhow::anyhow!("unknown reservation"))?;
                ensure!(
                    e.actual.as_ref().is_none_or(|u| u == &actual),
                    "settlement conflict"
                );
                e.actual = Some(actual);
                decision = "settled".into();
            }
            Request::Failure {
                id,
                task,
                kind,
                evidence,
                transient,
                authorized,
            } => {
                ensure!(
                    key(&id)
                        && key(&task)
                        && evidence.as_deref().is_none_or(key)
                        && (!authorized || cli),
                    "invalid failure or authorization"
                );
                if let Some((hash, d)) = self.receipts.get(&id) {
                    ensure!(hash == &digest, "failure conflict");
                    decision = d.clone()
                } else {
                    ensure!(self.receipts.len() < 10000, "history full");
                    let p = self.progress.entry(task).or_default();
                    let fresh = evidence.is_some_and(|s| p.evidence.insert(s));
                    p.failures = p.failures.saturating_add(1);
                    let repeated = p.last == kind && !fresh;
                    let action = match kind.as_str() {
                        "context" => "retrieve",
                        "stale" => "refresh",
                        "ambiguity" | "scope" => "clarify",
                        "quota" | "budget" => "defer",
                        "dependency" => "wait",
                        "delegation" => "reconcile",
                        "loop" | "stalled" | "retry" => "checkpoint",
                        "capability" if authorized => "request_reservation",
                        "capability" => "seek_authorization",
                        "quality" | "implementation" | "tooling" | "infrastructure"
                        | "interrupted" => {
                            if fresh
                                || (transient
                                    && matches!(
                                        kind.as_str(),
                                        "infrastructure" | "tooling" | "interrupted"
                                    ))
                            {
                                "retry"
                            } else {
                                "checkpoint"
                            }
                        }
                        _ => anyhow::bail!("unknown failure class"),
                    };
                    decision = if (p.failures > 3
                        || repeated && p.decision == "request_reservation")
                        && matches!(
                            action,
                            "retry" | "request_reservation" | "retrieve" | "refresh" | "reconcile"
                        ) {
                        "checkpoint"
                    } else {
                        action
                    }
                    .into();
                    p.last = kind;
                    p.decision = decision.clone();
                    self.receipts.insert(id, (digest, decision.clone()));
                }
            }
        }
        let (est, used, held) = self.totals();
        let mut roles = BTreeMap::new();
        for entry in self.entries.values() {
            let counters = roles.entry(&entry.role).or_insert([[0u128; 3]; 3]);
            for i in 0..3 {
                counters[0][i] += amounts(&entry.estimate)[i];
                if let Some(actual) = &entry.actual {
                    if i < 2 {
                        counters[1][i] += amounts(actual)[i];
                    }
                } else {
                    counters[2][i] += amounts(&entry.estimate)[i];
                }
            }
        }
        let by_role=roles.into_iter().map(|(role,[estimate,actual,reservation])|(role,json!({"estimated":fields(estimate.map(Some)),"consumed":fields(actual.map(Some)),"reserved":fields(reservation.map(Some))}))).collect::<BTreeMap<_,_>>();
        // JSON transport uses unsigned 64-bit counters.
        ensure!(
            est.iter()
                .chain(&used)
                .chain(&held)
                .all(|v| *v <= u64::MAX as u128),
            "counter overflow"
        );
        Ok(
            json!({"decision":decision,"by_role":by_role,"until":self.until,"expired":self.until<=now,"limits":self.limits,"available":fields(self.remaining()),"estimated":fields(est.map(Some)),"reserved":fields(held.map(Some)),"consumed":fields(used.map(Some)),"outstanding":self.entries.iter().filter(|(_,e)|e.actual.is_none()).collect::<BTreeMap<_,_>>(),"host_controls":["provider_quota","actual_usage","dispatch","retry","authorization","checkpoint"],"verification_unchanged":true}),
        )
    }
}
pub fn run(args: &Value, cli: bool) -> Result<Value> {
    let r = serde_json::from_value(args.clone())?;
    let _lease = crate::workspace_gate::ensure_shared()?;
    let root = crate::workspace_gate::current_root()?.join(".salem");
    ensure!(
        root.symlink_metadata()?.is_dir(),
        "unsafe coordinator directory"
    );
    for suffix in ["", "-journal", "-wal", "-shm"] {
        match std::fs::symlink_metadata(root.join(format!("guard.sqlite{suffix}"))) {
            Ok(m) => ensure!(m.is_file(), "unsafe coordinator file"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    let mut db = Connection::open_with_flags(
        root.join("guard.sqlite"),
        rusqlite::OpenFlags::default() | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(std::time::Duration::from_secs(5))?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS guard(id INTEGER PRIMARY KEY, data TEXT NOT NULL)",
    )?;
    let raw: String = tx.query_row(
        "SELECT coalesce((SELECT data FROM guard WHERE id=1),'null')",
        [],
        |r| r.get(0),
    )?;
    let mut ledger = serde_json::from_str::<Option<Ledger>>(&raw)?.unwrap_or_default();
    let out = ledger.apply(
        r,
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
        cli,
        blake3::hash(args.to_string().as_bytes())
            .to_hex()
            .to_string(),
    )?;
    tx.execute(
        "REPLACE INTO guard VALUES(1,?)",
        [serde_json::to_string(&ledger)?],
    )?;
    tx.commit()?;
    Ok(out)
}

/// Count outstanding host reservations without changing the ledger.
pub fn outstanding(root: &std::path::Path) -> Result<usize> {
    let path = root.join("guard.sqlite");
    match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Ok(meta) => ensure!(meta.is_file(), "unsafe guard ledger"),
        Err(e) => return Err(e.into()),
    }
    let db = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(std::time::Duration::from_millis(300))?;
    let raw: String = db.query_row(
        "SELECT coalesce((SELECT data FROM guard WHERE id=1),'null')",
        [],
        |r| r.get(0),
    )?;
    let ledger = serde_json::from_str::<Option<Ledger>>(&raw)?.unwrap_or_default();
    Ok(ledger
        .entries
        .values()
        .filter(|e| e.actual.is_none())
        .count())
}
