//! Per-plan portable artifact records. Bytes are opaque and never executed or fetched.
//! Revision files and content objects are append-only, even across concurrent writers.
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_RECORD: u64 = 64 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    origin: String,
    license: String,
    access: String,
    media_type: String,
    links: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    plan_id: String,
    revision: u64,
    metadata: Metadata,
    blake3: Option<String>,
}

fn identifier(s: &str) -> bool {
    (1..=80).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

fn prefix(id: &str) -> String {
    format!("{}-", blake3::hash(id.as_bytes()).to_hex())
}

impl Record {
    fn filename(&self) -> String {
        format!("{}{:020}.json", prefix(&self.id), self.revision)
    }

    fn validate(&self) -> Result<()> {
        let m = &self.metadata;
        ensure!(
            identifier(&self.id) && identifier(&self.plan_id) && self.revision > 0,
            "invalid artifact identity"
        );
        ensure!(
            !m.links.is_empty()
                && m.links.iter().all(|link| link
                    .split_once(':')
                    .is_some_and(|(scope, id)| identifier(scope) && !id.trim().is_empty()))
                && [&m.origin, &m.license, &m.access, &m.media_type]
                    .into_iter()
                    .chain(&m.links)
                    .all(|s| !s.trim().is_empty()),
            "incomplete artifact metadata"
        );
        if let Some(digest) = &self.blake3 {
            ensure!(
                blake3::Hash::from_hex(digest)?.to_hex().as_str() == digest,
                "invalid artifact digest"
            );
        }
        Ok(())
    }

    fn inspect(&self, dir: &Path, base: &Path) -> Result<Value> {
        let mut result = json!(self);
        let Some(digest) = &self.blake3 else {
            result["availability"] = json!("external_unavailable");
            return Ok(result);
        };
        let path = dir.join(format!("{digest}.blob"));
        result["path"] = json!(path
            .strip_prefix(base)?
            .to_string_lossy()
            .replace('\\', "/"));
        let status = match path.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => "missing",
            Err(e) => return Err(e.into()),
            Ok(meta) => {
                ensure!(
                    meta.is_file() && crate::canonical(&path)?,
                    "unsafe artifact object"
                );
                let mut hasher = blake3::Hasher::new();
                hasher.update_reader(File::open(path)?)?;
                if hasher.finalize().to_hex().as_str() == digest {
                    "available"
                } else {
                    "corrupt"
                }
            }
        };
        result["availability"] = json!(status);
        Ok(result)
    }
}

fn load(path: &Path, plan: &str) -> Result<Record> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= MAX_RECORD && crate::canonical(path)?,
        "unsafe artifact record"
    );
    let record: Record = serde_json::from_value(crate::strict::parse(&fs::read(path)?)?)?;
    record.validate()?;
    ensure!(
        record.plan_id == plan && path.file_name() == Some(record.filename().as_ref()),
        "artifact identity mismatch"
    );
    Ok(record)
}

struct Stage(PathBuf);

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

impl Stage {
    fn create(dir: &Path, mut input: impl Read) -> Result<(Self, String)> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let (stage, mut file) = loop {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = dir.join(format!(".{}.{n}.tmp", std::process::id()));
            match File::create_new(&path) {
                Ok(file) => break (Self(path), file),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        };
        let mut hasher = blake3::Hasher::new();
        let mut buf = [0u8; 32768];
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])?;
            hasher.update(&buf[..n]);
        }
        file.sync_all()?;
        Ok((stage, hasher.finalize().to_hex().to_string()))
    }

    // Link, rather than replace, so competing writers must agree on the bytes.
    fn publish(&self, target: &Path) -> Result<()> {
        match fs::hard_link(&self.0, target) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        #[cfg(unix)]
        File::open(target.parent().context("missing artifact directory")?)?.sync_all()?;
        Ok(())
    }
}

