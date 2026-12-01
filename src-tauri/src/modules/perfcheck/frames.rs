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

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Frame {
    pub pid: u32,
    pub swap: String,
    pub ms: f32,
    /// MsGPUBusy: how long the graphics card worked on this frame.
    pub gpu_busy: Option<f32>,
    /// MsGPUWait: how long the graphics card sat idle within this frame.
    pub gpu_wait: Option<f32>,
    /// MsCPUWait: how long the game spent inside Present, held back by V-Sync,
    /// a driver cap or a full queue. MsCPUBusy (the rest of the frame) isn't
    /// read: it includes a game's own frame-cap sleep, so it can't show
    /// processor work.
    pub cpu_wait: Option<f32>,
    /// MsBetweenDisplayChange, only for frames that reached the screen.
    pub shown_ms: Option<f32>,
    /// False when PresentMon reports the frame was never displayed.
    pub displayed: Option<bool>,
    /// Index into PRESENT_MODES.
    pub mode: Option<u8>,
    /// MsPCLatency: input-to-screen time from the game's own latency markers
    /// (NVIDIA Reflex style). Most games don't send them.
    pub latency: Option<f32>,
    /// |MsAnimationError|: how far the motion shown was from the game's own
    /// clock. Low means smooth motion.
    pub anim_error: Option<f32>,
    /// Index into FRAME_TYPES, when PresentMon knows who made the frame.
    pub frame_type: Option<u8>,
}

/// How frames reach the screen, as PresentMon names them. The last slot is
/// "anything else".
pub const PRESENT_MODES: [&str; 7] = [
    "Hardware: Independent Flip",
    "Hardware Composed: Independent Flip",
    "Hardware: Legacy Flip",
    "Hardware: Legacy Copy to front buffer",
    "Composed: Flip",
    "Composed: Copy with GPU GDI",
    "Other",
];

/// Who made a frame, as PresentMon names it: the game, or frame generation
/// (frames inserted between the game's own). Intel's and AMD's report this;
/// NVIDIA's frame generation doesn't, so it isn't seen here.
pub const FRAME_TYPES: [&str; 3] = ["Application", "Intel XeSS-FG", "AMD AFMF"];

/// A closed list: an unknown name is left out, not guessed.
fn frame_type_index(s: &str) -> Option<u8> {
    FRAME_TYPES.iter().position(|t| *t == s.trim()).map(|i| i as u8)
}

/// None when PresentMon doesn't know the mode, so it doesn't inflate "Other".
fn mode_index(s: &str) -> Option<u8> {
    let s = s.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("NA") || s.eq_ignore_ascii_case("Unknown") {
        return None;
    }
    Some(PRESENT_MODES[..PRESENT_MODES.len() - 1].iter().position(|m| *m == s).unwrap_or(PRESENT_MODES.len() - 1) as u8)
}

struct Cols {
    pid: usize,
    swap: usize,
    ms: usize,
    n: usize,
    gpu_busy: Option<usize>,
    gpu_wait: Option<usize>,
    cpu_wait: Option<usize>,
    shown: Option<usize>,
    until_shown: Option<usize>,
    mode: Option<usize>,
    latency: Option<usize>,
    anim_error: Option<usize>,
    frame_type: Option<usize>,
}

/// A frame counts as limited by the graphics card when the card was busy for
/// at least this share of the frame. A first guess: not yet checked against
/// real games (see docs/CURRENT.md, G0).
pub const GPU_LIMIT_SHARE: f32 = 0.9;
/// A frame where the card sat idle for at least this share counts as "the
/// card waited on the game"; one where the game spent at least this share
/// inside Present counts as "held back". First guesses, like GPU_LIMIT_SHARE.
pub const GPU_IDLE_SHARE: f32 = 0.25;
pub const HELD_SHARE: f32 = 0.25;

/// What one frame's time went to, by the same rules as the session shares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameKind {
    /// The graphics card was busy for most of the frame.
    CardBusy,
    /// The card sat idle waiting on the game (its work or its own cap).
    CardWaited,
    /// The game was held back handing the frame over (V-Sync, a cap, a full queue).
    Held,
    /// None of those.
    Unclear,
}

impl FrameKind {
    /// None when PresentMon didn't give the columns to tell.
    fn of(f: &Frame) -> Option<FrameKind> {
        let b = f.gpu_busy?;
        if b >= f.ms * GPU_LIMIT_SHARE {
            return Some(FrameKind::CardBusy);
        }
        let (w, c) = (f.gpu_wait?, f.cpu_wait?);
        Some(if c >= f.ms * HELD_SHARE {
            FrameKind::Held
        } else if w >= f.ms * GPU_IDLE_SHARE {
            FrameKind::CardWaited
        } else {
            FrameKind::Unclear
        })
    }
}

