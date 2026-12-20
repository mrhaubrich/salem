use super::State;
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    workspace: PathBuf,
    checks: BTreeMap<String, Check>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Check {
    argv: Vec<String>,
    timeout_seconds: u64,
    #[serde(default)]
    inputs: Vec<PathBuf>,
    #[serde(default)]
    deterministic: bool,
}

pub(crate) fn scoped(base: &Path, name: &str) -> Result<PathBuf> {
    let path = Path::new(name);
    ensure!(
        !name.is_empty()
            && path
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_))),
        "expected relative file path"
    );
    ensure!(
        !path.starts_with(".git") && !path.starts_with(".salem"),
        "reserved path"
    );
    // Resolve the trusted workspace root first on Windows. The process cwd
    // can contain an 8.3 alias, while canonicalize(file) returns the expanded
    // path; joining descendants to the resolved root keeps the safety
    // comparison consistent without changing the workspace identity used by
    // trust profiles or other callers.
    #[cfg(windows)]
    let p = base.canonicalize()?.join(path);
    #[cfg(not(windows))]
    let p = base.join(path);
    ensure!(
        crate::canonical(&p)? && p.is_file(),
        "unsafe or missing input"
    );
    Ok(p)
}

fn environment(base: &Path, name: &str) -> Result<String> {
    let path = PathBuf::from(std::env::var_os("SALEM_TRUST").context("missing trust profile")?);
    ensure!(
        path.is_absolute() && crate::canonical(&path)? && !path.starts_with(base),
        "unsafe trust profile"
    );
    let bytes = std::fs::read(path)?;
    let profile: Profile = serde_json::from_value(crate::strict::parse(&bytes)?)?;
    environment_for(base, name, &profile, &bytes)
}

fn environment_for(base: &Path, name: &str, profile: &Profile, bytes: &[u8]) -> Result<String> {
    ensure!(profile.workspace == base, "profile workspace mismatch");
    let cmd = profile.checks.get(name).context("missing check")?;
    let bin = Path::new(cmd.argv.first().context("empty check")?);
    ensure!(
        bin.is_absolute() && bin.is_file(),
        "invalid verification executable"
    );
    let mut h = blake3::Hasher::new();
    h.update(bytes);
    for v in [std::env::consts::OS, std::env::consts::ARCH] {
        h.update(v.as_bytes());
    }
    for k in ["PATH", "LANG", "HOME", "TMPDIR"] {
        h.update(k.as_bytes());
        if let Some(v) = std::env::var_os(k) {
            h.update(v.as_encoded_bytes());
        }
    }
    std::io::copy(&mut std::fs::File::open(bin)?, &mut h)?;
    // The raw profile already binds the file names and order. Hash each
    // input separately so moving bytes between inputs cannot preserve evidence.
    for input in &cmd.inputs {
        let path = if input.is_absolute() {
            ensure!(
                crate::canonical(input)? && input.is_file(),
                "unsafe or missing check input"
            );
            if input.starts_with(base) {
                scoped(
                    base,
                    input
                        .strip_prefix(base)?
                        .to_str()
                        .context("invalid input path")?,
                )?
            } else {
                input.clone()
            }
        } else {
            scoped(base, input.to_str().context("invalid input path")?)?
        };
        let mut digest = blake3::Hasher::new();
        digest.update_reader(std::fs::File::open(path)?)?;
        h.update(digest.finalize().as_bytes());
    }
    Ok(h.finalize().to_hex().to_string())
}

struct Inputs {
    digest: String,
    all_leaves_declared: bool,
}

impl State {
    fn inputs(&self, base: &Path, id: &str) -> Result<Inputs> {
        let t = self.tasks.get(id).context("unknown task")?;
        ensure!(!t.files.is_empty(), "declare verification inputs");
        let mut hasher = blake3::Hasher::new();
        hasher.update(&serde_json::to_vec(t)?);
        let mut all_leaves_declared = true;
        let mut files: BTreeSet<_> = BTreeSet::new();
        if self.groups.contains(id) {
            // A parent can depend on nested groups or shared prerequisites.
            // Bind each prerequisite once, including manually reviewed work.
            let mut pending: Vec<_> = t.requires.iter().collect();
            let mut seen = BTreeSet::new();
            while let Some(key) = pending.pop() {
                if !seen.insert(key) {
                    continue;
                }
                let child = &self.tasks[key];
                ensure!(self.status[key] == "verified", "unverified prerequisite");
                hasher.update(&serde_json::to_vec(&(
                    child,
                    self.progress.get(key),
                    self.evidence.get(key),
                ))?);
                all_leaves_declared &= self.groups.contains(key) || !child.files.is_empty();
                files.extend(&child.files);
                pending.extend(&child.requires);
            }
        }
        for name in t.files.iter().chain(files) {
            let mut file = std::fs::File::open(scoped(base, name)?)?;
            let mut h = blake3::Hasher::new();
            std::io::copy(&mut file, &mut h)?;
            hasher.update(h.finalize().as_bytes());
        }
        Ok(Inputs {
            digest: hasher.finalize().to_hex().to_string(),
            all_leaves_declared,
        })
    }

