use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::Path;

fn render(client: &str, old: &str) -> Result<String> {
    let exe = std::env::current_exe()?;
    let bin = exe.to_str().context("non-UTF8 executable path")?;
    if client == "codex" {
        let config: toml::Table = toml::from_str(old)?;
        if let Some(table) = config.get("mcp_servers") {
            ensure!(
                table.is_table() && table.get("salem").is_none(),
                "existing or incompatible mcp_servers entry"
            );
        }
        let cmd = toml::Value::String(bin.into());
        let rendered = format!("{old}\n[mcp_servers.salem]\ncommand = {cmd}\nargs = [\"mcp\"]\n");
        let _: toml::Table = toml::from_str(&rendered)?;
        return Ok(rendered);
    }
    let (key, entry) = match client {
        "claude" => (
            "mcpServers",
            json!({"type":"stdio","command":bin,"args":["mcp"]}),
        ),
        "copilot" => (
            "mcpServers",
            json!({"type":"local","command":bin,"args":["mcp"],"tools":["*"]}),
        ),
        "vscode" => (
            "servers",
            json!({"type":"stdio","command":bin,"args":["mcp"]}),
        ),
        "opencode" => (
            "mcp",
            json!({"type":"local","command":[bin,"mcp"],"enabled":true}),
        ),
        _ => anyhow::bail!("expected codex, claude, copilot, vscode or opencode"),
    };
    let mut cfg: Value = if old.trim().is_empty() {
        json!({})
    } else {
        crate::strict::parse(old.as_bytes())?
    };
    let group = cfg
        .as_object_mut()
        .context("configuration must be a JSON object")?
        .entry(key)
        .or_insert(json!({}))
        .as_object_mut()
        .context("invalid MCP section")?;
    ensure!(!group.contains_key("salem"), "Salem already configured");
    group.insert("salem".into(), entry);
    Ok(serde_json::to_string_pretty(&cfg)? + "\n")
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}

pub fn configure(client: &str, action: &str, path: &Path) -> Result<Value> {
    ensure!(path.is_absolute(), "pass absolute configuration path");
    let parent = path.parent().context("expected a file")?;
    ensure!(
        crate::canonical(parent)?,
        "expected existing canonical configuration directory"
    );
    let filename = path
        .file_name()
        .and_then(|s| s.to_str())
        .context("invalid filename")?;
    let backups = std::path::PathBuf::from(
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .context("HOME needed for private backups")?,
    )
    .join(".local/state/salem/backups");
    ensure!(backups.is_absolute(), "HOME must be absolute");
    let backup = backups.join(
        blake3::hash(path.as_os_str().as_encoded_bytes())
            .to_hex()
            .to_string(),
    );
    let tmp = parent.join(format!(".{filename}.salem-tmp"));
    let exists = path.try_exists()?;
    if let Ok(meta) = path.symlink_metadata() {
        ensure!(meta.is_file(), "unsafe configuration file");
    }
    let current = if exists {
        fs::read_to_string(path)?
    } else {
        String::new()
    };
    let hash = |s: &str| blake3::hash(s.as_bytes()).to_hex().to_string();
    if action == "remove" {
        ensure!(backup.symlink_metadata()?.is_file(), "unsafe backup");
        let data: Value = serde_json::from_slice(&fs::read(&backup)?)?;
        ensure!(
            data["client"] == client && data["after"] == hash(&current),
            "configuration changed since installation"
        );
        if data["existed"] == true {
            write_new(
                &tmp,
                data["before"]
                    .as_str()
                    .context("missing backup")?
                    .as_bytes(),
            )?;
            fs::rename(&tmp, path)?;
        } else {
            fs::remove_file(path)?;
        }
        fs::remove_file(backup)?;
    } else {
        let new = render(client, &current)?;
        if action == "preview" {
            return Ok(
                json!({"client":client,"path":path,"entry":render(client,"")?,"backup":backup}),
            );
        }
        ensure!(action == "install", "expected preview, install or remove");
        ensure!(!tmp.try_exists()?, "temporary file exists");
        let data = json!({"client":client,"existed":exists,"before":current,"after":hash(&new)});
        fs::create_dir_all(&backups)?;
        write_new(&backup, &serde_json::to_vec(&data)?)?;
        write_new(&tmp, new.as_bytes())?;
        ensure!(
            if exists {
                fs::read_to_string(path)? == current
            } else {
                !path.try_exists()?
            },
            "concurrent edit"
        );
        fs::rename(&tmp, path)?;
    }
    Ok(json!({"client":client,"action":action,"path":path}))
}
