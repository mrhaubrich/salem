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
        // Check the user manager before creating a persistent unit.
        command("systemctl", &["--user", "show", "--property=Version"])?;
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

/// Refuse to remove a registration belonging to another Salem installation.
pub fn verify_owner(executable: &Path, root: &Path) -> Result<()> {
    let executable = path_text(executable)?;
    let root = path_text(root)?;
    #[cfg(target_os = "linux")]
    {
        use std::path::PathBuf;
        let config = match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            Some(path) => PathBuf::from(path),
            None => {
                PathBuf::from(std::env::var_os("HOME").context("HOME unavailable")?).join(".config")
            }
        };
        ensure!(
            config.is_absolute(),
            "user configuration directory must be absolute"
        );
        let file = config
            .join("systemd/user")
            .join(format!("salem-daemon-{}.service", project_id(root)));
        if managed_file(&file)? {
            let expected = format!("ExecStart={} daemon foreground", unit_argument(executable));
            ensure!(
                std::fs::read_to_string(file)?
                    .lines()
                    .any(|line| line == expected),
                "daemon registration belongs to another installation"
            );
        }
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::path::PathBuf::from(std::env::var_os("HOME").context("HOME unavailable")?);
        ensure!(home.is_absolute(), "HOME must be absolute");
        let file = home
            .join("Library/LaunchAgents")
            .join(format!("org.salem.daemon.{}.plist", project_id(root)));
        if managed_file(&file)? {
            let expected = format!(
                "<array><string>{}</string><string>daemon</string>",
                xml(executable)
            );
            ensure!(
                std::fs::read_to_string(file)?.contains(&expected),
                "daemon registration belongs to another installation"
            );
        }
    }
    #[cfg(windows)]
    {
        let identity = std::process::Command::new("whoami").output()?;
        ensure!(identity.status.success(), "cannot determine current user");
        let user = std::str::from_utf8(&identity.stdout)?.trim();
        let name = format!("SalemDaemon-{}", project_id(&format!("{user}\0{root}")));
        let query = std::process::Command::new("schtasks")
            .args(["/Query", "/TN", &name, "/XML"])
            .output()?;
        if query.status.success() {
            let text = task_xml_text(&query.stdout);
            ensure!(
                text.contains(MARKER)
                    && text.contains("<Command>")
                    && task_command_matches(&text, executable),
                "daemon registration belongs to another installation"
            );
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    let _ = (executable, root);
    Ok(())
}

// Installation must never strand a login registration pointing at a removed
// executable. Inspect only Salem-owned definitions. Leave them untouched and
// require the user to disable them from their respective project directories.
fn registration_in_use(name: &str) -> Result<()> {
    anyhow::bail!("Salem daemon startup registration uses this executable ({name}). Stop the daemon and run 'salem daemon disable' from its project directory before replacing or removing the binary")
}

#[cfg(unix)]
fn inspect_definitions(
    directory: &Path,
    prefix: &str,
    suffix: &str,
    matches: impl Fn(&str) -> bool,
) -> Result<()> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let Some(id) = name
            .to_str()
            .and_then(|n| n.strip_prefix(prefix))
            .and_then(|n| n.strip_suffix(suffix))
        else {
            continue;
        };
        if id.len() != 16 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        ensure!(
            entry.file_type()?.is_file(),
            "cannot inspect non-regular daemon definition {}",
            entry.path().display()
        );
        let contents = std::fs::read_to_string(entry.path())?;
        if contents.contains(MARKER) && matches(&contents) {
            registration_in_use(&entry.path().display().to_string())?;
        }
    }
    Ok(())
}

