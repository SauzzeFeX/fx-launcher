//! Process list without touching any process.
//!
//! Anti-cheat rule (see docs/CURRENT.md, "Compatibility policy"): FX never
//! opens a handle to a game, and never reads its memory. Everything here
//! comes from system-wide queries answered by the kernel:
//!   * `NtQuerySystemInformation(SystemProcessInformation)` for PIDs, names,
//!     CPU and thread times and working sets of every process at once;
//!   * `NtQuerySystemInformation(SystemProcessIdInformation)` for one
//!     process's full image path, by PID, without opening it.
//!
//! The usual alternatives are what this replaces: `OpenProcess` with
//! `PROCESS_VM_READ` plus `GetModuleFileNameEx` reads the target's loader
//! data out of its memory (that is what the sysinfo crate did).

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};
use windows::Win32::Storage::FileSystem::QueryDosDeviceW;

const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
const SYSTEM_PROCESS_INFORMATION: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(5);
const SYSTEM_PROCESS_ID_INFORMATION: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(88);
/// Re-read the drive-letter map at most this often when a path doesn't map.
const DEVICE_REFRESH: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Default)]
pub struct Proc {
    pub pid: u32,
    pub name: String,
    /// 100 ns units since 1601; with `pid` it identifies one process instance.
    pub create_time: i64,
    /// User + kernel time, 100 ns units.
    pub cpu_time: i64,
    pub working_set: u64,
    /// Pid of the process that started it (may since have exited or been reused).
    pub parent: u32,
    /// (thread id, creation time, user + kernel time). Only for requested pids.
    pub threads: Vec<(u32, i64, i64)>,
}

#[derive(Default)]
pub struct ProcReader {
    buf: Vec<u64>,
    paths: HashMap<(u32, i64), Option<String>>,
    devices: Vec<(String, String)>,
    devices_at: Option<Instant>,
}

impl ProcReader {
    /// Every process with its CPU time; thread times only for `threads_of`.
    pub fn snapshot(&mut self, threads_of: &HashSet<u32>) -> Option<Vec<Proc>> {
        if self.buf.is_empty() {
            self.buf = vec![0u64; 512 * 1024]; // 4 MB to start
        }
        let mut len = 0u32;
        for _ in 0..5 {
            let bytes = (self.buf.len() * 8) as u32;
            let st = unsafe { NtQuerySystemInformation(SYSTEM_PROCESS_INFORMATION, self.buf.as_mut_ptr().cast(), bytes, &mut len) };
            if st.0 == STATUS_INFO_LENGTH_MISMATCH {
                self.buf = vec![0u64; (len as usize / 8 + 64 * 1024).max(self.buf.len() * 2)];
                continue;
            }
            if st.0 < 0 {
                return None;
            }
            let b = unsafe { std::slice::from_raw_parts(self.buf.as_ptr() as *const u8, (len as usize).min(self.buf.len() * 8)) };
            let procs = parse_snapshot(b, threads_of);
            // Forget paths of processes that are gone.
            let live: HashSet<(u32, i64)> = procs.iter().map(|p| (p.pid, p.create_time)).collect();
            self.paths.retain(|k, _| live.contains(k));
            return Some(procs);
        }
        None
    }

    /// Full Win32 path of the process's exe, e.g. `D:\Games\X\x.exe`.
    /// Cached per process instance.
    pub fn image_path(&mut self, p: &Proc) -> Option<String> {
        if p.pid == 0 {
            return None;
        }
        if let Some(hit) = self.paths.get(&(p.pid, p.create_time)) {
            return hit.clone();
        }
        let resolved = nt_image_path(p.pid).and_then(|nt| self.dos_path(&nt));
        self.paths.insert((p.pid, p.create_time), resolved.clone());
        resolved
    }

    fn dos_path(&mut self, nt: &str) -> Option<String> {
        if let Some(p) = map_device(&self.devices, nt) {
            return Some(p);
        }
        // A drive may have been mounted since the map was read.
        if self.devices_at.is_none_or(|t| t.elapsed() >= DEVICE_REFRESH) {
            self.devices = dos_devices();
            self.devices_at = Some(Instant::now());
            return map_device(&self.devices, nt);
        }
        None
    }
}