/// Per-second summary of the extra PresentMon columns for the main swap chain.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Presented {
    /// Frames with a graphics-card busy time.
    pub gpu_known: u32,
    /// ... of which the card was busy for most of the frame.
    pub gpu_limited: u32,
    /// Frames with the card's busy and idle times and the game's time in Present.
    pub split_known: u32,
    /// ... of which the card sat idle waiting on the game (its work or its own cap).
    pub card_waited: u32,
    /// ... of which the game was held back handing the frame over.
    pub held: u32,
    /// Frames known to be displayed or not.
    pub shown_known: u32,
    pub dropped: u32,
    pub modes: [u32; PRESENT_MODES.len()],
    /// Time each displayed frame stayed on screen, in 1/100 ms.
    pub shown: Vec<u16>,
    /// Frames by FRAME_TYPES.
    pub types: [u32; FRAME_TYPES.len()],
    /// Per-frame latency and animation error, in 1/100 ms.
    pub latency: Vec<u16>,
    pub anim_error: Vec<u16>,
    /// The slowest frame (ms) and what its time went to, when known.
    pub slowest: Option<(f32, Option<FrameKind>)>,
}

/// Milliseconds to the stored 1/100 ms, or None past what's stored.
fn store(ms: f32) -> Option<u16> {
    (ms <= MAX_FRAME_MS).then(|| (ms * UNIT).round().clamp(0.0, u16::MAX as f32) as u16)
}

impl Presented {
    fn add(&mut self, f: &Frame) {
        if let Some(b) = f.gpu_busy {
            self.gpu_known += 1;
            if b >= f.ms * GPU_LIMIT_SHARE {
                self.gpu_limited += 1;
            }
        }
        // Frames where the card was busy most of the frame are counted above, not here.
        let kind = FrameKind::of(f);
        if f.gpu_wait.is_some() && f.cpu_wait.is_some() && f.gpu_busy.is_some() {
            self.split_known += 1;
            match kind {
                Some(FrameKind::Held) => self.held += 1,
                Some(FrameKind::CardWaited) => self.card_waited += 1,
                _ => {}
            }
        }
        if self.slowest.is_none_or(|(ms, _)| f.ms > ms) {
            self.slowest = Some((f.ms, kind));
        }
        if let Some(d) = f.displayed {
            self.shown_known += 1;
            if !d {
                self.dropped += 1;
            }
        }
        if let Some(m) = f.mode {
            self.modes[m as usize] += 1;
        }
        if let Some(s) = f.shown_ms.filter(|s| *s <= MAX_FRAME_MS) {
            self.shown.push((s * UNIT).round().clamp(1.0, u16::MAX as f32) as u16);
        }
        if let Some(t) = f.frame_type {
            self.types[t as usize] += 1;
        }
        self.latency.extend(f.latency.and_then(store));
        self.anim_error.extend(f.anim_error.and_then(store));
    }

    pub fn merge(&mut self, o: &Presented) {
        self.gpu_known += o.gpu_known;
        self.gpu_limited += o.gpu_limited;
        self.split_known += o.split_known;
        self.card_waited += o.card_waited;
        self.held += o.held;
        self.shown_known += o.shown_known;
        self.dropped += o.dropped;
        for (a, b) in self.modes.iter_mut().zip(o.modes) {
            *a += b;
        }
        self.shown.extend_from_slice(&o.shown);
        for (a, b) in self.types.iter_mut().zip(o.types) {
            *a += b;
        }
        self.latency.extend_from_slice(&o.latency);
        self.anim_error.extend_from_slice(&o.anim_error);
        if let Some((ms, k)) = o.slowest {
            if self.slowest.is_none_or(|(m, _)| ms > m) {
                self.slowest = Some((ms, k));
            }
        }
    }
}

/// Session summary of how frames were presented. Measured, not judged: the
/// verdict doesn't use it yet.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Presentation {
    /// Share of frames (0-1) where the graphics card was busy for most of the frame.
    pub gpu_limited_share: Option<f32>,
    /// Shares of frames (0-1) where the card sat idle waiting on the game (the
    /// game's work or its own frame cap: the timing can't tell which), and
    /// where the game was held back handing the frame over (V-Sync, a cap or
    /// a full queue). Display only.
    pub card_waited_share: Option<f32>,
    pub held_share: Option<f32>,
    /// Share of frames (0-1) that never reached the screen.
    pub dropped_share: Option<f32>,
    /// Most common present mode and its share of frames.
    pub present_mode: Option<String>,
    pub present_mode_share: Option<f32>,
    /// Frames that reached the screen, per second, and the slowest 1%.
    pub shown_fps: Option<f32>,
    pub shown_low1_fps: Option<f32>,
    /// Median change in on-screen time between neighbouring frames (ms).
    /// Low means even pacing.
    pub pacing_ms: Option<f32>,
    /// Input-to-screen latency (ms) from the game's own markers: typical
    /// and the slowest 5%. Only for games that send them.
    pub latency_ms: Option<f32>,
    pub latency_p95_ms: Option<f32>,
    /// How far the motion shown was from the game's clock (ms): typical and
    /// the worst 5%. Low means smooth motion.
    pub anim_error_ms: Option<f32>,
    pub anim_error_p95_ms: Option<f32>,
    /// Frame generation seen this session (its FRAME_TYPES name) and the
    /// share of frames it made. FPS then counts frames the game didn't draw.
    pub frame_gen: Option<String>,
    pub frame_gen_share: Option<f32>,
}

