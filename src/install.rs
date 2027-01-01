use anyhow::{ensure, Result};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::Path;

const SKILL: &[u8] = include_bytes!("../skills/salem/SKILL.md");

pub fn skill(base: &Path, remove: bool) -> Result<Value> {
    ensure!(
        base.is_absolute(),
        "provide an absolute trusted skills directory"
    );
    let dir = base.join("salem");
    let file = dir.join("SKILL.md");
    if !remove {
        fs::create_dir_all(base)?;
    }
    ensure!(base.symlink_metadata()?.is_dir(), "unsafe profile");
    let dirs = [dir.clone(), dir.join("agents"), dir.join("assets")];
    for path in &dirs {
        match path.symlink_metadata() {
            Ok(m) => ensure!(m.is_dir(), "unsafe skill directory"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    let files = [
        (
            dir.join("assets/icon.png"),
            include_bytes!("../skills/salem/assets/icon.png").as_slice(),
        ),
        (
            dir.join("agents/openai.yaml"),
            include_bytes!("../skills/salem/agents/openai.yaml").as_slice(),
        ),
        (file.clone(), SKILL),
    ];
    let mut changes = Vec::new();
    for (path, data) in files {
        match path.symlink_metadata() {
            Ok(m) => {
                ensure!(
                    m.is_file() && fs::read(&path)? == data,
                    "refusing to change a different skill"
                );
                if remove {
                    changes.push((path, data));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if !remove {
                    changes.push((path, data));
                }
            }
            Err(e) => return Err(e.into()),
        }
    }
    let action = if changes.is_empty() {
        if remove {
            "absent"
        } else {
            "unchanged"
        }
    } else if remove {
        for (path, _) in changes.into_iter().rev() {
            fs::remove_file(&path)?;
            let parent = path.parent().unwrap();
            if parent != dir && parent.read_dir()?.next().is_none() {
                fs::remove_dir(parent)?;
            }
        }
        if dir.read_dir()?.next().is_none() {
            fs::remove_dir(&dir)?;
        }
        "removed"
    } else {
        for path in dirs {
            fs::create_dir_all(path)?;
        }
        for (path, data) in changes {
            let mut out = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)?;
            out.write_all(data)?;
            out.sync_all()?;
        }
        "installed"
    };
    Ok(json!({"action":action,"path":file}))
}

// The bundled reference makes both directions deterministic even offline.
// Never infer stock ownership from a filename or front matter alone.
const PREVIOUS: &[u8] = include_bytes!("skill-0.19.md");

pub fn transition(base: &Path, rollback: bool) -> Result<Value> {
    ensure!(base.is_absolute(), "absolute skills directory required");
    let dir = base.join("salem");
    let file = dir.join("SKILL.md");
    for path in [base, &dir, &file] {
        match path.symlink_metadata() {
            Ok(m) => ensure!(
                if path == file {
                    m.is_file()
                } else {
                    m.is_dir()
                },
                "unsafe skill path"
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return if rollback {
                    Ok(json!({"action":"unchanged","path":file}))
                } else {
                    skill(base, false)
                };
            }
            Err(e) => return Err(e.into()),
        }
    }
    let current = fs::read(&file)?;
    if !rollback && current == SKILL {
        return skill(base, false);
    }
    let marker = dir.join(".salem-upgraded-0.19");
    if rollback {
        if !marker.try_exists()? {
            return Ok(json!({"action":"unchanged","path":file}));
        }
        ensure!(
            marker.symlink_metadata()?.is_file() && fs::read(&marker)? == PREVIOUS,
            "invalid skill backup"
        );
    }
    let (before, after, action) = if rollback {
        (SKILL, PREVIOUS, "restored")
    } else {
        (PREVIOUS, SKILL, "updated")
    };
    ensure!(current == before || current == after, "customized skill");
    for (parent, name, expected) in [
        (
            "assets",
            "icon.png",
            include_bytes!("../skills/salem/assets/icon.png").as_slice(),
        ),
        (
            "agents",
            "openai.yaml",
            include_bytes!("../skills/salem/agents/openai.yaml").as_slice(),
        ),
    ] {
        let folder = dir.join(parent);
        let path = folder.join(name);
        ensure!(
            folder.symlink_metadata()?.is_dir()
                && path.symlink_metadata()?.is_file()
                && fs::read(path)? == expected,
            "customized skill assets"
        );
    }
    if !rollback {
        match fs::hard_link(&file, &marker) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => ensure!(
                marker.symlink_metadata()?.is_file() && fs::read(&marker)? == PREVIOUS,
                "different skill backup"
            ),
            Err(e) => return Err(e.into()),
        }
    }
    if current != after {
        let mut nonce = [0u8; 12];
        getrandom::getrandom(&mut nonce)
            .map_err(|_| anyhow::anyhow!("temporary name unavailable"))?;
        let tmp = dir.join(format!(".salem-{}.tmp", blake3::hash(&nonce)));
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        let result = (|| -> Result<()> {
            out.write_all(after)?;
            out.sync_all()?;
            drop(out);
            ensure!(fs::read(&file)? == before, "skill changed concurrently");
            fs::rename(&tmp, &file)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result?;
    }
    if rollback {
        fs::remove_file(marker)?;
    }
    Ok(json!({"action":action,"path":file}))
}

// Unix rename can replace a running executable. Installed writers take a
// shared lease for the process lifetime. The installer owns the directory
// gate before probing this lease, which closes the admission race.
#[cfg(unix)]
pub fn check_writers(dir: &Path) -> Result<()> {
    use anyhow::Context;
    ensure!(
        dir.is_absolute() && dir.symlink_metadata()?.is_dir(),
        "trusted installation directory required"
    );
    let path = dir.join(".salem-writers.lock");
    let lock = match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            ensure!(path.symlink_metadata()?.is_file(), "unsafe writer lock");
            fs::File::open(path)?
        }
        Err(e) => return Err(e.into()),
    };
    fs2::FileExt::try_lock_exclusive(&lock).context("stop active Salem writers and MCP servers")?;
    Ok(())
}
#[cfg(unix)]
pub fn writer_lease() -> Result<Option<fs::File>> {
    let exe = std::env::current_exe()?;
    let dir = exe
        .parent()
        .ok_or_else(|| anyhow::anyhow!("missing executable directory"))?;
    let path = dir.join(".salem-writers.lock");
    match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(m) => ensure!(m.is_file(), "unsafe writer lock"),
        Err(e) => return Err(e.into()),
    }
    let lock = fs::File::open(path)?;
    fs2::FileExt::try_lock_shared(&lock)?;
    ensure!(
        !dir.join(".salem-install.lock").try_exists()?,
        "Salem installation in progress"
    );
    Ok(Some(lock))
}
