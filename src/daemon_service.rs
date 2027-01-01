//! Explicit, per-user daemon login configuration.
use anyhow::{ensure, Context, Result};
use std::path::Path;

const MARKER: &str = "Managed by Salem daemon autostart";

fn project_id(root: &str) -> String {
    blake3::hash(root.as_bytes()).to_hex()[..16].to_owned()
}

fn path_text(path: &Path) -> Result<&str> {
    ensure!(path.is_absolute(), "daemon paths must be absolute");
    let value = path.to_str().context("daemon paths must be valid UTF-8")?;
    ensure!(
        !value.chars().any(char::is_control),
        "daemon paths cannot contain control characters"
    );
    Ok(value)
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn command(program: &str, args: &[&str]) -> Result<()> {
    let output = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .with_context(|| format!("cannot run {program}"))?;
    ensure!(
        output.status.success(),
        "{program} failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

#[cfg(unix)]
fn managed_file(path: &Path) -> Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(
                meta.file_type().is_file(),
                "refusing non-regular service file {}",
                path.display()
            );
            let contents = std::fs::read_to_string(path)?;
            ensure!(
                contents.contains(MARKER),
                "refusing to replace unmanaged service file {}",
                path.display()
            );
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

#[cfg(unix)]
fn write_managed(path: &Path, contents: &str) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let parent = path.parent().context("service file has no parent")?;
    std::fs::create_dir_all(parent)?;
    managed_file(path)?;
    let mut random = [0u8; 16];
    getrandom::getrandom(&mut random)
        .map_err(|e| anyhow::anyhow!("randomness unavailable: {e}"))?;
    let temp = parent.join(format!(".salem-daemon-{}", blake3::hash(&random).to_hex()));
    let result = (|| -> Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

#[cfg(target_os = "linux")]
fn unit_argument(value: &str) -> String {
    format!(
        "\"{}\"",
        value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
    )
}

#[cfg(target_os = "linux")]
fn configure_linux(enable: bool, executable: &str, root: &str) -> Result<()> {
    use std::path::PathBuf;
    let config = match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        Some(v) => PathBuf::from(v),
        None => {
            PathBuf::from(std::env::var_os("HOME").context("HOME is unavailable")?).join(".config")
        }
    };
    ensure!(
        config.is_absolute(),
        "user configuration directory must be absolute"
    );
    let name = format!("salem-daemon-{}.service", project_id(root));
    let file = config.join("systemd/user").join(&name);
    let exists = managed_file(&file)?;
    if enable {
        let working_directory = format!("{}/.", root.trim_end_matches('/')).replace('%', "%%");
        let unit = format!("# {MARKER}\n[Unit]\nDescription=Salem daemon\n\n[Service]\nType=simple\nExecStart={} daemon foreground\nWorkingDirectory={}\nRestart=on-failure\n\n[Install]\nWantedBy=default.target\n",
            unit_argument(executable), working_directory);
        write_managed(&file, &unit)?;
        command("systemctl", &["--user", "daemon-reload"])?;
        command("systemctl", &["--user", "enable", &name])?;
    } else if exists {
        command("systemctl", &["--user", "disable", &name])?;
        std::fs::remove_file(&file)?;
        command("systemctl", &["--user", "daemon-reload"])?;
    }
    Ok(())
}

#[cfg(any(target_os = "macos", windows))]
fn xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(target_os = "macos")]
fn configure_macos(enable: bool, executable: &str, root: &str) -> Result<()> {
    use std::path::PathBuf;
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is unavailable")?);
    ensure!(home.is_absolute(), "HOME must be absolute");
    let label = format!("org.salem.daemon.{}", project_id(root));
    let file = home
        .join("Library/LaunchAgents")
        .join(format!("{label}.plist"));
    let exists = managed_file(&file)?;
    if !enable && !exists {
        return Ok(());
    }
    let uid = std::process::Command::new("id")
        .arg("-u")
        .output()
        .context("cannot determine user ID")?;
    ensure!(uid.status.success(), "cannot determine user ID");
    let uid = std::str::from_utf8(&uid.stdout)?.trim();
    ensure!(
        !uid.is_empty() && uid.bytes().all(|b| b.is_ascii_digit()),
        "invalid user ID"
    );
    let domain = format!("gui/{uid}");
    let target = format!("{domain}/{label}");
    let loaded = std::process::Command::new("launchctl")
        .args(["print", &target])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .context("cannot run launchctl")?
        .success();
    if loaded {
        ensure!(
            exists,
            "refusing to modify an unmanaged loaded launch agent"
        );
        command("launchctl", &["bootout", &target])?;
    }
    if enable {
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<!-- {MARKER} -->
<plist version="1.0"><dict>
<key>Label</key><string>{label}</string>
<key>ProgramArguments</key><array><string>{}</string><string>daemon</string><string>foreground</string></array>
<key>WorkingDirectory</key><string>{}</string>
<key>RunAtLoad</key><true/>
</dict></plist>
"#,
            xml(executable),
            xml(root)
        );
        write_managed(&file, &plist)?;
        command("launchctl", &["bootstrap", &domain, path_text(&file)?])?;
    } else {
        std::fs::remove_file(file)?;
    }
    Ok(())
}

#[cfg(windows)]
fn configure_windows(enable: bool, executable: &str, root: &str) -> Result<()> {
    use std::io::Write;
    let identity = std::process::Command::new("whoami")
        .output()
        .context("cannot determine current user")?;
    ensure!(identity.status.success(), "cannot determine current user");
    let user = std::str::from_utf8(&identity.stdout)?.trim();
    ensure!(!user.is_empty(), "empty user identity");
    let name = format!("SalemDaemon-{}", project_id(&format!("{user}\0{root}")));
    let query = std::process::Command::new("schtasks")
        .args(["/Query", "/TN", &name, "/XML"])
        .stdin(std::process::Stdio::null())
        .output()
        .context("cannot query scheduled task")?;
    let exists = query.status.success();
    if exists {
        ensure!(
            task_xml_text(&query.stdout).contains(MARKER),
            "refusing to modify an unmanaged scheduled task"
        );
    }
    if !enable {
        if exists {
            command("schtasks", &["/Delete", "/TN", &name, "/F"])?;
        }
        return Ok(());
    }
    let task = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Description>{MARKER}</Description></RegistrationInfo>
<Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{}</UserId></LogonTrigger></Triggers>
<Principals><Principal id="Author"><UserId>{}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Enabled>true</Enabled></Settings>
<Actions Context="Author"><Exec><Command>{}</Command><Arguments>daemon foreground</Arguments><WorkingDirectory>{}</WorkingDirectory></Exec></Actions>
</Task>"#,
        xml(user),
        xml(user),
        xml(executable),
        xml(root)
    );
    let mut random = [0u8; 16];
    getrandom::getrandom(&mut random)
        .map_err(|e| anyhow::anyhow!("randomness unavailable: {e}"))?;
    let temp =
        std::env::temp_dir().join(format!("salem-task-{}.xml", blake3::hash(&random).to_hex()));
    let result = (|| -> Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        file.write_all(&[0xff, 0xfe])?;
        for unit in task.replace("UTF-8", "UTF-16").encode_utf16() {
            file.write_all(&unit.to_le_bytes())?;
        }
        drop(file);
        let mut args = vec!["/Create", "/TN", &name, "/XML", path_text(&temp)?];
        if exists {
            args.push("/F");
        }
        command("schtasks", &args)
    })();
    let _ = std::fs::remove_file(temp);
    result
}

#[cfg(windows)]
fn task_xml_text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xff, 0xfe]) || bytes.get(1) == Some(&0) {
        let bytes = bytes.strip_prefix(&[0xff, 0xfe]).unwrap_or(bytes);
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// Configure login startup for the current user. No service is installed implicitly.
pub fn configure(enable: bool, executable: &Path, root: &Path) -> Result<()> {
    let executable = path_text(executable)?;
    let root = path_text(root)?;
    #[cfg(target_os = "linux")]
    {
        configure_linux(enable, executable, root)
    }
    #[cfg(target_os = "macos")]
    {
        configure_macos(enable, executable, root)
    }
    #[cfg(windows)]
    {
        configure_windows(enable, executable, root)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = (enable, executable, root);
        anyhow::bail!("daemon autostart is unsupported on this operating system")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_relative_and_control_paths() {
        assert!(path_text(Path::new("relative")).is_err());
        #[cfg(unix)]
        assert!(path_text(Path::new("/tmp/a\nb")).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn escapes_systemd_arguments() {
        assert_eq!(unit_argument("/a b/%$\"\\"), "\"/a b/%%$\\\"\\\\\"");
    }
}