pub fn presentation(p: &Presented) -> Option<Presentation> {
    let share = |a: u32, n: u32| (n >= MIN_FRAMES as u32).then(|| a as f32 / n as f32);
    let total_modes: u32 = p.modes.iter().sum();
    let (mi, mc) = p.modes.iter().enumerate().max_by_key(|(_, c)| **c).map(|(i, c)| (i, *c)).unwrap_or((0, 0));
    let shown = (p.shown.len() >= MIN_FRAMES).then_some(&p.shown);
    // Typical and slowest-5% value of a per-frame measure.
    let spread = |v: &[u16]| {
        (v.len() >= MIN_FRAMES).then(|| {
            let mut s = v.to_vec();
            s.sort_unstable();
            (pctl(&s, 0.5), pctl(&s, 0.95))
        })
    };
    let (latency, anim) = (spread(&p.latency), spread(&p.anim_error));
    let typed: u32 = p.types.iter().sum();
    let (gi, gc) = p.types.iter().enumerate().skip(1).max_by_key(|(_, c)| **c).map(|(i, c)| (i, *c)).unwrap_or((0, 0));
    // Enough generated frames, and a real share of them (not a few strays).
    let frame_gen = (gc >= MIN_FRAMES as u32 && gc as f32 >= typed as f32 * 0.02).then_some(gi);
    let out = Presentation {
        gpu_limited_share: share(p.gpu_limited, p.gpu_known),
        card_waited_share: share(p.card_waited, p.split_known),
        held_share: share(p.held, p.split_known),
        // Every frame "dropped" means display tracking didn't work, not a real result.
        dropped_share: share(p.dropped, p.shown_known).filter(|_| p.dropped < p.shown_known),
        present_mode: (total_modes >= MIN_FRAMES as u32).then(|| PRESENT_MODES[mi].to_string()),
        present_mode_share: share(mc, total_modes),
        shown_fps: shown.map(|s| 1000.0 * s.len() as f32 / (s.iter().map(|&x| x as f32).sum::<f32>() / UNIT)),
        shown_low1_fps: shown.map(|s| {
            let mut v = s.to_vec();
            v.sort_unstable();
            1000.0 / pctl(&v, 0.99)
        }),
        pacing_ms: shown.map(|s| {
            let mut d: Vec<u16> = s.windows(2).map(|w| w[0].abs_diff(w[1])).collect();
            d.sort_unstable();
            d[d.len() / 2] as f32 / UNIT
        }),
        latency_ms: latency.map(|l| l.0),
        latency_p95_ms: latency.map(|l| l.1),
        anim_error_ms: anim.map(|a| a.0),
        anim_error_p95_ms: anim.map(|a| a.1),
        frame_gen: frame_gen.map(|i| FRAME_TYPES[i].to_string()),
        frame_gen_share: frame_gen.map(|_| gc as f32 / typed as f32),
    };
    (out != Presentation::default()).then_some(out)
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
                (Some(pid), Some(swap), Some(ms)) => Some(Cols {
                    pid,
                    swap,
                    ms,
                    n: f.len(),
                    gpu_busy: at("MsGPUBusy"),
                    gpu_wait: at("MsGPUWait"),
                    cpu_wait: at("MsCPUWait"),
                    shown: at("MsBetweenDisplayChange"),
                    until_shown: at("MsUntilDisplayed"),
                    mode: at("PresentMode"),
                    latency: at("MsPCLatency"),
                    anim_error: at("MsAnimationError"),
                    frame_type: at("FrameType"),
                }),
                _ => None,
            };
            return None;
        }
        let c = self.cols.as_ref()?;
        if f.len() < c.n {
            return None;
        }
        let ms: f32 = f[c.ms].trim().parse().ok().filter(|m: &f32| m.is_finite() && *m > 0.0)?;
        // Optional columns: a missing or "NA" value never drops the frame.
        let num = |i: Option<usize>| i.and_then(|i| f[i].trim().parse::<f32>().ok()).filter(|v| v.is_finite() && *v >= 0.0);
        let until = c.until_shown.map(|i| f[i].trim());
        // PresentMon writes "NA" for the display columns of a frame that was never shown.
        let displayed = until.map(|u| u.parse::<f32>().is_ok());
        Some(Frame {
            pid: f[c.pid].trim().parse().ok()?,
            swap: f[c.swap].trim().to_string(),
            ms,
            gpu_busy: num(c.gpu_busy),
            gpu_wait: num(c.gpu_wait),
            cpu_wait: num(c.cpu_wait),
            shown_ms: num(c.shown).filter(|v| *v > 0.0 && displayed != Some(false)),
            displayed,
            mode: c.mode.and_then(|i| mode_index(f[i])),
            latency: num(c.latency).filter(|v| *v > 0.0),
            // Signed: early and late both count.
            anim_error: c.anim_error.and_then(|i| f[i].trim().parse::<f32>().ok()).filter(|v| v.is_finite()).map(f32::abs),
            frame_type: c.frame_type.and_then(|i| frame_type_index(f[i])),
        })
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
    /// Extra PresentMon columns for the frames the last `drain` returned.
    pub presented: Presented,
    fold: Fold,
}

