//! Frame timing through Intel's PresentMon (bundled next to the app).
//!
//! PresentMon reads Windows' own graphics events (ETW), so nothing touches the
//! game. Windows only allows that for administrators or members of the
//! "Performance Log Users" group; health offers a one-time fix that adds the
//! user to that group. Without it the check runs on CPU/GPU load alone.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const SESSION: &str = "FXLauncher";
/// SHA-256 of PresentMon-2.6.0-x64.exe; see scripts/fetch-presentmon.mjs.
const PRESENTMON_SHA256: &str = "b2a706bc6ad475749e3b7e3409263aa1e6906d45bdcf993f6dbc0f660188f1af";
/// "Performance Log Users", and the High integrity level (elevated admin).
const PERF_LOG_USERS: &str = "S-1-5-32-559";
const HIGH_INTEGRITY: &str = "S-1-16-12288";
/// Frames longer than this are pauses (alt-tab, loading), not stutters.
/// Also keeps values inside the u16 storage (max 655 ms).
const MAX_FRAME_MS: f32 = 650.0;
/// Frame times are stored in hundredths of a millisecond.
pub const UNIT: f32 = 100.0;

// ---------- decoding PresentMon's output ----------

/// Turns PresentMon's stdout bytes into lines. Its CSV is UTF-16LE with a
/// byte-order mark; plain UTF-8 is accepted too.
#[derive(Default)]
pub struct LineDecoder {
    utf16: Option<bool>,
    bytes: Vec<u8>,
    text: String,
}

impl LineDecoder {
    pub fn push(&mut self, data: &[u8]) -> Vec<String> {
        self.bytes.extend_from_slice(data);
        if self.utf16.is_none() {
            if self.bytes.len() < 2 {
                return Vec::new();
            }
            let bom16 = self.bytes[..2] == [0xFF, 0xFE];
            self.utf16 = Some(bom16 || (self.bytes.len() >= 2 && self.bytes[1] == 0 && self.bytes[0] != 0));
            if bom16 {
                self.bytes.drain(..2);
            }
        }
        if self.utf16 == Some(true) {
            let even = self.bytes.len() & !1;
            let units: Vec<u16> = self.bytes[..even].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            self.bytes.drain(..even);
            self.text.push_str(&String::from_utf16_lossy(&units));
        } else {
            // Keep an incomplete UTF-8 sequence at the end for the next push.
            let cut = match std::str::from_utf8(&self.bytes) {
                Ok(_) => self.bytes.len(),
                Err(e) => e.valid_up_to(),
            };
            self.text.push_str(&String::from_utf8_lossy(&self.bytes[..cut]));
            self.bytes.drain(..cut);
        }
        let mut out = Vec::new();
        while let Some(i) = self.text.find('\n') {
            let line: String = self.text.drain(..=i).collect();
            let line = line.trim_end_matches(['\r', '\n']).trim_start_matches('\u{feff}');
            if !line.is_empty() {
                out.push(line.to_string());
            }
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub pid: u32,
    pub swap: String,
    pub ms: f32,
}

struct Cols {
    pid: usize,
    swap: usize,
    ms: usize,
    n: usize,
}

/// Reads PresentMon CSV lines. Columns are found by header name, so the
/// order or extra columns of another PresentMon version don't matter.
#[derive(Default)]
pub struct Parser {
    cols: Option<Cols>,
}

impl Parser {
    pub fn line(&mut self, line: &str) -> Option<Frame> {
        let f: Vec<&str> = line.split(',').collect();
        if f.first().is_some_and(|h| h.trim() == "Application") {
            let at = |name: &str| f.iter().position(|h| h.trim() == name);
            self.cols = match (at("ProcessID"), at("SwapChainAddress"), at("MsBetweenPresents").or_else(|| at("MsBetweenAppStart"))) {
                (Some(pid), Some(swap), Some(ms)) => Some(Cols { pid, swap, ms, n: f.len() }),
                _ => None,
            };
            return None;
        }
        let c = self.cols.as_ref()?;
        if f.len() < c.n {
            return None;
        }
        let ms: f32 = f[c.ms].trim().parse().ok().filter(|m: &f32| m.is_finite() && *m > 0.0)?;
        Some(Frame { pid: f[c.pid].trim().parse().ok()?, swap: f[c.swap].trim().to_string(), ms })
    }
}

// ---------- running PresentMon ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapState {
    Running,
    /// No permission: the user isn't in "Performance Log Users".
    NotEnabled,
    /// PresentMon isn't next to the app, or it isn't the expected file.
    Missing,
    Failed,
}

impl TapState {
    pub fn as_str(self) -> &'static str {
        match self {
            TapState::Running => "ok",
            TapState::NotEnabled => "not_enabled",
            TapState::Missing => "missing",
            TapState::Failed => "failed",
        }
    }
}

