//! Local IPC. Unix sockets verify the peer's effective user on both ends.
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use std::path::Path;

#[cfg(windows)]
pub use crate::windows_pipe::{Listener, Stream};
#[cfg(unix)]
pub use std::os::unix::net::{UnixListener as Listener, UnixStream as Stream};

#[cfg(unix)]
pub fn peer(stream: &Stream) -> Result<()> {
    use std::os::fd::AsRawFd;
    #[cfg(target_os = "linux")]
    let uid = unsafe {
        let mut cred: libc::ucred = std::mem::zeroed();
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        let rc = libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut len,
        );
        ensure!(
            rc == 0 && len as usize == std::mem::size_of::<libc::ucred>(),
            "cannot verify IPC peer"
        );
        cred.uid
    };
    #[cfg(target_os = "macos")]
    let uid = unsafe {
        let mut uid = 0;
        let mut gid = 0;
        ensure!(
            libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) == 0,
            "cannot verify IPC peer"
        );
        uid
    };
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    anyhow::bail!("peer credentials unsupported on this Unix");
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    ensure!(uid == unsafe { libc::geteuid() }, "unauthorized IPC peer");
    Ok(())
}

#[cfg(windows)]
pub fn peer(stream: &Stream) -> Result<()> {
    Ok(stream.peer()?)
}

#[cfg(unix)]
pub fn bind(dir: &Path) -> Result<(Listener, Value)> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
    let path = dir.join("s");
    if let Ok(meta) = path.symlink_metadata() {
        ensure!(
            meta.file_type().is_socket() && meta.uid() == unsafe { libc::geteuid() },
            "unsafe stale socket"
        );
        std::fs::remove_file(&path)?;
    }
    let listener = Listener::bind(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    Ok((listener, json!({"socket":path})))
}

#[cfg(windows)]
fn pipe_name(dir: &Path) -> String {
    let digest = blake3::hash(dir.as_os_str().as_encoded_bytes())
        .to_hex()
        .to_string();
    format!(r"\\.\pipe\salem-{}", &digest[..32])
}

#[cfg(windows)]
pub fn bind(dir: &Path) -> Result<(Listener, Value)> {
    let name = pipe_name(dir);
    Ok((Listener::bind(&name)?, json!({"pipe":name})))
}

#[cfg(unix)]
pub fn connect(dir: &Path, endpoint: &Value) -> Result<Stream> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let path = dir.join("s");
    ensure!(
        endpoint["socket"].as_str() == path.to_str(),
        "unexpected IPC endpoint"
    );
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.file_type().is_socket()
            && meta.uid() == unsafe { libc::geteuid() }
            && meta.mode() & 0o077 == 0,
        "unsafe IPC endpoint"
    );
    let stream = Stream::connect(path)?;
    peer(&stream)?;
    Ok(stream)
}

#[cfg(windows)]
pub fn connect(dir: &Path, endpoint: &Value) -> Result<Stream> {
    let name = pipe_name(dir);
    ensure!(
        endpoint["pipe"].as_str() == Some(&name),
        "unexpected IPC endpoint"
    );
    let stream = Stream::connect(&name)?;
    peer(&stream)?;
    Ok(stream)
}

#[cfg(unix)]
pub fn peek(stream: &Stream) -> std::io::Result<usize> {
    use std::os::fd::AsRawFd;
    let mut byte = 0u8;
    let n = unsafe {
        libc::recv(
            stream.as_raw_fd(),
            (&mut byte as *mut u8).cast(),
            1,
            libc::MSG_PEEK | libc::MSG_DONTWAIT,
        )
    };
    if n < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(n as usize)
    }
}

#[cfg(windows)]
pub fn peek(stream: &Stream) -> std::io::Result<usize> {
    stream.peek()
}

#[cfg(unix)]
pub fn cleanup(dir: &Path) {
    let _ = std::fs::remove_file(dir.join("s"));
}
#[cfg(windows)]
pub fn cleanup(_: &Path) {}

/// Remove an abandoned endpoint only after the caller holds the daemon lock.
#[cfg(unix)]
pub fn remove_stale(dir: &Path) -> Result<()> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let path = dir.join("s");
    match path.symlink_metadata() {
        Ok(meta) => {
            ensure!(
                meta.file_type().is_socket() && meta.uid() == unsafe { libc::geteuid() },
                "unsafe stale socket"
            );
            std::fs::remove_file(path)?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
#[cfg(windows)]
pub fn remove_stale(_: &Path) -> Result<()> {
    Ok(())
}

/// Wait for a readable Unix socket without changing shared socket options.
#[cfg(unix)]
pub fn read_ready(stream: &Stream, timeout_ms: i32) -> std::io::Result<bool> {
    use std::os::fd::AsRawFd;
    let mut fd = libc::pollfd {
        fd: stream.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let result = unsafe { libc::poll(&mut fd, 1, timeout_ms) };
    if result < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(result > 0)
}
