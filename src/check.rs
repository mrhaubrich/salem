use super::State;
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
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
    let p = base.join(path);
    ensure!(
        p.canonicalize()? == p && p.is_file(),
        "unsafe or missing input"
    );
    Ok(p)
}

fn environment(base: &Path, name: &str) -> Result<String> {
    let path = PathBuf::from(std::env::var_os("SALEM_TRUST").context("missing trust profile")?);
    ensure!(
        path.is_absolute() && path.canonicalize()? == path && !path.starts_with(base),
        "unsafe trust profile"
    );
    let bytes = std::fs::read(path)?;
    let profile: Profile = serde_json::from_value(crate::strict::parse(&bytes)?)?;
    ensure!(profile.workspace == base, "profile workspace mismatch");
    let cmd = profile.checks.get(name).context("missing check")?;
    let bin = Path::new(cmd.argv.first().context("empty check")?);
    ensure!(
        bin.is_absolute() && bin.is_file(),
        "invalid verification executable"
    );
    let mut h = blake3::Hasher::new();
    h.update(&bytes);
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
    Ok(h.finalize().to_hex().to_string())
}

impl State {
    fn inputs(&self, base: &Path, id: &str) -> Result<String> {
        let t = self.tasks.get(id).context("unknown task")?;
        ensure!(!t.files.is_empty(), "declare verification inputs");
        let mut hasher = blake3::Hasher::new();
        hasher.update(&serde_json::to_vec(t)?);
        for name in &t.files {
            let mut file = std::fs::File::open(scoped(base, name)?)?;
            let mut h = blake3::Hasher::new();
            std::io::copy(&mut file, &mut h)?;
            hasher.update(h.finalize().as_bytes());
        }
        Ok(hasher.finalize().to_hex().to_string())
    }

    pub(crate) fn audit(&self, base: &Path) -> Result<Value> {
        let mut stale = std::collections::BTreeSet::new();
        for (id, evidence) in &self.evidence {
            if self.status[id] == "verified"
                && (self.inputs(base, id).ok().as_deref() != evidence["inputs"].as_str()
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

    pub(crate) fn check(&self, base: &Path, args: &Value) -> Result<Value> {
        ensure!(
            args["revision"].as_u64() == Some(self.revision as u64),
            "revision mismatch"
        );
        let id = args["id"].as_str().context("id required")?;
        ensure!(
            self.status.get(id).is_some_and(|s| s == "reported"),
            "report completion before checking"
        );
        let name = self.tasks[id].check.as_ref().context("task has no check")?;
        let path = PathBuf::from(
            std::env::var_os("SALEM_TRUST")
                .context("set SALEM_TRUST to an external local profile")?,
        );
        ensure!(
            path.is_absolute() && path.canonicalize()? == path && !path.starts_with(base),
            "unsafe trust profile"
        );
        let bytes = std::fs::read(path)?;
        let profile: Profile = serde_json::from_slice(&bytes)?;
        ensure!(profile.workspace == base, "different trusted workspace");
        let check = profile.checks.get(name).context("untrusted check")?;
        let bin = check.argv.first().context("empty check")?;
        ensure!(
            Path::new(bin).is_absolute() && (1..=3600).contains(&check.timeout_seconds),
            "invalid check configuration"
        );
        let before = self.inputs(base, id)?;
        let env = environment(base, name)?;
        if let Some(prev) = self.evidence.get(id) {
            ensure!(
                self.failures.get(id).copied().unwrap_or_default() < 2
                    || prev["inputs"] != before
                    || prev["environment"] != env,
                "repeated unchanged failure; revisit the task or profile"
            );
        }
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
        let unchanged = self.inputs(base, id).is_ok_and(|now| now == before)
            && environment(base, name).is_ok_and(|value| value == env);
        Ok(
            json!({"revision":self.revision,"id":id,"result":{"name":name,"code":code,"unchanged":unchanged,
            "inputs":before,"environment":env,"profile":blake3::hash(&bytes).to_hex().to_string(),"passed":code==Some(0)&&unchanged}}),
        )
    }
}
