//! Per-user, local-only Windows named pipes. Handles are owned by File.
#![cfg(windows)]
use std::ffi::c_void;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, RawHandle};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};
use std::time::{Duration, Instant};

type Handle = *mut c_void;
const PIPE_REJECT_REMOTE_CLIENTS: u32 = 8;
const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x0008_0000;
#[repr(C)]
struct SecurityAttributes {
    length: u32,
    descriptor: Handle,
    inherit: i32,
}
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> Handle;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn CloseHandle(handle: Handle) -> i32;
    fn LocalFree(memory: Handle) -> Handle;
    fn CreateNamedPipeW(
        name: *const u16,
        access: u32,
        mode: u32,
        instances: u32,
        out_size: u32,
        in_size: u32,
        timeout: u32,
        security: *const SecurityAttributes,
    ) -> Handle;
    fn ConnectNamedPipe(pipe: Handle, overlapped: Handle) -> i32;
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        security: Handle,
        disposition: u32,
        flags: u32,
        template: Handle,
    ) -> Handle;
    fn WaitNamedPipeW(name: *const u16, timeout: u32) -> i32;
    fn SetNamedPipeHandleState(
        pipe: Handle,
        mode: *const u32,
        count: Handle,
        timeout: Handle,
    ) -> i32;
    fn GetNamedPipeClientProcessId(pipe: Handle, pid: *mut u32) -> i32;
    fn GetNamedPipeServerProcessId(pipe: Handle, pid: *mut u32) -> i32;
    fn PeekNamedPipe(
        pipe: Handle,
        buffer: Handle,
        size: u32,
        read: *mut u32,
        available: *mut u32,
        left: *mut u32,
    ) -> i32;
}
#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
    fn GetTokenInformation(
        token: Handle,
        class: u32,
        info: Handle,
        size: u32,
        needed: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: Handle, string: *mut *mut u16) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        sddl: *const u16,
        revision: u32,
        descriptor: *mut Handle,
        size: *mut u32,
    ) -> i32;
    fn GetSecurityInfo(
        handle: Handle,
        object_type: u32,
        information: u32,
        owner: *mut Handle,
        group: *mut Handle,
        dacl: *mut Handle,
        sacl: *mut Handle,
        descriptor: *mut Handle,
    ) -> u32;
    fn GetSecurityDescriptorDacl(
        descriptor: Handle,
        present: *mut i32,
        dacl: *mut Handle,
        defaulted: *mut i32,
    ) -> i32;
    fn SetSecurityInfo(
        handle: Handle,
        object_type: u32,
        information: u32,
        owner: Handle,
        group: Handle,
        dacl: Handle,
        sacl: Handle,
    ) -> u32;
}

