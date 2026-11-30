//! Windows data sources for the in-game performance check.
//!
//! Everything here is read-only and opens no handle to the game process:
//!   * GPU and drive numbers come from the same performance counters Task
//!     Manager uses (PDH, English counter names so it works on any language).
//!   * Per-thread CPU time comes from one system-wide snapshot
//!     (NtQuerySystemInformation), not from opening the game's threads.

use std::collections::HashSet;

use windows::core::PCWSTR;
use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::System::Performance::*;

const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
const SYSTEM_PROCESS_INFORMATION_CLASS: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(5);
const DXGI_ADAPTER_FLAG_SOFTWARE: u32 = 2;
const PDH_FMT_NOCAP100: u32 = 0x8000;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn pwstr_to_string(p: windows::core::PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { p.to_string().unwrap_or_default() }
}

// ---------- graphics adapters ----------

#[derive(Debug, Clone)]
pub struct Adapter {
    /// Same form as in counter instance names: "0x00000000_0x0000d1a5".
    pub luid: String,
    pub name: String,
    pub dedicated_bytes: u64,
}

pub fn luid_key(high: i32, low: u32) -> String {
    format!("0x{:08x}_0x{:08x}", high as u32, low)
}

/// Real (non-software) graphics adapters with their dedicated video memory.
pub fn adapters() -> Vec<Adapter> {
    let mut out = Vec::new();
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else { return out };
    for i in 0..16 {
        let Ok(a) = (unsafe { factory.EnumAdapters1(i) }) else { break };
        let Ok(d) = (unsafe { a.GetDesc1() }) else { continue };
        if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE != 0 || d.VendorId == 0x1414 {
            continue; // Microsoft Basic Render Driver / WARP
        }
        let len = d.Description.iter().position(|&c| c == 0).unwrap_or(d.Description.len());
        out.push(Adapter {
            luid: luid_key(d.AdapterLuid.HighPart, d.AdapterLuid.LowPart),
            name: String::from_utf16_lossy(&d.Description[..len]).trim().to_string(),
            dedicated_bytes: d.DedicatedVideoMemory as u64,
        });
    }
    out
}

// ---------- performance counters ----------

/// One GPU engine's utilization for one process.
#[derive(Debug, Clone, PartialEq)]
pub struct Engine {
    pub pid: u32,
    pub luid: String,
    pub eng: u32,
    pub util: f32,
}

/// Parses "pid_1112_luid_0x00000000_0x00013636_phys_0_eng_0_engtype_3D".
/// Returns None for engines that don't do rendering work (copy, video).
pub fn parse_engine(name: &str) -> Option<(u32, String, u32)> {
    let n = name.to_ascii_lowercase();
    let rest = n.strip_prefix("pid_")?;
    let (pid, rest) = rest.split_once("_luid_")?;
    let (luid, rest) = rest.split_once("_phys_")?;
    let (_, rest) = rest.split_once("_eng_")?;
    let (eng, kind) = rest.split_once("_engtype_")?;
    let renders = kind.starts_with("3d") || kind.starts_with("compute") || kind.starts_with("graphics");
    renders.then(|| Some((pid.parse().ok()?, luid.to_string(), eng.parse().ok()?)))?
}

/// "luid_0x00000000_0x00013636_phys_0" -> "0x00000000_0x00013636"
pub fn parse_adapter_instance(name: &str) -> Option<String> {
    let n = name.to_ascii_lowercase();
    Some(n.strip_prefix("luid_")?.split_once("_phys_")?.0.to_string())
}

#[derive(Debug, Default, Clone)]
pub struct CounterSample {
    /// None when this PC doesn't publish GPU counters.
    pub engines: Option<Vec<Engine>>,
    /// Dedicated video memory in use per adapter luid.
    pub vram_used: Vec<(String, u64)>,
    /// CPU speed relative to its base clock (100 = base, >100 = boosting).
    /// How busy the game's drive was, 0-100.
    pub disk_busy: Option<f32>,
}

pub struct Counters {
    query: PDH_HQUERY,
    engine: Option<PDH_HCOUNTER>,
    vram: Option<PDH_HCOUNTER>,
    disk_idle: Option<PDH_HCOUNTER>,
    buf: Vec<u8>,
}

// The handles are only ever used from the sampler thread that owns them.
unsafe impl Send for Counters {}