#[derive(Default)]
struct Shared {
    frames: Vec<Frame>,
    stderr: String,
}

pub struct FrameTap {
    child: Option<Child>,
    shared: Arc<Mutex<Shared>>,
    exe: PathBuf,
    state: TapState,
    /// Frames seen per (pid, swap chain), to pick the game's main window.
    chains: HashMap<(u32, String), f32>,
    pub got_frames: bool,
}

pub fn presentmon_path() -> Option<PathBuf> {
    let p = std::env::current_exe().ok()?.parent()?.join("presentmon.exe");
    p.is_file().then_some(p)
}

/// Guards against a damaged or swapped file. Not a strong boundary: the
/// per-user install folder is writable by the same user as the app itself.
fn sha256_ok(p: &std::path::Path) -> bool {
    use sha2::{Digest, Sha256};
    let Ok(bytes) = std::fs::read(p) else { return false };
    let hex: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    hex == PRESENTMON_SHA256
}

impl FrameTap {
    pub fn start() -> FrameTap {
        let mut tap = FrameTap {
            child: None,
            shared: Arc::default(),
            exe: PathBuf::new(),
            state: TapState::Missing,
            chains: HashMap::new(),
            got_frames: false,
        };
        let Some(exe) = presentmon_path().filter(|p| sha256_ok(p)) else { return tap };
        tap.exe = exe;
        if !permission().in_token {
            tap.state = TapState::NotEnabled;
            return tap;
        }
        let spawned = Command::new(&tap.exe)
            .args([
                "--output_stdout",
                "--no_console_stats",
                "--no_track_input",
                "--exclude",
                "dwm.exe",
                "--session_name",
                SESSION,
                "--stop_existing_session",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
        let Ok(mut child) = spawned else {
            tap.state = TapState::Failed;
            return tap;
        };
        if let Some(mut out) = child.stdout.take() {
            let shared = tap.shared.clone();
            std::thread::spawn(move || {
                let (mut dec, mut parser, mut buf) = (LineDecoder::default(), Parser::default(), [0u8; 16384]);
                while let Ok(n) = out.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let frames: Vec<Frame> = dec.push(&buf[..n]).iter().filter_map(|l| parser.line(l)).collect();
                    if !frames.is_empty() {
                        let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                        // Never let an unread buffer grow without bound.
                        if s.frames.len() < 200_000 {
                            s.frames.extend(frames);
                        }
                    }
                }
            });
        }
        if let Some(mut err) = child.stderr.take() {
            let shared = tap.shared.clone();
            std::thread::spawn(move || {
                let (mut dec, mut buf) = (LineDecoder::default(), [0u8; 4096]);
                while let Ok(n) = err.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let lines = dec.push(&buf[..n]);
                    let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                    for l in lines {
                        if s.stderr.len() < 4096 {
                            s.stderr.push_str(&l);
                            s.stderr.push('\n');
                        }
                    }
                }
            });
        }
        tap.child = Some(child);
        tap.state = TapState::Running;
        tap
    }