/// `\Device\HarddiskVolume3\x.exe` -> `C:\x.exe`, using (drive, device) pairs.
fn map_device(devices: &[(String, String)], nt: &str) -> Option<String> {
    if let Some(rest) = nt.strip_prefix(r"\Device\Mup\") {
        return Some(format!(r"\\{rest}"));
    }
    devices.iter().find_map(|(drive, dev)| {
        let rest = nt.strip_prefix(dev.as_str())?;
        rest.starts_with('\\').then(|| format!("{drive}{rest}"))
    })
}

fn dos_devices() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for letter in b'A'..=b'Z' {
        let drive = format!("{}:", letter as char);
        let name: Vec<u16> = drive.encode_utf16().chain(std::iter::once(0)).collect();
        let mut buf = [0u16; 512];
        let n = unsafe { QueryDosDeviceW(PCWSTR(name.as_ptr()), Some(&mut buf)) } as usize;
        if n == 0 {
            continue;
        }
        let end = buf[..n].iter().position(|&c| c == 0).unwrap_or(n);
        let dev = String::from_utf16_lossy(&buf[..end]);
        if !dev.is_empty() {
            out.push((drive, dev));
        }
    }
    // Longest device first so `\Device\HarddiskVolume1` can't match volume 10.
    out.sort_by_key(|(_, d)| std::cmp::Reverse(d.len()));
    out
}

/// SYSTEM_PROCESS_ID_INFORMATION (x64): HANDLE pid; UNICODE_STRING name.
#[repr(C)]
struct ProcessIdInfo {
    pid: usize,
    len: u16,
    max_len: u16,
    buffer: *mut u16,
}

fn nt_image_path(pid: u32) -> Option<String> {
    let mut cap: usize = 1024;
    for _ in 0..3 {
        let mut buf = vec![0u16; cap / 2];
        let mut info = ProcessIdInfo { pid: pid as usize, len: 0, max_len: cap as u16, buffer: buf.as_mut_ptr() };
        let st = unsafe {
            NtQuerySystemInformation(SYSTEM_PROCESS_ID_INFORMATION, (&mut info as *mut ProcessIdInfo).cast(), std::mem::size_of::<ProcessIdInfo>() as u32, std::ptr::null_mut())
        };
        if st.0 == STATUS_INFO_LENGTH_MISMATCH && (info.max_len as usize) > cap {
            cap = (info.max_len as usize).min(u16::MAX as usize & !1);
            continue;
        }
        if st.0 < 0 {
            return None;
        }
        let n = (info.len as usize / 2).min(buf.len());
        return (n > 0).then(|| String::from_utf16_lossy(&buf[..n]));
    }
    None
}

fn rd<T: Copy>(b: &[u8], off: usize) -> Option<T> {
    if off + std::mem::size_of::<T>() > b.len() {
        return None;
    }
    Some(unsafe { std::ptr::read_unaligned(b.as_ptr().add(off) as *const T) })
}

// x64 layouts of SYSTEM_PROCESS_INFORMATION (0x100 bytes) and the
// SYSTEM_THREAD_INFORMATION entries (0x50 bytes) that follow it.
const P_NEXT: usize = 0x00;
const P_THREADS: usize = 0x04;
const P_CREATE: usize = 0x20;
const P_USER: usize = 0x28;
const P_KERNEL: usize = 0x30;
const P_NAME_LEN: usize = 0x38;
const P_NAME_PTR: usize = 0x40;
const P_PID: usize = 0x50;
const P_PARENT: usize = 0x58;
const P_WORKING_SET: usize = 0x90;
const P_SIZE: usize = 0x100;
const T_KERNEL: usize = 0x00;
const T_USER: usize = 0x08;
const T_CREATE: usize = 0x10;
const T_TID: usize = 0x30;
const T_SIZE: usize = 0x50;

