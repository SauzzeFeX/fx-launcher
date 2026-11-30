//! Windows data sources for the in-game performance check.
//!
//! Everything here is read-only and opens no handle to the game process:
//!   * GPU and drive numbers come from the same performance counters Task
//!     Manager uses (PDH, English counter names so it works on any language).
//!   * Per-thread CPU time comes from one system-wide snapshot
//!     (NtQuerySystemInformation), not from opening the game's threads.

use windows::core::PCWSTR;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::System::Performance::*;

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
    /// How busy the game's drive was, 0-100.
    pub disk_busy: Option<f32>,
    /// Shared (system) memory the graphics card uses, per adapter luid.
    pub shared_vram: Vec<(String, u64)>,
    /// "% Performance Limit": how far the processor is held below its
    /// rated speed (power plan, power or heat limits), 0-100.
    pub perf_limit: Option<f32>,
    /// Processor time spent in driver deferred procedure calls, 0-100.
    pub dpc: Option<f32>,
    /// Pages read from disk per second (hard page faults).
    pub hard_faults: Option<f32>,
}

pub struct Counters {
    query: PDH_HQUERY,
    engine: Option<PDH_HCOUNTER>,
    vram: Option<PDH_HCOUNTER>,
    shared_vram: Option<PDH_HCOUNTER>,
    disk_idle: Option<PDH_HCOUNTER>,
    perf_limit: Option<PDH_HCOUNTER>,
    dpc: Option<PDH_HCOUNTER>,
    page_reads: Option<PDH_HCOUNTER>,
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
        // Each counter is optional: one that this PC lacks leaves the others working.
        let me = Self {
            query,
            engine: add(r"\GPU Engine(*)\Utilization Percentage"),
            vram: add(r"\GPU Adapter Memory(*)\Dedicated Usage"),
            shared_vram: add(r"\GPU Adapter Memory(*)\Shared Usage"),
            disk_idle: drive.and_then(|d| add(&format!(r"\LogicalDisk({}:)\% Idle Time", d.to_ascii_uppercase()))),
            perf_limit: add(r"\Processor Information(_Total)\% Performance Limit"),
            dpc: add(r"\Processor(_Total)\% DPC Time"),
            page_reads: add(r"\Memory\Page Reads/sec"),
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

    /// A per-adapter memory counter, keyed by adapter luid.
    fn per_adapter(&mut self, c: Option<PDH_HCOUNTER>) -> Vec<(String, u64)> {
        c.and_then(|c| self.array(c))
            .map(|rows| rows.into_iter().filter_map(|(n, v)| Some((parse_adapter_instance(&n)?, v.max(0.0) as u64))).collect())
            .unwrap_or_default()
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
        let vram_used = self.per_adapter(self.vram);
        let shared_vram = self.per_adapter(self.shared_vram);
        let pct = |v: f64| v.clamp(0.0, 100.0) as f32;
        CounterSample {
            engines,
            vram_used,
            shared_vram,
            disk_busy: self.disk_idle.and_then(|c| self.single(c)).map(|idle| pct(100.0 - idle)),
            // The counter is the share of rated speed the processor can still give
            // (100 = not limited); store how far below rated speed it was held.
            perf_limit: self.perf_limit.and_then(|c| self.single(c)).map(|v| pct(100.0 - v)),
            dpc: self.dpc.and_then(|c| self.single(c)).map(pct),
            hard_faults: self.page_reads.and_then(|c| self.single(c)).map(|v| v.max(0.0) as f32),
        }
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

// ---------- processes and threads (one system-wide snapshot) ----------

pub use crate::procs::ProcReader;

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
    use crate::procs::Proc;
    use std::collections::HashSet;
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
                "tick {i}: gpu={:?} vram={:?} shared={:?} disk_busy={:?} perf_limit={:?} dpc={:?} hard_faults={:?} procs={} my_threads={} pdh={:?} snap={:?} fg={:?} idle={}ms pads={:?}",
                by_luid, s.vram_used.iter().map(|(l, b)| (l, b >> 20)).collect::<Vec<_>>(),
                s.shared_vram.iter().map(|(l, b)| (l, b >> 20)).collect::<Vec<_>>(), s.disk_busy, s.perf_limit, s.dpc, s.hard_faults,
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