/// Restrict an opened runtime object to its owner. Use the handle so a path
/// replacement cannot redirect the security change to another object.
pub fn secure_runtime_file(file: &File, directory: bool) -> io::Result<()> {
    use std::ptr::null_mut;
    let sid = process_sid(None)?;
    unsafe {
        let mut owner = null_mut();
        let mut descriptor = null_mut();
        let code = GetSecurityInfo(
            file.as_raw_handle(),
            1,
            1,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        );
        if code != 0 {
            return Err(io::Error::from_raw_os_error(code as i32));
        }
        let mut owner_text = null_mut();
        let converted = ConvertSidToStringSidW(owner, &mut owner_text);
        let owner_sid = if converted != 0 {
            let mut len = 0;
            while *owner_text.add(len) != 0 {
                len += 1;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(owner_text, len));
            LocalFree(owner_text.cast());
            Some(text)
        } else {
            None
        };
        LocalFree(descriptor);
        // Elevated Windows tokens can assign the built-in Administrators
        // group as the default owner. It is already privileged on the host.
        if owner_sid.as_deref() != Some(sid.as_str())
            && owner_sid.as_deref() != Some("S-1-5-32-544")
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "runtime object has another owner",
            ));
        }
        let flags = if directory { "OICI" } else { "" };
        let sddl = wide(&format!("D:P(A;{flags};GA;;;{sid})"));
        let mut descriptor = null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut descriptor,
            null_mut(),
        ) == 0
        {
            return Err(last());
        }
        let mut present = 0;
        let mut defaulted = 0;
        let mut dacl = null_mut();
        let result =
            if GetSecurityDescriptorDacl(descriptor, &mut present, &mut dacl, &mut defaulted) == 0
                || present == 0
                || dacl.is_null()
            {
                Err(io::Error::other("invalid runtime access control"))
            } else {
                let code = SetSecurityInfo(
                    file.as_raw_handle(),
                    1,
                    0x8000_0004,
                    null_mut(),
                    null_mut(),
                    dacl,
                    null_mut(),
                );
                if code == 0 {
                    Ok(())
                } else {
                    Err(io::Error::from_raw_os_error(code as i32))
                }
            };
        LocalFree(descriptor);
        result
    }
}
fn invalid(h: Handle) -> bool {
    h.is_null() || h as isize == -1
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn last() -> io::Error {
    io::Error::last_os_error()
}
struct Owned(Handle);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

fn process_sid(pid: Option<u32>) -> io::Result<String> {
    unsafe {
        let process = match pid {
            Some(id) => {
                let h = OpenProcess(0x1000, 0, id); // PROCESS_QUERY_LIMITED_INFORMATION
                if invalid(h) {
                    return Err(last());
                }
                Some(Owned(h))
            }
            None => None,
        };
        let handle = process
            .as_ref()
            .map_or_else(|| GetCurrentProcess(), |h| h.0);
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(handle, 8, &mut token) == 0 {
            return Err(last());
        }
        let token = Owned(token);
        let mut needed = 0;
        GetTokenInformation(token.0, 1, std::ptr::null_mut(), 0, &mut needed);
        if needed == 0 || needed > 65536 {
            return Err(io::Error::other("invalid token size"));
        }
        // TOKEN_USER begins with a pointer-aligned SID_AND_ATTRIBUTES.
        let mut buffer = vec![0usize; (needed as usize).div_ceil(std::mem::size_of::<usize>())];
        if GetTokenInformation(token.0, 1, buffer.as_mut_ptr().cast(), needed, &mut needed) == 0 {
            return Err(last());
        }
        let sid = buffer[0] as Handle;
        let mut string = std::ptr::null_mut();
        if ConvertSidToStringSidW(sid, &mut string) == 0 {
            return Err(last());
        }
        let mut len = 0;
        while *string.add(len) != 0 {
            len += 1;
        }
        let result = String::from_utf16_lossy(std::slice::from_raw_parts(string, len));
        LocalFree(string.cast());
        Ok(result)
    }
}

fn authorize_peer(actual: &str, expected: &str) -> io::Result<()> {
    if actual != expected {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "unauthorized pipe peer",
        ));
    }
    Ok(())
}
fn file(h: Handle) -> io::Result<File> {
    if invalid(h) {
        return Err(last());
    }
    Ok(unsafe { File::from_raw_handle(h as RawHandle) })
}
fn nonblocking(file: &File) -> io::Result<()> {
    let mode = 1u32; // PIPE_NOWAIT
    if unsafe {
        SetNamedPipeHandleState(
            file.as_raw_handle(),
            &mode,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(last());
    }
    Ok(())
}
fn create(name: &[u16], first: bool) -> io::Result<File> {
    let sid = process_sid(None)?;
    let sddl = wide(&format!("D:P(A;;GA;;;{sid})"));
    let mut descriptor = std::ptr::null_mut();
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut descriptor,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(last());
        }
        let attributes = SecurityAttributes {
            length: std::mem::size_of::<SecurityAttributes>() as u32,
            descriptor,
            inherit: 0,
        };
        let handle = CreateNamedPipeW(
            name.as_ptr(),
            3 | if first {
                FILE_FLAG_FIRST_PIPE_INSTANCE
            } else {
                0
            },
            PIPE_REJECT_REMOTE_CLIENTS,
            255,
            65536,
            65536,
            400,
            &attributes,
        );
        let result = file(handle);
        LocalFree(descriptor);
        result
    }
}

pub struct Listener {
    name: Vec<u16>,
    pending: Mutex<Option<File>>,
}
impl Listener {
    pub fn bind(name: &str) -> io::Result<Self> {
        let name = wide(name);
        let pending = create(&name, true)?;
        Ok(Self {
            name,
            pending: Mutex::new(Some(pending)),
        })
    }
    pub fn accept(&self) -> io::Result<(Stream, ())> {
        let mut slot = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        let pipe = match slot.take() {
            Some(f) => f,
            None => create(&self.name, false)?,
        };
        if unsafe { ConnectNamedPipe(pipe.as_raw_handle(), std::ptr::null_mut()) } == 0 {
            let error = last();
            match error.raw_os_error() {
                Some(535) => (), // already connected
                Some(232 | 109 | 233) => {
                    // Return to the caller after a client disconnects before
                    // acceptance. In particular, this may be the shutdown
                    // wakeup. Retrying here could block forever after stop.
                    *slot = Some(create(&self.name, false)?);
                    return Err(io::ErrorKind::WouldBlock.into());
                }
                _ => return Err(error),
            }
        }
        // Keep another instance alive before handing this one to a worker.
        *slot = Some(create(&self.name, false)?);
        nonblocking(&pipe)?;
        Ok((Stream::new(pipe, true), ()))
    }
}