    pub fn state(&mut self) -> TapState {
        if self.state == TapState::Running {
            if let Some(Ok(Some(code))) = self.child.as_mut().map(|c| c.try_wait()) {
                let denied = self.shared.lock().unwrap_or_else(|e| e.into_inner()).stderr.to_ascii_lowercase().contains("access denied");
                self.state = if code.code() == Some(6) || denied { TapState::NotEnabled } else { TapState::Failed };
            }
        }
        self.state
    }

    /// Frame times (in 1/100 ms) the game drew since the last call. Only the
    /// game's busiest swap chain (its main window) counts.
    pub fn drain(&mut self, pids: &HashSet<u32>) -> Vec<u16> {
        let frames = std::mem::take(&mut self.shared.lock().unwrap_or_else(|e| e.into_inner()).frames);
        let mine: Vec<Frame> = frames.into_iter().filter(|f| pids.contains(&f.pid)).collect();
        // Recent counts only (they fade each second), so a swap chain the
        // game recreates (resolution change, fullscreen toggle) takes over fast.
        for n in self.chains.values_mut() {
            *n *= 0.5;
        }
        self.chains.retain(|_, n| *n >= 0.5);
        for f in &mine {
            *self.chains.entry((f.pid, f.swap.clone())).or_default() += 1.0;
        }
        let Some(main) = self.chains.iter().max_by(|a, b| a.1.total_cmp(b.1)).map(|(k, _)| k.clone()) else { return Vec::new() };
        let out: Vec<u16> = mine
            .iter()
            .filter(|f| f.pid == main.0 && f.swap == main.1 && f.ms <= MAX_FRAME_MS)
            .map(|f| (f.ms * UNIT).round().clamp(1.0, u16::MAX as f32) as u16)
            .collect();
        self.got_frames |= !out.is_empty();
        out
    }
}