impl Counters {
    /// `drive` is the game's drive letter, for the drive-busy counter.
    pub fn open(drive: Option<char>) -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
            return None;
        }
        let add = |path: &str| {
            let w = wide(path);
            let mut c = PDH_HCOUNTER::default();
            (unsafe { PdhAddEnglishCounterW(query, PCWSTR(w.as_ptr()), 0, &mut c) } == 0).then_some(c)
        };
        let me = Self {
            query,
            engine: add(r"\GPU Engine(*)\Utilization Percentage"),
            vram: add(r"\GPU Adapter Memory(*)\Dedicated Usage"),
            disk_idle: drive.and_then(|d| add(&format!(r"\LogicalDisk({}:)\% Idle Time", d.to_ascii_uppercase()))),
            buf: Vec::new(),
        };
        // Rate counters need a first collection before they have values.
        unsafe { PdhCollectQueryData(query) };
        Some(me)
    }

    pub fn has_gpu(&self) -> bool {
        self.engine.is_some()
    }

    fn array(&mut self, c: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
        let fmt = PDH_FMT(PDH_FMT_DOUBLE.0 | PDH_FMT_NOCAP100);
        let (mut size, mut count) = (0u32, 0u32);
        let r = unsafe { PdhGetFormattedCounterArrayW(c, fmt, &mut size, &mut count, None) };
        if r != PDH_MORE_DATA || size == 0 {
            return if r == 0 { Some(Vec::new()) } else { None };
        }
        // u64-aligned buffer large enough for the items and their names.
        self.buf.resize(size as usize + 16, 0);
        let base = self.buf.as_mut_ptr();
        let aligned = unsafe { base.add(base.align_offset(8)) } as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if unsafe { PdhGetFormattedCounterArrayW(c, fmt, &mut size, &mut count, Some(aligned)) } != 0 {
            return None;
        }
        let items = unsafe { std::slice::from_raw_parts(aligned, count as usize) };
        Some(
            items
                .iter()
                // One bad instance (e.g. a process that just exited) is skipped, not fatal.
                .filter(|i| i.FmtValue.CStatus == PDH_CSTATUS_VALID_DATA || i.FmtValue.CStatus == PDH_CSTATUS_NEW_DATA)
                .map(|i| (unsafe { pwstr_to_string(i.szName) }, unsafe { i.FmtValue.Anonymous.doubleValue }))
                .collect(),
        )
    }

    fn single(&self, c: PDH_HCOUNTER) -> Option<f64> {
        let mut v = PDH_FMT_COUNTERVALUE::default();
        let fmt = PDH_FMT(PDH_FMT_DOUBLE.0 | PDH_FMT_NOCAP100);
        (unsafe { PdhGetFormattedCounterValue(c, fmt, None, &mut v) } == 0
            && (v.CStatus == PDH_CSTATUS_VALID_DATA || v.CStatus == PDH_CSTATUS_NEW_DATA))
            .then(|| unsafe { v.Anonymous.doubleValue })
    }

    pub fn sample(&mut self) -> CounterSample {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return CounterSample::default();
        }
        let engines = self.engine.and_then(|c| self.array(c)).map(|rows| {
            rows.into_iter()
                .filter_map(|(name, v)| {
                    let (pid, luid, eng) = parse_engine(&name)?;
                    Some(Engine { pid, luid, eng, util: v.clamp(0.0, 100.0) as f32 })
                })
                .collect()
        });
        let vram_used = self
            .vram
            .and_then(|c| self.array(c))
            .map(|rows| rows.into_iter().filter_map(|(n, v)| Some((parse_adapter_instance(&n)?, v.max(0.0) as u64))).collect())
            .unwrap_or_default();
        CounterSample {
            engines,
            vram_used,
            disk_busy: self.disk_idle.and_then(|c| self.single(c)).map(|idle| (100.0 - idle).clamp(0.0, 100.0) as f32),
        }
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

// ---------- processes and threads (one system-wide snapshot) ----------

#[derive(Debug, Clone)]
pub struct Proc {
    pub pid: u32,
    pub name: String,
    /// User + kernel time, 100 ns units.
    pub cpu_time: i64,
    /// (thread id, creation time, user + kernel time). Only for requested pids.
    pub threads: Vec<(u32, i64, i64)>,
}

#[derive(Default)]
pub struct ProcReader {
    buf: Vec<u64>,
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
const P_USER: usize = 0x28;
const P_KERNEL: usize = 0x30;
const P_NAME_LEN: usize = 0x38;
const P_NAME_PTR: usize = 0x40;
const P_PID: usize = 0x50;
const P_SIZE: usize = 0x100;
const T_KERNEL: usize = 0x00;
const T_USER: usize = 0x08;
const T_CREATE: usize = 0x10;
const T_TID: usize = 0x30;
const T_SIZE: usize = 0x50;

impl ProcReader {
    /// Every process with its CPU time; thread times only for `threads_of`.
    pub fn snapshot(&mut self, threads_of: &HashSet<u32>) -> Option<Vec<Proc>> {
        if self.buf.is_empty() {
            self.buf = vec![0u64; 512 * 1024]; // 4 MB to start
        }
        let mut len = 0u32;
        for _ in 0..5 {
            let bytes = (self.buf.len() * 8) as u32;
            let st = unsafe { NtQuerySystemInformation(SYSTEM_PROCESS_INFORMATION_CLASS, self.buf.as_mut_ptr().cast(), bytes, &mut len) };
            if st.0 == STATUS_INFO_LENGTH_MISMATCH {
                self.buf = vec![0u64; (len as usize / 8 + 64 * 1024).max(self.buf.len() * 2)];
                continue;
            }
            if st.0 < 0 {
                return None;
            }
            let b = unsafe { std::slice::from_raw_parts(self.buf.as_ptr() as *const u8, (len as usize).min(self.buf.len() * 8)) };
            return Some(parse_snapshot(b, threads_of));
        }
        None
    }
}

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
        out.push(Proc { pid, name, cpu_time: user + kernel, threads });
        if next == 0 {
            break;
        }
        off += next as usize;
    }
    out
}

