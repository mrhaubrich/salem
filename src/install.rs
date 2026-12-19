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