/// A present this soon after a normal-length one is a second present of the
/// same frame, not a new frame. World of Warcraft (DX12) presents twice per
/// frame, ~0.25 ms apart; counting both doubled its FPS (checked 2026-11-30).
const EXTRA_PRESENT_MS: f32 = 1.0;
/// ... and at most a quarter of the frame before it (WoW: ~0.25 after ~16 ms).
const EXTRA_PRESENT_RATIO: f32 = 4.0;

fn add_opt(a: Option<f32>, b: Option<f32>) -> Option<f32> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a + b),
        (a, b) => a.or(b),
    }
}

/// Folds extra presents into the next frame, across `drain` calls, so frame
/// counts match frames drawn and the total time is kept. Back-to-back short
/// presents (a game really above 1000 FPS) all still count.
#[derive(Default)]
struct Fold {
    chain: Option<(u32, String)>,
    prev_ms: f32,
    carry: Option<Frame>,
}

impl Fold {
    fn frames(&mut self, frames: Vec<Frame>) -> Vec<Frame> {
        let mut out = Vec::with_capacity(frames.len());
        for mut f in frames {
            let raw_ms = f.ms;
            // Tiny next to the frame before it too, so a fast game whose frame
            // times jitter around 1 ms (0.7, 1.5, 0.7, ...) keeps every frame.
            if raw_ms < EXTRA_PRESENT_MS && raw_ms * EXTRA_PRESENT_RATIO < self.prev_ms && self.carry.is_none() {
                self.prev_ms = raw_ms;
                self.carry = Some(f);
                continue;
            }
            if let Some(c) = self.carry.take() {
                f.ms += c.ms;
                f.gpu_busy = add_opt(f.gpu_busy, c.gpu_busy);
                f.gpu_wait = add_opt(f.gpu_wait, c.gpu_wait);
                f.cpu_wait = add_opt(f.cpu_wait, c.cpu_wait);
                // The frame's content stayed on screen for both presents.
                f.shown_ms = add_opt(f.shown_ms, c.shown_ms);
                f.displayed = match (f.displayed, c.displayed) {
                    (Some(a), Some(b)) => Some(a || b),
                    (a, b) => a.or(b),
                };
                // Latency and animation error are the real frame's (`f`).
                f.frame_type = f.frame_type.or(c.frame_type);
            }
            self.prev_ms = raw_ms;
            out.push(f);
        }
        out
    }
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
            presented: Presented::default(),
            fold: Fold::default(),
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
                // Keyboard and mouse stay untracked (privacy): latency comes
                // only from games that send their own markers.
                "--no_track_input",
                "--track_frame_type",
                "--track_pc_latency",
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

    /// The process drawing the game's main window, once frames arrive.
    pub fn main_pid(&self) -> Option<u32> {
        self.fold.chain.as_ref().map(|c| c.0)
    }

