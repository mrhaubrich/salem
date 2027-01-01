//! Local diagnostics contain counters and health states only.
use serde_json::{json, Value};

pub fn resources() -> Value {
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string("/proc/self/status").ok();
        let field = |name: &str| {
            status.as_ref().and_then(|s| {
                s.lines().find_map(|line| {
                    line.strip_prefix(name)
                        .and_then(|n| n.split_whitespace().next()?.parse::<u64>().ok())
                })
            })
        };
        let ticks = std::fs::read_to_string("/proc/self/stat")
            .ok()
            .and_then(|s| {
                let fields: Vec<_> = s.rsplit_once(')')?.1.split_whitespace().collect();
                Some(
                    fields
                        .get(11)?
                        .parse::<u64>()
                        .ok()?
                        .saturating_add(fields.get(12)?.parse().ok()?),
                )
            });
        let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        let cpu_ms = ticks.and_then(|t| (hz > 0).then(|| t.saturating_mul(1000) / hz as u64));
        let io = std::fs::read_to_string("/proc/self/io").ok();
        let io_field = |name: &str| {
            io.as_ref().and_then(|s| {
                s.lines().find_map(|line| {
                    line.strip_prefix(name)
                        .and_then(|n| n.trim().parse::<u64>().ok())
                })
            })
        };
        json!({"resident_kib":field("VmRSS:"),"peak_resident_kib":field("VmHWM:"),
            "cpu_ticks":ticks,"cpu_millis":cpu_ms,"read_bytes":io_field("read_bytes:"),
            "write_bytes":io_field("write_bytes:")})
    }
    #[cfg(target_os = "macos")]
    {
        unsafe {
            let mut info: libc::mach_task_basic_info = std::mem::zeroed();
            let mut count =
                (std::mem::size_of_val(&info) / std::mem::size_of::<libc::natural_t>()) as u32;
            #[allow(deprecated)]
            let task = libc::mach_task_self();
            let ok = libc::task_info(
                task,
                libc::MACH_TASK_BASIC_INFO,
                (&mut info as *mut libc::mach_task_basic_info).cast(),
                &mut count,
            ) == 0;
            if !ok {
                return json!({"resident_kib":null,"cpu_millis":null});
            }
            let ms = |t: libc::time_value_t| {
                (t.seconds as u64).saturating_mul(1000) + t.microseconds as u64 / 1000
            };
            json!({"resident_kib":info.resident_size/1024,"peak_resident_kib":info.resident_size_max/1024,
                "cpu_millis":ms(info.user_time)+ms(info.system_time),"read_bytes":null,"write_bytes":null})
        }
    }
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        #[repr(C)]
        #[derive(Default)]
        struct Memory {
            cb: u32,
            faults: u32,
            peak_ws: usize,
            ws: usize,
            peak_paged: usize,
            paged: usize,
            peak_nonpaged: usize,
            nonpaged: usize,
            pagefile: usize,
            peak_pagefile: usize,
        }
        #[repr(C)]
        #[derive(Default)]
        struct Io {
            read_ops: u64,
            write_ops: u64,
            other_ops: u64,
            read_bytes: u64,
            write_bytes: u64,
            other_bytes: u64,
        }
        #[repr(C)]
        #[derive(Default, Clone, Copy)]
        struct FileTime {
            low: u32,
            high: u32,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> *mut c_void;
            fn GetProcessTimes(
                p: *mut c_void,
                c: *mut FileTime,
                e: *mut FileTime,
                k: *mut FileTime,
                u: *mut FileTime,
            ) -> i32;
            fn GetProcessIoCounters(p: *mut c_void, io: *mut Io) -> i32;
        }
        #[link(name = "psapi")]
        extern "system" {
            fn GetProcessMemoryInfo(p: *mut c_void, m: *mut Memory, cb: u32) -> i32;
        }
        unsafe {
            let process = GetCurrentProcess();
            let mut memory = Memory {
                cb: std::mem::size_of::<Memory>() as u32,
                ..Default::default()
            };
            let mem_ok = GetProcessMemoryInfo(process, &mut memory, memory_size()) != 0;
            fn memory_size() -> u32 {
                std::mem::size_of::<Memory>() as u32
            }
            let mut io = Io::default();
            let io_ok = GetProcessIoCounters(process, &mut io) != 0;
            let (mut c, mut e, mut k, mut u) = (
                FileTime::default(),
                FileTime::default(),
                FileTime::default(),
                FileTime::default(),
            );
            let time_ok = GetProcessTimes(process, &mut c, &mut e, &mut k, &mut u) != 0;
            let ticks = |t: FileTime| ((t.high as u64) << 32) | t.low as u64;
            json!({"resident_kib":mem_ok.then_some(memory.ws/1024),"peak_resident_kib":mem_ok.then_some(memory.peak_ws/1024),
                "cpu_millis":time_ok.then(|| (ticks(k)+ticks(u))/10000),
                "read_bytes":io_ok.then_some(io.read_bytes),"write_bytes":io_ok.then_some(io.write_bytes)})
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    json!({"resident_kib":null,"cpu_millis":null})
}