    pub(crate) fn audit(&self, base: &Path) -> Result<Value> {
        let mut stale = std::collections::BTreeSet::new();
        for (id, evidence) in &self.evidence {
            if self.status[id] == "verified"
                && (!self
                    .inputs(base, id)
                    .is_ok_and(|snapshot| evidence["inputs"] == snapshot.digest)
                    || evidence["environment"].as_str().is_none_or(|expected| {
                        environment(base, evidence["name"].as_str().unwrap_or_default())
                            .as_deref()
                            .ok()
                            != Some(expected)
                    }))
            {
                stale.extend(self.affected(id.clone())?);
            }
        }
        Ok(json!({"revision":self.revision,"stale":stale}))
    }

    fn current_prerequisites(&self, base: &Path, id: &str) -> Result<bool> {
        if !self.groups.contains(id) {
            return Ok(true);
        }
        let audit = self.audit(base)?;
        Ok(!audit["stale"].as_array().unwrap().contains(&json!(id)))
    }

    pub(crate) fn check(&self, base: &Path, args: &Value) -> Result<Option<Value>> {
        ensure!(
            args["revision"].as_u64() == Some(self.revision as u64),
            "revision mismatch"
        );
        let id = args["id"].as_str().context("id required")?;
        let status = self.status.get(id).context("unknown task")?;
        let integration = self.groups.contains(id);
        ensure!(
            status == "reported" || integration && status == "verified",
            "report completion before checking"
        );
        let retry = args
            .get("retry")
            .map(|v| v.as_bool().context("retry must be boolean"))
            .transpose()?
            .unwrap_or(false);
        ensure!(
            self.current_prerequisites(base, id)?,
            "stale integration evidence; audit and invalidate first"
        );
        let name = self.tasks[id].check.as_ref().context("task has no check")?;
        let path = PathBuf::from(
            std::env::var_os("SALEM_TRUST")
                .context("set SALEM_TRUST to an external local profile")?,
        );
        ensure!(
            path.is_absolute() && crate::canonical(&path)? && !path.starts_with(base),
            "unsafe trust profile"
        );
        let bytes = std::fs::read(path)?;
        let profile: Profile = serde_json::from_value(crate::strict::parse(&bytes)?)?;
        ensure!(profile.workspace == base, "different trusted workspace");
        let check = profile.checks.get(name).context("untrusted check")?;
        let bin = check.argv.first().context("empty check")?;
        ensure!(
            Path::new(bin).is_absolute() && (1..=3600).contains(&check.timeout_seconds),
            "invalid check configuration"
        );
        let Inputs {
            digest: before,
            all_leaves_declared,
        } = self.inputs(base, id)?;
        let env = environment_for(base, name, &profile, &bytes)?;
        if let Some(prev) = self.evidence.get(id) {
            if integration
                && all_leaves_declared
                && check.deterministic
                && !retry
                && prev["name"] == *name
                && prev["inputs"] == before
                && prev["environment"] == env
                && prev["unchanged"] == true
                && prev["code"].is_i64()
                && prev["passed"] == (status == "verified")
            {
                return Ok(None);
            }
            ensure!(
                self.failures.get(id).copied().unwrap_or_default() < 2
                    || prev["inputs"] != before
                    || prev["environment"] != env,
                "repeated unchanged failure; revisit the task or profile"
            );
        }
        ensure!(
            status == "reported",
            "invalidate verified checks before rerunning"
        );
        let start = Instant::now();
        let mut cmd = Command::new(bin);
        cmd.args(&check.argv[1..])
            .env_clear()
            .current_dir(base)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        for key in ["PATH", "HOME", "LANG", "TMPDIR"] {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
        let mut child = cmd.spawn()?;
        let code = loop {
            if let Some(status) = child.try_wait()? {
                break status.code();
            }
            if start.elapsed() >= Duration::from_secs(check.timeout_seconds) {
                let _ = child.kill();
                child.wait()?;
                break None;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let unchanged = self.inputs(base, id).is_ok_and(|now| now.digest == before)
            && environment(base, name).is_ok_and(|value| value == env)
            && self.current_prerequisites(base, id)?;
        Ok(Some(
            json!({"revision":self.revision,"id":id,"result":{"name":name,"code":code,"unchanged":unchanged,
            "inputs":before,"environment":env,"profile":blake3::hash(&bytes).to_hex().to_string(),"passed":code==Some(0)&&unchanged}}),
        ))
    }
}