fn parse_snapshot(b: &[u8], threads_of: &HashSet<u32>) -> Vec<Proc> {
    let mut out = Vec::with_capacity(512);
    let mut off = 0usize;
    loop {
        let (Some(next), Some(nthreads), Some(user), Some(kernel), Some(pid)) = (
            rd::<u32>(b, off + P_NEXT),
            rd::<u32>(b, off + P_THREADS),
            rd::<i64>(b, off + P_USER),
            rd::<i64>(b, off + P_KERNEL),
            rd::<usize>(b, off + P_PID),
        ) else {
            break;
        };
        let name_len = rd::<u16>(b, off + P_NAME_LEN).unwrap_or(0) as usize / 2;
        let name_ptr = rd::<usize>(b, off + P_NAME_PTR).unwrap_or(0);
        // The name buffer points into the same snapshot buffer.
        let name = if name_ptr != 0 && name_len > 0 {
            let start = name_ptr.wrapping_sub(b.as_ptr() as usize);
            if start.checked_add(name_len * 2).is_some_and(|e| e <= b.len()) {
                let s: Vec<u16> = (0..name_len).filter_map(|i| rd::<u16>(b, start + i * 2)).collect();
                String::from_utf16_lossy(&s)
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        let pid = pid as u32;
        let mut threads = Vec::new();
        if threads_of.contains(&pid) {
            for t in 0..nthreads as usize {
                let toff = off + P_SIZE + t * T_SIZE;
                if let (Some(k), Some(u), Some(c), Some(tid)) =
                    (rd::<i64>(b, toff + T_KERNEL), rd::<i64>(b, toff + T_USER), rd::<i64>(b, toff + T_CREATE), rd::<usize>(b, toff + T_TID))
                {
                    threads.push((tid as u32, c, k + u));
                }
            }
        }
        out.push(Proc {
            pid,
            name,
            create_time: rd::<i64>(b, off + P_CREATE).unwrap_or(0),
            cpu_time: user + kernel,
            working_set: rd::<usize>(b, off + P_WORKING_SET).unwrap_or(0) as u64,
            parent: rd::<usize>(b, off + P_PARENT).unwrap_or(0) as u32,
            threads,
        });
        if next == 0 {
            break;
        }
        off += next as usize;
    }
    out
}

/// FX's own processes: `me` plus its WebView2 and PresentMon children (and
/// their children). Anything else FX started, such as a game launched
/// directly, is left out. A child must have started after its parent, so a
/// reused pid can't pull in an unrelated process.
pub fn own_family(procs: &[Proc], me: u32) -> Vec<&Proc> {
    let ours = |p: &Proc| {
        let n = p.name.to_ascii_lowercase();
        n == "msedgewebview2.exe" || n.starts_with("presentmon")
    };
    let Some(root) = procs.iter().find(|p| p.pid == me) else { return Vec::new() };
    let mut out = vec![root];
    let mut i = 0;
    while i < out.len() {
        let (pid, born) = (out[i].pid, out[i].create_time);
        for p in procs {
            if p.parent == pid && p.pid != pid && p.create_time >= born && ours(p) && !out.iter().any(|o| o.pid == p.pid) {
                out.push(p);
            }
        }
        i += 1;
    }
    out
}

// ---------- small system facts (no process access) ----------

/// Logical processors.
pub fn cpu_count() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

/// The CPU's marketing name, from the registry (as Task Manager shows it).
pub fn cpu_name() -> String {
    winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
        .and_then(|k| k.get_value::<String, _>("ProcessorNameString"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// (total, available) physical memory in bytes, as Windows reports it.
pub fn memory() -> Option<(u64, u64)> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    (m.ullTotalPhys > 0).then_some((m.ullTotalPhys, m.ullAvailPhys))
}

/// Installed RAM visible to Windows, in bytes.
pub fn total_memory() -> u64 {
    memory().map_or(0, |m| m.0)
}

/// Seconds since Windows started.
pub fn uptime_secs() -> u64 {
    (unsafe { windows::Win32::System::SystemInformation::GetTickCount64() }) / 1000
}

/// Fixed (non-removable, non-network) drives: (mount like `C:`, total bytes, free bytes).
pub fn fixed_drives() -> Vec<(String, u64, u64)> {
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
    const DRIVE_FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let root = format!("{}:\\", (b'A' + i as u8) as char);
        let w: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
        if unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) } != DRIVE_FIXED {
            continue;
        }
        let (mut free, mut total) = (0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), Some(&mut free), Some(&mut total), None) }.is_ok() && total > 0 {
            out.push((root.trim_end_matches('\\').to_string(), total, free));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_family_takes_only_webview_and_presentmon_children() {
        let p = |pid, parent, name: &str, create_time| Proc { pid, parent, name: name.into(), create_time, ..Default::default() };
        let procs = vec![
            p(10, 1, "fx launcher.exe", 100),
            p(11, 10, "msedgewebview2.exe", 110),
            p(12, 11, "msedgewebview2.exe", 120), // renderer under the browser process
            p(13, 10, "PresentMon-2.6.0-x64.exe", 130),
            p(14, 10, "game.exe", 140),            // launched by FX, not FX's cost
            p(15, 14, "msedgewebview2.exe", 150),  // under the game
            p(16, 10, "msedgewebview2.exe", 50),   // older than FX: reused pid
        ];
        let mut got: Vec<u32> = own_family(&procs, 10).iter().map(|p| p.pid).collect();
        got.sort();
        assert_eq!(got, vec![10, 11, 12, 13]);
        assert!(own_family(&procs, 99).is_empty());
    }

    /// The parent pid is read from the right offset: a child we start names us.
    #[test]
    fn snapshot_reads_parent_pid() {
        let mut child = std::process::Command::new("cmd.exe").args(["/D", "/C", "ping -n 3 127.0.0.1 >nul"]).spawn().unwrap();
        let procs = ProcReader::default().snapshot(&HashSet::new()).expect("snapshot");
        let _ = child.kill();
        let _ = child.wait();
        let c = procs.iter().find(|p| p.pid == child.id()).expect("child listed");
        assert_eq!(c.parent, std::process::id());
    }

    #[test]
    fn maps_nt_paths_to_drive_letters() {
        let devs = vec![
            ("D:".to_string(), r"\Device\HarddiskVolume10".to_string()),
            ("C:".to_string(), r"\Device\HarddiskVolume1".to_string()),
        ];
        assert_eq!(map_device(&devs, r"\Device\HarddiskVolume1\Games\x.exe").as_deref(), Some(r"C:\Games\x.exe"));
        assert_eq!(map_device(&devs, r"\Device\HarddiskVolume10\y.exe").as_deref(), Some(r"D:\y.exe"));
        // Volume 1 must not swallow volume 11.
        assert_eq!(map_device(&devs, r"\Device\HarddiskVolume11\z.exe"), None);
        assert_eq!(map_device(&devs, r"\Device\Mup\server\share\g.exe").as_deref(), Some(r"\\server\share\g.exe"));
    }

    /// Reads real data: our own process must be listed with its exe path,
    /// and protected system processes must resolve without being opened.
    #[test]
    fn snapshot_finds_self_with_path() {
        let mut r = ProcReader::default();
        let procs = r.snapshot(&HashSet::new()).expect("snapshot");
        let me = procs.iter().find(|p| p.pid == std::process::id()).expect("self listed").clone();
        assert!(me.create_time > 0 && me.working_set > 0);
        let path = r.image_path(&me).expect("own path");
        let exe = std::env::current_exe().unwrap();
        assert_eq!(path.to_ascii_lowercase(), exe.to_string_lossy().to_ascii_lowercase());
        // csrss.exe is a protected process: OpenProcess with VM_READ fails on it,
        // the system query still names its image.
        if let Some(c) = procs.iter().find(|p| p.name.eq_ignore_ascii_case("csrss.exe")).cloned() {
            let p = r.image_path(&c).expect("protected path");
            assert!(p.to_ascii_lowercase().ends_with(r"\system32\csrss.exe"), "{p}");
        }
    }

    #[test]
    fn system_facts_are_sane() {
        assert!(cpu_count() >= 1);
        assert!(total_memory() > 512 * 1024 * 1024);
        let (t, a) = memory().unwrap();
        assert!(a > 0 && a < t);
        assert!(uptime_secs() > 0);
        assert!(fixed_drives().iter().any(|(m, t, f)| m == "C:" && t > f));
    }
}
