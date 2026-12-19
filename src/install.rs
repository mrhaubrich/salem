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
    if let Ok(m) = dir.symlink_metadata() {
        ensure!(m.is_dir(), "unsafe skill directory");
    } else if !remove {
        fs::create_dir(&dir)?;
    }
    let action = if let Ok(m) = file.symlink_metadata() {
        ensure!(
            m.is_file() && fs::read(&file)? == SKILL,
            "refusing to change a different skill"
        );
        if remove {
            fs::remove_file(&file)?;
            if dir.read_dir()?.next().is_none() {
                fs::remove_dir(&dir)?;
            }
            "removed"
        } else {
            "unchanged"
        }
    } else if remove {
        "absent"
    } else {
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file)?;
        out.write_all(SKILL)?;
        out.sync_all()?;
        "installed"
    };
    Ok(json!({"action":action,"path":file}))
}