fn register(base: &Path, dir: &Path, args: &Value, mut record: Record) -> Result<Value> {
    if record.revision > 1 {
        let previous = dir.join(format!(
            "{}{:020}.json",
            prefix(&record.id),
            record.revision - 1
        ));
        load(&previous, &record.plan_id).context("missing previous artifact revision")?;
    }
    let mut object = None;
    if let Some(source) = args.get("source") {
        ensure!(
            args["authorized"] == true,
            "copy requires explicit authorization"
        );
        let name = source.as_str().context("expected source path")?;
        ensure!(
            !name.contains([':', '\\'])
                && name.split('/').all(|s| !matches!(s, "" | "." | "..")
                    && !s.eq_ignore_ascii_case(".salem")
                    && !s.eq_ignore_ascii_case(".git")),
            "unsafe artifact source"
        );
        let input = crate::model::check::scoped(base, name)?;
        let (stage, digest) = Stage::create(dir, File::open(input)?)?;
        object = Some((stage, dir.join(format!("{digest}.blob"))));
        record.blake3 = Some(digest);
    }
    let bytes = serde_json::to_vec(&record)?;
    ensure!(
        bytes.len() as u64 <= MAX_RECORD,
        "artifact metadata too large"
    );
    let target = dir.join(record.filename());
    Stage::create(dir, bytes.as_slice())?.0.publish(&target)?;
    ensure!(
        serde_json::to_vec(&load(&target, &record.plan_id)?)? == bytes,
        "artifact revision conflict"
    );
    // A crash between the two links leaves an explicit missing object. An
    // identical retry can repair it without rewriting the immutable record.
    if let Some((stage, path)) = object {
        stage.publish(&path)?;
    }
    let result = record.inspect(dir, base)?;
    ensure!(
        result["availability"] != "corrupt",
        "existing artifact object is corrupt"
    );
    Ok(result)
}

pub(crate) fn run(base: &Path, args: &Value) -> Result<Value> {
    let action = args["action"]
        .as_str()
        .context("expected artifact action")?;
    ensure!(
        matches!(action, "register" | "list" | "verify"),
        "unknown artifact action"
    );
    let plan = args
        .get("plan_id")
        .map_or(Some("default"), Value::as_str)
        .filter(|s| identifier(s))
        .context("invalid plan_id")?;
    let id = args
        .get("id")
        .map(|value| {
            value
                .as_str()
                .filter(|s| identifier(s))
                .context("invalid artifact id")
        })
        .transpose()?;
    let revision = args
        .get("revision")
        .map(|value| {
            value
                .as_u64()
                .filter(|n| *n > 0)
                .context("invalid revision")
        })
        .transpose()?;
    let base = base.canonicalize()?;
    let mut dir = base.clone();
    let write = action == "register";
    for part in [
        ".salem",
        "artifacts",
        blake3::hash(plan.as_bytes()).to_hex().as_str(),
    ] {
        dir.push(part);
        if write {
            match fs::create_dir(&dir) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
        }
        match dir.symlink_metadata() {
            Err(e) if action == "list" && e.kind() == ErrorKind::NotFound => {
                return Ok(json!({"artifacts":[]}))
            }
            meta => ensure!(
                meta?.is_dir() && crate::canonical(&dir)?,
                "unsafe artifact directory"
            ),
        }
    }
    if write {
        let record = Record {
            id: id.context("missing id")?.to_owned(),
            plan_id: plan.to_owned(),
            revision: revision.context("missing revision")?,
            metadata: serde_json::from_value(args["metadata"].clone())?,
            blake3: None,
        };
        record.validate()?;
        return register(&base, &dir, args, record);
    }
    ensure!(action == "list" || id.is_some(), "missing id");
    let pattern = id.map(prefix).unwrap_or_default();
    if let ("verify", Some(n)) = (action, revision) {
        let path = dir.join(format!("{pattern}{n:020}.json"));
        return load(&path, plan)?.inspect(&dir, &base);
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(&pattern) && name.ends_with(".json") {
            paths.push(entry.path());
        }
    }
    paths.sort();
    let mut records = Vec::new();
    for path in paths.iter().rev() {
        let record = load(path, plan)?;
        if revision.is_some_and(|n| n != record.revision) {
            continue;
        }
        let view = record.inspect(&dir, &base)?;
        if action == "verify" {
            return Ok(view);
        }
        records.push(view);
    }
    ensure!(action == "list", "unknown artifact revision");
    Ok(json!({"artifacts":records}))
}