/// Inspect only bounded, regular SQLite snapshots. No project content is returned.
pub fn storage() -> Value {
    let Ok(root) = crate::workspace_gate::current_root() else {
        return json!({"state":"unknown"});
    };
    let cache = root.join(".salem/cache");
    let mut checked = 0usize;
    let mut failed = 0usize;
    let mut truncated = false;
    match std::fs::symlink_metadata(&cache) {
        Ok(meta) if meta.is_dir() => match std::fs::read_dir(&cache) {
            Ok(entries) => {
                for entry in entries {
                    let Ok(entry) = entry else {
                        failed += 1;
                        continue;
                    };
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) != Some("sqlite3") {
                        continue;
                    }
                    if checked + failed >= 64 {
                        truncated = true;
                        break;
                    }
                    let healthy = (|| -> rusqlite::Result<bool> {
                        let meta = std::fs::symlink_metadata(&path)
                            .map_err(|_| rusqlite::Error::InvalidPath(path.clone()))?;
                        if !meta.is_file() {
                            return Ok(false);
                        }
                        let db = rusqlite::Connection::open_with_flags(
                            &path,
                            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                                | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
                        )?;
                        db.execute_batch("PRAGMA trusted_schema=OFF;")?;
                        let result: String =
                            db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
                        Ok(result == "ok")
                    })()
                    .unwrap_or(false);
                    if healthy {
                        checked += 1;
                    } else {
                        failed += 1;
                    }
                }
            }
            Err(_) => failed += 1,
        },
        Ok(_) => failed += 1,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(_) => failed += 1,
    }
    json!({"healthy_snapshots":checked,"failed_snapshots":failed,"truncated":truncated,
        "state":if failed > 0 {"degraded"} else if checked == 0 {"unknown"} else {"healthy"}})
}

/// Count live reservations across the workspace's plans. Failure is conservative:
/// an unreadable plan prevents an update handoff.
pub fn active_tasks() -> anyhow::Result<usize> {
    let root = crate::workspace_gate::current_root()?.join(".salem");
    if !root.is_dir() {
        return Ok(0);
    }
    let mut count = crate::guard::outstanding(&root)?;
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let id = if name == "events" {
            "default"
        } else if let Some(id) = name.strip_prefix("events-") {
            id
        } else {
            continue;
        };
        anyhow::ensure!(entry.file_type()?.is_dir(), "unsafe plan journal");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let control = crate::mcp::Control::remote(
            move || {
                anyhow::ensure!(
                    std::time::Instant::now() < deadline,
                    "diagnostic deadline exceeded"
                );
                Ok(())
            },
            || Ok(()),
        );
        let status = crate::store::run_embedded("status", &json!({"plan_id":id}), Some(&control))?;
        count += status["claims"].as_object().map_or(0, |v| v.len());
        if !status["active"].is_null() {
            count += 1;
        }
    }
    Ok(count)
}