impl Drop for FrameTap {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
            // Killing PresentMon can leave its trace session running.
            let _ = Command::new(&self.exe)
                .args(["--session_name", SESSION, "--terminate_existing_session"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
    }
}

// ---------- permission ----------

#[derive(Debug, Clone, Copy, Default)]
pub struct Permission {
    /// Frame timing works in this sign-in session.
    pub in_token: bool,
}

/// A Windows tool by full path, so a same-named program on PATH (Git's
/// whoami, for one) is never picked up instead.
/// Uses GetSystemDirectoryW, not the SystemRoot variable, which a process
/// environment could point elsewhere (this path is also run elevated).
pub fn system32(exe: &str) -> PathBuf {
    let mut buf = [0u16; 260];
    let n = unsafe { windows::Win32::System::SystemInformation::GetSystemDirectoryW(Some(&mut buf)) } as usize;
    let dir = if n > 0 && n < buf.len() { PathBuf::from(String::from_utf16_lossy(&buf[..n])) } else { PathBuf::from(r"C:\Windows\System32") };
    dir.join(exe)
}

fn whoami(args: &[&str]) -> Option<String> {
    let out = Command::new(system32("whoami.exe")).args(args).creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn permission() -> Permission {
    let groups = whoami(&["/groups", "/fo", "csv", "/nh"]).unwrap_or_default();
    Permission { in_token: groups_allow(&groups) }
}

pub fn groups_allow(whoami_groups: &str) -> bool {
    whoami_groups.contains(PERF_LOG_USERS) || whoami_groups.contains(HIGH_INTEGRITY)
}

/// The signed-in user's SID, e.g. S-1-5-21-...-1001.
pub fn user_sid() -> Option<String> {
    let out = whoami(&["/user", "/fo", "csv", "/nh"])?;
    out.split(',').nth(1).map(|s| s.trim().trim_matches('"').to_string()).filter(|s| valid_sid(s))
}

pub fn valid_sid(s: &str) -> bool {
    s.starts_with("S-1-") && s.len() < 200 && s[1..].bytes().all(|b| b.is_ascii_digit() || b == b'-')
}

pub const GROUP_SID: &str = PERF_LOG_USERS;

// ---------- statistics ----------

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FrameStats {
    pub avg_fps: f32,
    /// FPS of the slowest 1% / 0.1% of frames (99th / 99.9th percentile frame time).
    pub low1_fps: f32,
    pub low01_fps: f32,
    pub median_ms: f32,
    pub stutters: u32,
    pub stutters_per_min: f32,
    pub frames: u32,
}

/// A stutter: a frame at least 2.5x the recent typical frame and at least
/// 20 ms (so 300 FPS hiccups don't count).
const STUTTER_X: f32 = 2.5;
const STUTTER_MIN_MS: f32 = 20.0;
const WINDOW: usize = 120;
/// Fewer frames than this and the numbers mean little.
const MIN_FRAMES: usize = 300;

/// Number of stutters in each run of frames (one run per sample), judged
/// against the rolling median of the frames before it.
pub fn stutter_counts(runs: &[&[u16]]) -> Vec<u32> {
    let mut window: std::collections::VecDeque<u16> = std::collections::VecDeque::with_capacity(WINDOW);
    let mut median = 0.0f32;
    let mut since = 0usize;
    runs.iter()
        .map(|run| {
            let mut n = 0;
            for &f in *run {
                let ms = f as f32 / UNIT;
                if window.len() >= WINDOW / 2 && ms >= STUTTER_MIN_MS && ms >= median * STUTTER_X {
                    n += 1;
                }
                if window.len() == WINDOW {
                    window.pop_front();
                }
                window.push_back(f);
                since += 1;
                // Recomputing the median every few frames is plenty.
                if since >= 16 || window.len() < WINDOW {
                    since = 0;
                    let mut v: Vec<u16> = window.iter().copied().collect();
                    v.sort_unstable();
                    median = v[v.len() / 2] as f32 / UNIT;
                }
            }
            n
        })
        .collect()
}

fn pctl(sorted: &[u16], p: f32) -> f32 {
    let i = ((sorted.len() as f32 - 1.0) * p).round() as usize;
    sorted[i.min(sorted.len() - 1)] as f32 / UNIT
}

pub fn frame_stats(frames: &[u16], stutters: u32) -> Option<FrameStats> {
    if frames.len() < MIN_FRAMES {
        return None;
    }
    let total_ms: f64 = frames.iter().map(|&f| f as f64 / UNIT as f64).sum();
    if total_ms <= 0.0 {
        return None;
    }
    let mut sorted = frames.to_vec();
    sorted.sort_unstable();
    let minutes = (total_ms / 60_000.0) as f32;
    Some(FrameStats {
        avg_fps: (frames.len() as f64 / total_ms * 1000.0) as f32,
        low1_fps: 1000.0 / pctl(&sorted, 0.99),
        low01_fps: 1000.0 / pctl(&sorted, 0.999),
        median_ms: pctl(&sorted, 0.5),
        stutters,
        stutters_per_min: if minutes > 0.0 { stutters as f32 / minutes } else { 0.0 },
        frames: frames.len() as u32,
    })
}

/// FPS over a set of frame times, for the live line and the chart.
pub fn fps_of(frames: &[u16]) -> Option<f32> {
    let total: f64 = frames.iter().map(|&f| f as f64).sum();
    (total > 0.0).then(|| (frames.len() as f64 / (total / UNIT as f64) * 1000.0) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(s: &str) -> Vec<u8> {
        let mut b = vec![0xFF, 0xFE];
        for u in s.replace('\n', "\r\n").encode_utf16() {
            b.extend_from_slice(&u.to_le_bytes());
        }
        b
    }

    fn parse_all(bytes: &[u8], chunk: usize) -> Vec<Frame> {
        let (mut d, mut p) = (LineDecoder::default(), Parser::default());
        bytes.chunks(chunk).flat_map(|c| d.push(c)).filter_map(|l| p.line(&l)).collect()
    }

    const SAMPLE: &str = include_str!("testdata/presentmon_sample.csv");

    #[test]
    fn parses_real_utf16_output_in_odd_chunks() {
        for chunk in [1, 3, 7, 4096] {
            let frames = parse_all(&utf16(SAMPLE), chunk);
            assert_eq!(frames.len(), 80, "chunk {chunk}");
            assert_eq!(frames.iter().filter(|f| f.pid == 1268).count(), 43);
            assert_eq!(frames.iter().filter(|f| f.pid == 10792).count(), 18);
            assert!(frames.iter().all(|f| f.ms > 0.0));
        }
    }

    #[test]
    fn parses_utf8_too() {
        assert_eq!(parse_all(SAMPLE.as_bytes(), 5).len(), 80);
    }

    #[test]
    fn columns_found_by_name_and_na_skipped() {
        let mut p = Parser::default();
        assert!(p.line("Application,SwapChainAddress,Junk,MsBetweenPresents,ProcessID").is_none());
        assert_eq!(p.line("a.exe,0x1,x,16.5,42"), Some(Frame { pid: 42, swap: "0x1".into(), ms: 16.5 }));
        assert!(p.line("a.exe,0x1,x,NA,42").is_none());
        assert!(p.line("a.exe,0x1").is_none());
    }

    #[test]
    fn no_header_no_frames() {
        assert!(Parser::default().line("a.exe,1,0x1,16.0").is_none());
    }

    #[test]
    fn drain_keeps_the_main_swap_chain() {
        let mut tap = FrameTap { child: None, shared: Arc::default(), exe: PathBuf::new(), state: TapState::Running, chains: HashMap::new(), got_frames: false };
        {
            let mut s = tap.shared.lock().unwrap();
            for _ in 0..10 {
                s.frames.push(Frame { pid: 5, swap: "main".into(), ms: 10.0 });
            }
            s.frames.push(Frame { pid: 5, swap: "overlay".into(), ms: 50.0 });
            s.frames.push(Frame { pid: 9, swap: "other".into(), ms: 10.0 });
            s.frames.push(Frame { pid: 5, swap: "main".into(), ms: 5000.0 });
        }
        let got = tap.drain(&HashSet::from([5]));
        assert_eq!(got, vec![1000; 10]);
        assert!(tap.got_frames);
    }

    #[test]
    fn stats_and_stutters() {
        let mut frames = vec![1000u16; 1000]; // 10 ms = 100 FPS
        frames[500] = 5000; // 50 ms spike
        frames[800] = 2400; // 24 ms: under 2.5x
        let st = stutter_counts(&[&frames[..600], &frames[600..]]);
        assert_eq!(st, vec![1, 0]);
        let s = frame_stats(&frames, st.iter().sum()).unwrap();
        assert!((s.avg_fps - 1000.0 / (10.0 + 54.0 / 1000.0)).abs() < 0.5, "{}", s.avg_fps);
        assert_eq!(s.median_ms, 10.0);
        assert!((s.low1_fps - 100.0).abs() < 0.1);
        assert!(s.low01_fps < 50.0);
        assert_eq!(s.stutters, 1);
        assert!(frame_stats(&frames[..100], 0).is_none());
    }

    #[test]
    fn fast_hiccups_are_not_stutters() {
        let mut frames = vec![300u16; 500]; // 3 ms
        frames[300] = 1500; // 15 ms: 5x, but under 20 ms
        assert_eq!(stutter_counts(&[&frames]), vec![0]);
    }

    #[test]
    fn permission_and_sids() {
        assert!(groups_allow("\"BUILTIN\\Performance Log Users\",\"Alias\",\"S-1-5-32-559\",\"Mandatory group\""));
        assert!(!groups_allow("\"Mandatory Label\\Medium Mandatory Level\",\"Label\",\"S-1-16-8192\",\"\""));
        assert!(valid_sid("S-1-5-21-1-2-3-1001"));
        assert!(!valid_sid("S-1-5-21'; rm"));
        assert!(!valid_sid("S-1-5 x"));
        assert!(!valid_sid("X-1-5"));
    }
}