    /// Frame times (in 1/100 ms) the game drew since the last call. Only the
    /// game's busiest swap chain (its main window) counts.
    pub fn drain(&mut self, pids: &HashSet<u32>) -> Vec<u16> {
        self.presented = Presented::default();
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
        if self.fold.chain.as_ref() != Some(&main) {
            self.fold = Fold { chain: Some(main.clone()), ..Fold::default() };
        }
        let main_frames: Vec<Frame> = mine.into_iter().filter(|f| f.pid == main.0 && f.swap == main.1).collect();
        let mut pres = Presented::default();
        let out: Vec<u16> = self
            .fold
            .frames(main_frames)
            .into_iter()
            .filter(|f| f.ms <= MAX_FRAME_MS)
            .inspect(|f| pres.add(f))
            .map(|f| (f.ms * UNIT).round().clamp(1.0, u16::MAX as f32) as u16)
            .collect();
        self.presented = pres;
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
    /// Frames of 50 ms or more, a minute. A fixed threshold, so a frame cap
    /// or a higher typical frame time doesn't change what counts. None in
    /// reports from before `FRAMES_VERSION` 3.
    #[serde(default)]
    pub over50_per_min: Option<f32>,
    /// Frames of 100 ms or more, a minute (clearly visible hitches).
    #[serde(default)]
    pub over100_per_min: Option<f32>,
}

/// A stutter: a frame at least 2.5x the recent typical frame and at least
/// 20 ms (so 300 FPS hiccups don't count).
const STUTTER_X: f32 = 2.5;
/// Fixed hitch thresholds (frames this long or longer).
pub const HITCH_MS: f32 = 50.0;
const BIG_HITCH_MS: f32 = 100.0;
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
    let per_min = |ms: f32| {
        let n = frames.iter().filter(|&&f| f as f32 / UNIT >= ms).count() as f32;
        if minutes > 0.0 { n / minutes } else { 0.0 }
    };
    Some(FrameStats {
        avg_fps: (frames.len() as f64 / total_ms * 1000.0) as f32,
        low1_fps: 1000.0 / pctl(&sorted, 0.99),
        low01_fps: 1000.0 / pctl(&sorted, 0.999),
        median_ms: pctl(&sorted, 0.5),
        stutters,
        stutters_per_min: if minutes > 0.0 { stutters as f32 / minutes } else { 0.0 },
        frames: frames.len() as u32,
        over50_per_min: Some(per_min(HITCH_MS)),
        over100_per_min: Some(per_min(BIG_HITCH_MS)),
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

    /// Optional columns from real output: GPU busy, display change, dropped
    /// frames ("NA") and present mode. A dropped frame is still a frame.
    #[test]
    fn reads_extra_columns_from_real_output() {
        let frames = parse_all(SAMPLE.as_bytes(), 4096);
        let first = &frames[0];
        assert_eq!(first.pid, 1268);
        assert_eq!(first.gpu_busy, Some(1.0752));
        assert_eq!((first.gpu_wait, first.cpu_wait), (Some(14.4392), Some(0.0893)));
        assert_eq!(first.shown_ms, Some(16.6373));
        assert_eq!(first.displayed, Some(true));
        assert_eq!(first.mode, Some(2)); // Hardware: Legacy Flip
        let dropped: Vec<&Frame> = frames.iter().filter(|f| f.displayed == Some(false)).collect();
        assert_eq!(dropped.len(), 5);
        assert!(dropped.iter().all(|f| f.shown_ms.is_none() && f.ms > 0.0));
        assert_eq!(frames.iter().filter(|f| f.mode == Some(0)).count(), 17); // Independent Flip
        assert_eq!(frames.iter().filter(|f| f.mode == Some(5)).count(), 18); // Copy with GPU GDI
        // Without the optional columns, frames still parse.
        let mut p = Parser::default();
        p.line("Application,ProcessID,SwapChainAddress,MsBetweenPresents");
        let f = p.line("a.exe,1,0x1,10").unwrap();
        assert_eq!((f.gpu_busy, f.displayed, f.mode), (None, None, None));
        assert_eq!((f.gpu_wait, f.cpu_wait), (None, None));
    }

    /// The slowest frame keeps its own kind; one without the columns has none.
    #[test]
    fn slowest_frame_and_its_kind() {
        let mut p = Presented::default();
        p.add(&Frame { ms: 8.0, gpu_busy: Some(7.9), gpu_wait: Some(0.0), cpu_wait: Some(0.0), ..Default::default() });
        p.add(&Frame { ms: 90.0, gpu_busy: Some(5.0), gpu_wait: Some(80.0), cpu_wait: Some(1.0), ..Default::default() });
        p.add(&Frame { ms: 30.0, gpu_busy: Some(5.0), gpu_wait: Some(1.0), cpu_wait: Some(20.0), ..Default::default() });
        assert_eq!(p.slowest, Some((90.0, Some(FrameKind::CardWaited))));
        let mut q = Presented::default();
        q.add(&Frame { ms: 120.0, ..Default::default() });
        q.add(&Frame { ms: 40.0, gpu_busy: Some(5.0), gpu_wait: Some(1.0), cpu_wait: Some(30.0), ..Default::default() });
        assert_eq!(q.slowest, Some((120.0, None)));
        let mut m = q.clone();
        m.merge(&p);
        assert_eq!(m.slowest, Some((120.0, None)), "merge keeps the slower");
        p.merge(&q);
        assert_eq!(p.slowest, Some((120.0, None)));
        assert_eq!(FrameKind::of(&Frame { ms: 30.0, gpu_busy: Some(5.0), gpu_wait: Some(1.0), cpu_wait: Some(20.0), ..Default::default() }), Some(FrameKind::Held));
        assert_eq!(FrameKind::of(&Frame { ms: 30.0, gpu_busy: Some(15.0), gpu_wait: Some(1.0), cpu_wait: Some(2.0), ..Default::default() }), Some(FrameKind::Unclear));
    }

    /// Each 10 ms frame lands in one bucket at most: card busy most of the
    /// frame (counted as GPU-limited, even when also held back), card idle
    /// waiting on the game, or game held back in Present.
    #[test]
    fn frame_split_shares() {
        let mut p = Presented::default();
        for i in 0..400 {
            let (busy, wait, cpu_wait) = match i % 4 {
                0 => (9.5, 0.3, 3.0), // card busy most of the frame
                1 => (3.0, 6.5, 0.2), // card waited on the game
                2 => (3.0, 6.5, 4.0), // held back in Present
                _ => (6.0, 1.0, 0.5), // neither
            };
            p.add(&Frame { ms: 10.0, gpu_busy: Some(busy), gpu_wait: Some(wait), cpu_wait: Some(cpu_wait), ..Default::default() });
        }
        // Frames missing a column don't count either way.
        for _ in 0..100 {
            p.add(&Frame { ms: 10.0, gpu_busy: Some(3.0), gpu_wait: None, cpu_wait: Some(0.1), ..Default::default() });
        }
        let s = presentation(&p).unwrap();
        assert_eq!((s.card_waited_share, s.held_share), (Some(0.25), Some(0.25)));
        // All 10 ms: the first frame seen stays the slowest.
        assert_eq!(p.slowest, Some((10.0, Some(FrameKind::CardBusy))));
        // Too few frames with all three columns: no shares.
        let mut few = Presented::default();
        for _ in 0..400 {
            few.add(&Frame { ms: 10.0, gpu_busy: Some(3.0), ..Default::default() });
        }
        let s = presentation(&few).unwrap();
        assert_eq!((s.card_waited_share, s.held_share), (None, None));
    }

    #[test]
    fn presentation_summary() {
        let mut p = Presented::default();
        for i in 0..400 {
            // 10 ms frames; the card is busy 9.5 ms on 3 of 4; every 100th is dropped.
            let f = Frame {
                ms: 10.0,
                gpu_busy: Some(if i % 4 == 0 { 5.0 } else { 9.5 }),
                displayed: Some(i % 100 != 0),
                shown_ms: (i % 100 != 0).then_some(if i % 2 == 0 { 9.0 } else { 11.0 }),
                mode: Some(0),
                ..Default::default()
            };
            p.add(&f);
        }
        let s = presentation(&p).unwrap();
        assert_eq!(s.gpu_limited_share, Some(0.75));
        assert_eq!(s.dropped_share, Some(0.01));
        assert_eq!(s.present_mode.as_deref(), Some("Hardware: Independent Flip"));
        assert_eq!(s.present_mode_share, Some(1.0));
        assert!((s.shown_fps.unwrap() - 100.0).abs() < 0.5);
        assert_eq!(s.pacing_ms, Some(2.0));
        // Too few frames: nothing to say.
        assert!(presentation(&Presented::default()).is_none());
        // Everything "dropped" means display tracking failed: no dropped share.
        let mut all = Presented::default();
        for _ in 0..400 {
            all.add(&Frame { ms: 10.0, displayed: Some(false), ..Default::default() });
        }
        assert_eq!(presentation(&all).and_then(|s| s.dropped_share), None);
    }

    #[test]
    fn latency_motion_and_frame_generation() {
        let mut p = Presented::default();
        for i in 0..800 {
            p.add(&Frame {
                ms: 10.0,
                latency: Some(if i % 10 == 0 { 40.0 } else { 20.0 }),
                anim_error: Some(if i % 4 == 0 { 1.5 } else { 0.5 }),
                // Every other frame generated by AMD's driver.
                frame_type: Some(if i % 2 == 0 { 0 } else { 2 }),
                ..Default::default()
            });
        }
        let s = presentation(&p).unwrap();
        assert_eq!(s.latency_ms, Some(20.0));
        assert_eq!(s.latency_p95_ms, Some(40.0));
        assert_eq!(s.anim_error_ms, Some(0.5));
        assert_eq!(s.anim_error_p95_ms, Some(1.5));
        assert_eq!(s.frame_gen.as_deref(), Some("AMD AFMF"));
        assert_eq!(s.frame_gen_share, Some(0.5));
        // Only the game's own frames: no frame generation, no latency.
        let mut own = Presented::default();
        for _ in 0..400 {
            own.add(&Frame { ms: 10.0, mode: Some(0), frame_type: Some(0), ..Default::default() });
        }
        let s = presentation(&own).unwrap();
        assert_eq!((s.frame_gen, s.frame_gen_share, s.latency_ms), (None, None, None));
        // A few hundred stray generated frames in a long session aren't frame generation.
        let mut long = Presented::default();
        for i in 0..40_000 {
            long.add(&Frame { ms: 10.0, mode: Some(0), frame_type: Some(if i % 100 == 0 { 2 } else { 0 }), ..Default::default() });
        }
        assert_eq!(presentation(&long).unwrap().frame_gen, None);
        // Merging adds the counts and samples up.
        let mut both = p.clone();
        both.merge(&own);
        assert_eq!(both.types, [800, 0, 400]);
        assert_eq!(both.latency.len(), 800);
    }

    #[test]
    fn reads_latency_motion_and_frame_type_columns() {
        let mut p = Parser::default();
        assert!(p.line("Application,ProcessID,SwapChainAddress,PresentMode,FrameType,MsBetweenPresents,MsUntilDisplayed,MsPCLatency,MsAnimationError").is_none());
        let f = p.line("a.exe,7,0x1,Hardware: Independent Flip,Intel XeSS-FG,8.0,5.0,31.5,-2.25").unwrap();
        assert_eq!((f.latency, f.anim_error, f.frame_type), (Some(31.5), Some(2.25), Some(1)));
        // NA, zero latency and an unknown frame type are left out, not guessed.
        let f = p.line("a.exe,7,0x1,Hardware: Independent Flip,Unknown,8.0,5.0,0,NA").unwrap();
        assert_eq!((f.latency, f.anim_error, f.frame_type), (None, None, None));
        let f = p.line("a.exe,7,0x1,Hardware: Independent Flip,SomethingNew,8.0,5.0,NA,0").unwrap();
        assert_eq!((f.latency, f.anim_error, f.frame_type), (None, Some(0.0), None));
    }

    #[test]
    fn folded_frame_keeps_its_own_latency() {
        let mut fold = Fold::default();
        let mut extra = fr(0.25, 0.1, 8.0);
        extra.latency = Some(99.0);
        extra.frame_type = Some(0);
        let mut real = fr(16.0, 15.0, 8.0);
        real.latency = Some(30.0);
        let got = fold.frames(vec![fr(16.0, 15.0, 8.0), extra, real]);
        assert_eq!(got.len(), 2);
        assert_eq!((got[1].latency, got[1].frame_type), (Some(30.0), Some(0)));
    }

    #[test]
    fn parses_utf8_too() {
        assert_eq!(parse_all(SAMPLE.as_bytes(), 5).len(), 80);
    }

    #[test]
    fn columns_found_by_name_and_na_skipped() {
        let mut p = Parser::default();
        assert!(p.line("Application,SwapChainAddress,Junk,MsBetweenPresents,ProcessID").is_none());
        assert_eq!(p.line("a.exe,0x1,x,16.5,42"), Some(Frame { pid: 42, swap: "0x1".into(), ms: 16.5, ..Default::default() }));
        assert!(p.line("a.exe,0x1,x,NA,42").is_none());
        assert!(p.line("a.exe,0x1").is_none());
    }

    #[test]
    fn no_header_no_frames() {
        assert!(Parser::default().line("a.exe,1,0x1,16.0").is_none());
    }

    #[test]
    fn drain_keeps_the_main_swap_chain() {
        let mut tap = FrameTap { child: None, shared: Arc::default(), exe: PathBuf::new(), state: TapState::Running, chains: HashMap::new(), got_frames: false, presented: Presented::default(), fold: Fold::default() };
        {
            let mut s = tap.shared.lock().unwrap();
            for _ in 0..10 {
                s.frames.push(Frame { pid: 5, swap: "main".into(), ms: 10.0, ..Default::default() });
            }
            s.frames.push(Frame { pid: 5, swap: "overlay".into(), ms: 50.0, ..Default::default() });
            s.frames.push(Frame { pid: 9, swap: "other".into(), ms: 10.0, ..Default::default() });
            s.frames.push(Frame { pid: 5, swap: "main".into(), ms: 5000.0, ..Default::default() });
        }
        let got = tap.drain(&HashSet::from([5]));
        assert_eq!(got, vec![1000; 10]);
        assert!(tap.got_frames);
        // Only the main chain's frames feed the extra summary.
        assert_eq!(tap.presented.modes.iter().sum::<u32>(), 0);
        assert!(tap.drain(&HashSet::from([5])).is_empty());
        assert_eq!(tap.presented, Presented::default());
    }

    fn fr(ms: f32, gpu: f32, shown: f32) -> Frame {
        Frame { pid: 5, swap: "main".into(), ms, gpu_busy: Some(gpu), shown_ms: Some(shown), displayed: Some(true), ..Default::default() }
    }

    /// World of Warcraft's pattern from a real capture: a ~16 ms frame, then
    /// a near-empty present 0.25 ms later, both shown. One frame, not two.
    #[test]
    fn double_presents_count_as_one_frame() {
        let mut fold = Fold::default();
        let mut raw = vec![fr(16.0, 15.0, 8.0)];
        for _ in 0..3 {
            raw.push(fr(0.25, 0.1, 8.4));
            raw.push(fr(16.5, 15.5, 8.1));
        }
        let got = fold.frames(raw);
        assert_eq!(got.len(), 4);
        assert_eq!(got[0].ms, 16.0);
        assert!(got[1..].iter().all(|f| (f.ms - 16.75).abs() < 1e-4 && (f.gpu_busy.unwrap() - 15.6).abs() < 1e-4 && (f.shown_ms.unwrap() - 16.5).abs() < 1e-4));
        // An extra present at the end of one batch joins the first frame of the next.
        assert!(fold.frames(vec![fr(0.3, 0.1, 8.0)]).is_empty());
        let next = fold.frames(vec![fr(16.0, 15.0, 8.0)]);
        assert_eq!(next.len(), 1);
        assert!((next[0].ms - 16.3).abs() < 1e-4);
    }

    /// WoW's extra present adds its wait times to the real frame, like its time.
    #[test]
    fn folded_frame_sums_wait_times() {
        let mut fold = Fold::default();
        let a = Frame { gpu_wait: Some(1.0), cpu_wait: Some(0.5), ..fr(16.0, 15.0, 8.0) };
        let b = Frame { gpu_wait: Some(0.2), cpu_wait: Some(0.1), ..fr(0.25, 0.1, 8.4) };
        let c = Frame { gpu_wait: Some(1.5), cpu_wait: Some(3.0), ..fr(16.5, 15.5, 8.1) };
        let got = fold.frames(vec![a, b, c]);
        assert_eq!(got.len(), 2);
        assert!((got[1].gpu_wait.unwrap() - 1.7).abs() < 1e-4 && (got[1].cpu_wait.unwrap() - 3.1).abs() < 1e-4, "{:?}", got[1]);
    }

    /// A game really above 1000 FPS keeps every frame (only the first short one
    /// after a normal frame is folded).
    #[test]
    fn very_fast_frames_still_count() {
        let mut fold = Fold::default();
        let mut raw = vec![fr(5.0, 4.0, 5.0)];
        raw.extend((0..100).map(|_| fr(0.6, 0.5, 0.6)));
        let got = fold.frames(raw);
        assert_eq!(got.len(), 100);
        let total: f32 = got.iter().map(|f| f.ms).sum();
        assert!((total - 65.0).abs() < 1e-3, "{total}");
        // ~900 FPS with frame times jittering around 1 ms: nothing is folded.
        let mut fold = Fold::default();
        let jitter: Vec<Frame> = (0..200).map(|i| fr(if i % 2 == 0 { 1.5 } else { 0.7 }, 0.5, 1.0)).collect();
        assert_eq!(fold.frames(jitter).len(), 200);
    }

    #[test]
    fn drain_folds_wow_double_presents() {
        let mut tap = FrameTap { child: None, shared: Arc::default(), exe: PathBuf::new(), state: TapState::Running, chains: HashMap::new(), got_frames: false, presented: Presented::default(), fold: Fold::default() };
        {
            let mut s = tap.shared.lock().unwrap();
            for _ in 0..50 {
                s.frames.push(fr(5.3, 5.0, 2.8));
                s.frames.push(fr(0.25, 0.1, 2.75));
            }
        }
        let got = tap.drain(&HashSet::from([5]));
        assert_eq!(got.len(), 50);
        let fps = fps_of(&got).unwrap();
        assert!((fps - 1000.0 / 5.55).abs() < 2.0, "{fps}");
        assert_eq!(tap.presented.shown.len(), 50);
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
    fn hitch_rates_use_fixed_thresholds() {
        // About a minute of 10 ms frames with three 60 ms frames and one 120 ms.
        let mut frames = vec![1000u16; 6000];
        for i in [100, 200, 300] {
            frames[i] = 6000;
        }
        frames[400] = 12000;
        let s = frame_stats(&frames, 0).unwrap();
        let minutes = (5996.0 * 10.0 + 180.0 + 120.0) / 60_000.0;
        assert!((s.over50_per_min.unwrap() - 4.0 / minutes).abs() < 1e-3, "{s:?}");
        assert!((s.over100_per_min.unwrap() - 1.0 / minutes).abs() < 1e-3, "{s:?}");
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