pub struct Stream {
    file: File,
    server: bool,
    read_ms: AtomicU64,
    write_ms: AtomicU64,
}
impl Stream {
    fn new(file: File, server: bool) -> Self {
        Self {
            file,
            server,
            read_ms: AtomicU64::new(30000),
            write_ms: AtomicU64::new(30000),
        }
    }
    pub fn connect(name: &str) -> io::Result<Self> {
        let name = wide(name);
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            unsafe {
                if WaitNamedPipeW(name.as_ptr(), 100) != 0 {
                    let h = CreateFileW(
                        name.as_ptr(),
                        0xc0000000,
                        0,
                        std::ptr::null_mut(),
                        3,
                        0,
                        std::ptr::null_mut(),
                    );
                    if !invalid(h) {
                        let f = file(h)?;
                        nonblocking(&f)?;
                        return Ok(Self::new(f, false));
                    }
                }
                let error = last();
                // Another client can win the instance after WaitNamedPipeW.
                // No request has been sent, so retry only this connection race.
                if !matches!(error.raw_os_error(), Some(231 | 121)) || Instant::now() >= deadline {
                    return Err(error);
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    pub fn peer(&self) -> io::Result<()> {
        let mut pid = 0;
        let ok = unsafe {
            if self.server {
                GetNamedPipeClientProcessId(self.file.as_raw_handle(), &mut pid)
            } else {
                GetNamedPipeServerProcessId(self.file.as_raw_handle(), &mut pid)
            }
        };
        if ok == 0 || pid == 0 {
            return Err(last());
        }
        authorize_peer(&process_sid(Some(pid))?, &process_sid(None)?)
    }
    pub fn try_clone(&self) -> io::Result<Self> {
        let stream = Self::new(self.file.try_clone()?, self.server);
        stream
            .read_ms
            .store(self.read_ms.load(Ordering::Relaxed), Ordering::Relaxed);
        stream
            .write_ms
            .store(self.write_ms.load(Ordering::Relaxed), Ordering::Relaxed);
        Ok(stream)
    }
    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.read_ms.store(
            timeout.map_or(u64::MAX, |t| t.as_millis().min(u64::MAX as u128) as u64),
            Ordering::Relaxed,
        );
        Ok(())
    }
    pub fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.write_ms.store(
            timeout.map_or(u64::MAX, |t| t.as_millis().min(u64::MAX as u128) as u64),
            Ordering::Relaxed,
        );
        Ok(())
    }
    pub fn peek(&self) -> io::Result<usize> {
        let mut available = 0;
        if unsafe {
            PeekNamedPipe(
                self.file.as_raw_handle(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut available,
                std::ptr::null_mut(),
            )
        } == 0
        {
            let error = last();
            if error.raw_os_error() == Some(109) {
                return Ok(0);
            }
            return Err(error);
        }
        if available == 0 {
            Err(io::ErrorKind::WouldBlock.into())
        } else {
            Ok(available as usize)
        }
    }
}
fn wait(start: Instant, ms: u64) -> io::Result<()> {
    if start.elapsed().as_millis() >= ms as u128 {
        return Err(io::ErrorKind::TimedOut.into());
    }
    std::thread::sleep(Duration::from_millis(5));
    Ok(())
}
impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let start = Instant::now();
        loop {
            match self.peek() {
                Ok(0) => return Ok(0),
                Ok(_) => match self.file.read(buf) {
                    Err(ref e) if e.raw_os_error() == Some(232) => (),
                    result => return result,
                },
                Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => (),
                Err(e) => return Err(e),
            }
            wait(start, self.read_ms.load(Ordering::Relaxed))?;
        }
    }
}
impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let start = Instant::now();
        loop {
            match self.file.write(buf) {
                Ok(0) => return Ok(0),
                Err(ref e) if e.raw_os_error() == Some(232) => (),
                result => return result,
            }
            wait(start, self.write_ms.load(Ordering::Relaxed))?;
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_simulated_foreign_peer_identity() {
        assert_eq!(PIPE_REJECT_REMOTE_CLIENTS, 0x8);
        assert_eq!(FILE_FLAG_FIRST_PIPE_INSTANCE, 0x0008_0000);
        assert!(authorize_peer("S-1-5-21-1", "S-1-5-21-1").is_ok());
        assert_eq!(
            authorize_peer("S-1-5-21-2", "S-1-5-21-1")
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
    }
}