// ---------- user activity ----------

pub fn foreground_pid() -> Option<u32> {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

/// Milliseconds since the last keyboard or mouse input.
pub fn idle_ms() -> u64 {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if !unsafe { GetLastInputInfo(&mut li) }.as_bool() {
        return 0;
    }
    unsafe { GetTickCount() }.wrapping_sub(li.dwTime) as u64
}

/// Packet numbers of connected Xbox-style controllers (they change on input).
pub fn controller_packets() -> Vec<(u32, u32)> {
    use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
    (0..4u32)
        .filter_map(|i| {
            let mut st = XINPUT_STATE::default();
            (unsafe { XInputGetState(i, &mut st) } == 0).then_some((i, st.dwPacketNumber))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_engine_instances() {
        assert_eq!(
            parse_engine("pid_1112_luid_0x00000000_0x00013636_phys_0_eng_0_engtype_3D"),
            Some((1112, "0x00000000_0x00013636".into(), 0))
        );
        assert_eq!(parse_engine("pid_9_luid_0x00000000_0x0000abcd_phys_0_eng_3_engtype_Compute_0").map(|e| e.2), Some(3));
        assert_eq!(parse_engine("pid_9_luid_0x00000000_0x0000abcd_phys_0_eng_10_engtype_Copy"), None);
        assert_eq!(parse_engine("pid_9_luid_0x00000000_0x0000abcd_phys_0_eng_7_engtype_VideoEncode"), None);
        assert_eq!(parse_engine("_total"), None);
        assert_eq!(parse_adapter_instance("luid_0x00000000_0x00013636_phys_0").as_deref(), Some("0x00000000_0x00013636"));
        assert_eq!(luid_key(0, 0x13636), "0x00000000_0x00013636");
    }

    /// Read-only: prints raw readings so they can be compared with Task Manager.
    /// `cargo test perf_sys_smoke -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn perf_sys_smoke() {
        let ads = adapters();
        for a in &ads {
            println!("adapter {} {} vram={} MB", a.luid, a.name, a.dedicated_bytes >> 20);
        }
        let mut c = Counters::open(Some('C')).expect("pdh");
        let mut pr = ProcReader::default();
        let me = std::process::id();
        let want: HashSet<u32> = [me].into_iter().collect();
        for i in 0..6 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let t0 = std::time::Instant::now();
            let s = c.sample();
            let t_pdh = t0.elapsed();
            let t1 = std::time::Instant::now();
            let procs = pr.snapshot(&want).expect("snapshot");
            let t_snap = t1.elapsed();
            let mut per: std::collections::HashMap<(String, u32), f32> = Default::default();
            for e in s.engines.iter().flatten() {
                *per.entry((e.luid.clone(), e.eng)).or_default() += e.util;
            }
            let mut by_luid: std::collections::HashMap<String, f32> = Default::default();
            for ((l, _), v) in per {
                let x = by_luid.entry(l).or_default();
                *x = x.max(v);
            }
            let mine = procs.iter().find(|p| p.pid == me).map(|p| p.threads.len()).unwrap_or(0);
            println!(
                "tick {i}: gpu={:?} vram={:?} disk_busy={:?} procs={} my_threads={} pdh={:?} snap={:?} fg={:?} idle={}ms pads={:?}",
                by_luid, s.vram_used.iter().map(|(l, b)| (l, b >> 20)).collect::<Vec<_>>(), s.disk_busy,
                procs.len(), mine, t_pdh, t_snap, foreground_pid(), idle_ms(), controller_packets()
            );
        }

        // A stand-in "game": one thread spinning flat out. Its busiest thread
        // should read close to 100% of one core.
        let mut child = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", "while($true){}"])
            .spawn()
            .expect("spawn");
        let pid = child.id();
        std::thread::sleep(std::time::Duration::from_secs(3));
        let want: HashSet<u32> = [pid].into_iter().collect();
        let a = pr.snapshot(&want).unwrap();
        let t0 = std::time::Instant::now();
        std::thread::sleep(std::time::Duration::from_secs(2));
        let b = pr.snapshot(&want).unwrap();
        let dt = t0.elapsed().as_nanos() as f64 / 100.0;
        let _ = child.kill();
        let th = |v: &[Proc]| -> std::collections::HashMap<(u32, i64), i64> {
            v.iter().find(|p| p.pid == pid).map(|p| p.threads.iter().map(|t| ((t.0, t.1), t.2)).collect()).unwrap_or_default()
        };
        let (ta, tb) = (th(&a), th(&b));
        let busiest = tb.iter().filter_map(|(k, v)| ta.get(k).map(|p| (v - p) as f64 / dt * 100.0)).fold(0.0, f64::max);
        let name = b.iter().find(|p| p.pid == pid).map(|p| p.name.clone());
        println!("busy child {pid} {name:?}: threads={} busiest={busiest:.1}%", tb.len());
        assert!(busiest > 80.0, "busiest thread {busiest}");
    }
}