/// Check for existing startup registrations without changing service state.
pub fn check_installed(executable: &Path) -> Result<()> {
    path_text(executable)?;
    #[cfg(target_os = "linux")]
    {
        use std::path::PathBuf;
        let config = match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            Some(v) => PathBuf::from(v),
            None => PathBuf::from(std::env::var_os("HOME").context("HOME is unavailable")?)
                .join(".config"),
        };
        ensure!(
            config.is_absolute(),
            "user configuration directory must be absolute"
        );
        let exe = path_text(executable)?;
        let current = format!("ExecStart={} daemon foreground", unit_argument(exe));
        inspect_definitions(
            &config.join("systemd/user"),
            "salem-daemon-",
            ".service",
            |text| {
                let Some(line) = text.lines().find(|line| line.starts_with("ExecStart=")) else {
                    return true;
                };
                // Edited definitions in an unfamiliar format need manual inspection.
                !(line.starts_with("ExecStart=\"") && line.ends_with("\" daemon foreground"))
                    || line == current
            },
        )?;
    }
    #[cfg(target_os = "macos")]
    {
        let home =
            std::path::PathBuf::from(std::env::var_os("HOME").context("HOME is unavailable")?);
        ensure!(home.is_absolute(), "HOME must be absolute");
        let argument = format!(
            "<array><string>{}</string><string>daemon</string>",
            xml(path_text(executable)?)
        );
        inspect_definitions(
            &home.join("Library/LaunchAgents"),
            "org.salem.daemon.",
            ".plist",
            |text| {
                !text.contains("<key>ProgramArguments</key><array><string>")
                    || text.contains(&argument)
            },
        )?;
    }
    #[cfg(windows)]
    {
        let output = std::process::Command::new("schtasks")
            .args(["/Query", "/FO", "CSV", "/NH"])
            .stdin(std::process::Stdio::null())
            .output()
            .context("cannot enumerate scheduled tasks")?;
        ensure!(output.status.success(), "cannot enumerate scheduled tasks");
        for name in task_names(&task_xml_text(&output.stdout)) {
            let query = std::process::Command::new("schtasks")
                .args(["/Query", "/TN", &name, "/XML"])
                .stdin(std::process::Stdio::null())
                .output()
                .context("cannot query scheduled task")?;
            ensure!(
                query.status.success(),
                "cannot inspect scheduled task {name}"
            );
            let text = task_xml_text(&query.stdout);
            if text.contains(MARKER) && task_command_matches(&text, path_text(executable)?) {
                registration_in_use(&name)?;
            }
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    anyhow::bail!("daemon autostart inspection is unsupported on this operating system");
    #[allow(unreachable_code)]
    Ok(())
}

#[cfg(windows)]
fn task_names(csv: &str) -> Vec<String> {
    csv.lines()
        .filter_map(|line| {
            let rest = line
                .trim_start_matches('\u{feff}')
                .strip_prefix("\"\\SalemDaemon-")?;
            let (id, _) = rest.split_once('"')?;
            (id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()))
                .then(|| format!("\\SalemDaemon-{id}"))
        })
        .collect()
}

#[cfg(windows)]
fn task_command_matches(text: &str, executable: &str) -> bool {
    fn normalize(path: &str) -> String {
        path.trim_start_matches(r"\\?\")
            .replace('/', "\\")
            .to_lowercase()
    }
    let Some((_, rest)) = text.split_once("<Command>") else {
        return true;
    };
    let Some((command, _)) = rest.split_once("</Command>") else {
        return true;
    };
    let decoded = command
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'");
    normalize(&decoded) == normalize(executable)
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

    #[cfg(unix)]
    #[test]
    fn inspection_only_blocks_owned_matching_definitions() {
        let mut random = [0u8; 16];
        getrandom::getrandom(&mut random).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "salem-service-test-{}",
            blake3::hash(&random).to_hex()
        ));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("salem-daemon-0123456789abcdef.service");
        let inspect = || {
            inspect_definitions(&dir, "salem-daemon-", ".service", |text| {
                text.contains("target")
            })
        };
        std::fs::write(&file, "target").unwrap();
        assert!(inspect().is_ok());
        std::fs::write(&file, format!("{MARKER} other")).unwrap();
        assert!(inspect().is_ok());
        std::fs::write(&file, format!("{MARKER} target")).unwrap();
        assert!(inspect().is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
