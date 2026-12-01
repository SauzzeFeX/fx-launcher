//! In-game bottleneck check: samples CPU and graphics-card load while a game
//! runs and explains, in plain language, which one is holding it back.
//!
//! It only reads system-wide counters (see `sys`); nothing is injected into
//! or changed in the game, and playtime tracking / boost reverts are untouched.

pub mod apps;
pub mod blackbox;
pub mod frames;
pub mod schema;
pub mod sight;
pub mod sys;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::models::{now_unix, Item};
use crate::process_manager::{self, Watch};
use crate::{win, AppState};

const TICK: Duration = Duration::from_secs(1);
/// Loading screens and shader compiles at the start aren't gameplay.
const WARMUP_S: f32 = 20.0;
const MIN_MEASURED: usize = 120;
/// Below this many in-front samples, background samples are used instead.
const MIN_FRONT: usize = 60;
const MAX_SESSION: Duration = Duration::from_secs(4 * 3600);
const APPEAR_TIMEOUT: Duration = Duration::from_secs(180);
/// Covers a launcher handing over to the real game exe.
const GONE_AFTER: Duration = Duration::from_secs(8);
const PID_REFRESH: Duration = Duration::from_secs(3);
const COUNTER_REOPEN: Duration = Duration::from_secs(15);
const LIVE_EVERY: Duration = Duration::from_secs(2);
const CHECKPOINT_EVERY: Duration = Duration::from_secs(60);
const AFK_MS: u64 = 60_000;
/// How often FX rechecks whether internet traffic goes over Wi-Fi.
const WIFI_REFRESH: Duration = Duration::from_secs(30);
const KEEP_REPORTS: usize = 30;
const TIMELINE_POINTS: usize = 240;
/// Background programs at or above this share of the whole PC get named.
const BG_THRESHOLD: f64 = 5.0;

// ---------- analysis (pure, unit-tested) ----------

#[derive(Debug, Clone, Default)]
pub struct Sample {
    /// Seconds since the game's process appeared.
    pub t: f32,
    pub in_front: bool,
    /// No keyboard, mouse or controller input for a minute.
    pub idle: bool,
    /// The game is drawing frames (its own graphics work is above ~1%).
    pub rendering: bool,
    /// Load of the graphics card the game runs on, 0-100.
    pub gpu: Option<f32>,
    /// Busiest game thread, % of one processor core.
    pub thread: Option<f32>,
    /// Whole-processor load, 0-100.
    pub cpu: Option<f32>,
    pub vram: Option<f32>,
    pub ram: Option<f32>,
    /// How busy the game's drive was, 0-100.
    pub disk: Option<f32>,
    /// How far the processor was held below its rated speed, 0-100.
    pub perf_limit: Option<f32>,
    /// Processor time in driver deferred procedure calls, 0-100.
    pub dpc: Option<f32>,
    /// Pages read from disk per second (hard page faults).
    pub hard_faults: Option<f32>,
    /// Shared (system) memory used by the game's graphics card, MB.
    pub shared_vram: Option<f32>,
    pub battery: bool,
    /// Frame times this second, in 1/100 ms (empty without frame timing).
    pub frames: Vec<u16>,
    /// Extra PresentMon columns for those frames.
    pub pres: frames::Presented,
    /// Busiest background program this second and its % of the whole PC.
    pub top_bg: Option<(String, f32)>,
    /// Wi-Fi readings, when internet traffic went over Wi-Fi.
    pub wifi: Option<crate::wifi::Second>,
    /// The game's own connections (netlane). None when the lane is off.
    pub net: Option<crate::netlane::Second>,
    /// The Wi-Fi scan hold was on this second (read back by `wifihold`).
    pub scan_hold: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Gpu,
    Cpu,
    Capped,
    Balanced,
    Unknown,
}

pub fn classify(s: &Sample) -> Class {
    let cpu_busy = s.thread.is_some_and(|t| t >= 85.0) || s.cpu.is_some_and(|c| c >= 90.0);
    match s.gpu {
        None if cpu_busy => Class::Cpu,
        None => Class::Unknown,
        Some(g) if g >= 90.0 => Class::Gpu,
        Some(g) if g < 85.0 && cpu_busy => Class::Cpu,
        // Without per-thread data a single maxed thread is invisible, so a
        // low GPU load can't be called a frame cap.
        Some(g) if g < 70.0 => {
            if s.thread.is_some() {
                Class::Capped
            } else {
                Class::Unknown
            }
        }
        Some(_) => Class::Balanced,
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Selection {
    pub fallback: bool,
    pub idle_filtered: bool,
    pub skipped_background: usize,
    pub skipped_idle: usize,
}

/// Picks the samples that represent real gameplay.
pub fn select(samples: &[Sample]) -> (Vec<&Sample>, Selection) {
    let base: Vec<&Sample> = samples.iter().filter(|s| s.t >= WARMUP_S && s.rendering).collect();
    let front: Vec<&Sample> = base.iter().copied().filter(|s| s.in_front).collect();
    let active: Vec<&Sample> = front.iter().copied().filter(|s| !s.idle).collect();
    let mut sel = Selection { skipped_background: base.len() - front.len(), ..Default::default() };
    // Only drop idle time when it's the minority: controller players or
    // games that read input in ways Windows doesn't see shouldn't lose
    // their whole session.
    let chosen = if active.len() * 2 >= front.len() {
        sel.idle_filtered = active.len() < front.len();
        sel.skipped_idle = front.len() - active.len();
        active
    } else {
        front
    };
    if chosen.len() < MIN_FRONT && base.len() > chosen.len() {
        // Same idle rule on the fallback: drop idle time only when it's
        // the minority.
        let base_active: Vec<&Sample> = base.iter().copied().filter(|s| !s.idle).collect();
        let fb = Selection {
            fallback: true,
            idle_filtered: base_active.len() * 2 >= base.len() && base_active.len() < base.len(),
            skipped_background: 0,
            skipped_idle: 0,
        };
        if fb.idle_filtered {
            let skipped = base.len() - base_active.len();
            return (base_active, Selection { skipped_idle: skipped, ..fb });
        }
        return (base, fb);
    }
    (chosen, sel)
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Shares {
    pub gpu: f32,
    pub cpu: f32,
    pub capped: f32,
    pub balanced: f32,
    pub unknown: f32,
}

pub fn shares(chosen: &[&Sample]) -> Shares {
    let n = chosen.len().max(1) as f32;
    let mut s = Shares::default();
    for x in chosen {
        match classify(x) {
            Class::Gpu => s.gpu += 1.0,
            Class::Cpu => s.cpu += 1.0,
            Class::Capped => s.capped += 1.0,
            Class::Balanced => s.balanced += 1.0,
            Class::Unknown => s.unknown += 1.0,
        }
    }
    Shares { gpu: s.gpu / n, cpu: s.cpu / n, capped: s.capped / n, balanced: s.balanced / n, unknown: s.unknown / n }
}

/// Counted seconds one kind of moment needs before its frames are summed on
/// their own.
pub const MIN_REGIME_S: usize = 60;

/// Average FPS over the counted seconds of one kind of moment. Shown only:
/// `proof::LikeForLike` uses them to see whether comparing like with like
/// would narrow a game's normal range. Average FPS only: hitch seconds tend
/// to land outside the kinds (low load), so a 1% low per kind would look
/// steadier than it is.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Regime {
    /// "gpu" | "cpu" | "balanced", or "any" for all three together (the fair
    /// whole to compare a kind with). Capped and unknown seconds are left out.
    pub kind: String,
    pub seconds: u32,
    pub avg_fps: f32,
}

/// Groups the counted seconds by what was busiest in them (`classify`).
pub fn regimes(samples: &[Sample], counted: &HashSet<usize>) -> Vec<Regime> {
    let kinds: [(&[Class], &str); 4] = [(&[Class::Gpu], "gpu"), (&[Class::Cpu], "cpu"), (&[Class::Balanced], "balanced"), (&[Class::Gpu, Class::Cpu, Class::Balanced], "any")];
    kinds
        .into_iter()
        .filter_map(|(classes, kind)| {
            let secs: Vec<&Sample> = (0..samples.len()).filter(|i| counted.contains(i)).map(|i| &samples[i]).filter(|s| classes.contains(&classify(s))).collect();
            if secs.len() < MIN_REGIME_S {
                return None;
            }
            let all: Vec<u16> = secs.iter().flat_map(|s| s.frames.iter().copied()).collect();
            let avg_fps = frames::fps_of(&all)?;
            Some(Regime { kind: kind.into(), seconds: secs.len() as u32, avg_fps })
        })
        .collect()
}

/// Returns the verdict and the share of time it covers.
pub fn verdict(sh: &Shares, measured: usize) -> (&'static str, f32) {
    if measured < MIN_MEASURED {
        return ("too_short", 0.0);
    }
    if sh.unknown >= 0.5 {
        return ("unknown", sh.unknown);
    }
    if sh.gpu >= 0.6 {
        return ("gpu", sh.gpu);
    }
    // A CPU limit shows up less often (scenes vary), so it wins earlier.
    if sh.cpu >= 0.4 && sh.cpu > sh.gpu {
        return ("cpu", sh.cpu);
    }
    if sh.capped >= 0.5 {
        return ("capped", sh.capped);
    }
    if sh.gpu >= 0.3 && sh.cpu >= 0.3 {
        return ("mixed", sh.gpu + sh.cpu);
    }
    let best = [("gpu", sh.gpu), ("cpu", sh.cpu), ("capped", sh.capped), ("mixed", sh.balanced)]
        .into_iter()
        .fold(("mixed", 0.0f32), |a, b| if b.1 > a.1 { b } else { a });
    if best.1 >= 0.35 {
        best
    } else {
        ("mixed", sh.balanced)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub t: u32,
    pub gpu: Option<u8>,
    pub thread: Option<u8>,
    pub cpu: Option<u8>,
    pub counted: bool,
    #[serde(default)]
    pub fps: Option<f32>,
    /// Slowest frame in this stretch, ms.
    #[serde(default)]
    pub worst_ms: Option<f32>,
    #[serde(default)]
    pub stutters: u32,
    /// Wi-Fi background scans that finished in this stretch.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub scans: u32,
    /// A wait for game data covered part of this stretch (only when such
    /// waits were rare this session; see `rare_waits`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub wait: bool,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn avg(v: impl Iterator<Item = f32>) -> Option<f32> {
    let (mut sum, mut n) = (0.0f64, 0u32);
    for x in v {
        sum += x as f64;
        n += 1;
    }
    (n > 0).then(|| (sum / n as f64) as f32)
}

/// Averages the whole session into at most `max` points for the chart.
pub fn downsample(samples: &[Sample], counted: &HashSet<usize>, stutters: &[u32], waits: &[Wait], max: usize) -> Vec<Point> {
    if samples.is_empty() || max == 0 {
        return Vec::new();
    }
    let per = samples.len().div_ceil(max);
    samples
        .chunks(per)
        .enumerate()
        .map(|(ci, chunk)| {
            let r = |x: Option<f32>| x.map(|v| v.round().clamp(0.0, 100.0) as u8);
            let n_counted = (0..chunk.len()).filter(|i| counted.contains(&(ci * per + i))).count();
            let all: Vec<u16> = chunk.iter().flat_map(|s| s.frames.iter().copied()).collect();
            Point {
                t: chunk[0].t.max(0.0) as u32,
                gpu: r(avg(chunk.iter().filter_map(|s| s.gpu))),
                thread: r(avg(chunk.iter().filter_map(|s| s.thread))),
                cpu: r(avg(chunk.iter().filter_map(|s| s.cpu))),
                counted: n_counted * 2 >= chunk.len(),
                fps: frames::fps_of(&all).map(|f| f.round()),
                worst_ms: all.iter().max().map(|&w| (w as f32 / frames::UNIT * 10.0).round() / 10.0),
                stutters: stutters.get(ci * per..(ci * per + chunk.len()).min(stutters.len())).map_or(0, |s| s.iter().sum()),
                scans: chunk.iter().filter_map(|s| s.wifi).map(|w| w.scans).sum(),
                wait: chunk.iter().any(|s| in_wait(waits, s.t)),
            }
        })
        .collect()
}

// ---------- report ----------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: String,
    /// Shown above the verdict as "fix this first".
    pub important: bool,
    pub title: String,
    pub detail: String,
    pub steps: Vec<String>,
    pub link: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub cpu_name: String,
    pub gpu_name: Option<String>,
    pub avg_gpu: Option<f32>,
    pub avg_cpu: Option<f32>,
    pub avg_thread: Option<f32>,
    pub peak_vram: Option<f32>,
    pub peak_ram: Option<f32>,
    #[serde(default)]
    pub frames: Option<frames::FrameStats>,
    /// How frames reached the screen (PresentMon). Shown, not yet used by the verdict.
    #[serde(default)]
    pub presentation: Option<frames::Presentation>,
    /// FX's own processor use while measuring, % of the whole PC.
    #[serde(default)]
    pub fx_cpu: Option<f32>,
    /// FX's own peak memory (working set, MB), including its WebView and PresentMon.
    #[serde(default)]
    pub fx_mem_mb: Option<f32>,
    /// Average "% Performance Limit": processor held below rated speed. Shown only.
    #[serde(default)]
    pub avg_perf_limit: Option<f32>,
    /// Average processor time in driver DPCs. Shown only.
    #[serde(default)]
    pub avg_dpc: Option<f32>,
    /// Average pages read from disk per second. Shown only.
    #[serde(default)]
    pub avg_hard_faults: Option<f32>,
    /// Peak shared (system) memory the game's graphics card used, MB. Shown only.
    #[serde(default)]
    pub peak_shared_vram_mb: Option<f32>,
    /// Typical Wi-Fi signal (dBm) while playing over Wi-Fi. Shown only.
    #[serde(default)]
    pub wifi_signal: Option<f32>,
    /// Typical share of Wi-Fi frames resent or lost, %. Shown only.
    #[serde(default)]
    pub wifi_retry: Option<f32>,
    /// Network searches Wi-Fi finished while playing; None when not on Wi-Fi.
    #[serde(default)]
    pub wifi_searches: Option<u32>,
    /// Typical round-trip time of the game's connections, ms. Shown only.
    #[serde(default)]
    pub net_rtt_ms: Option<f32>,
    /// Longest wait between two pieces of data reaching the game, ms. Shown only.
    #[serde(default)]
    pub net_pause_ms: Option<u32>,
    /// Times the game's connections had to resend data. Shown only.
    #[serde(default)]
    pub net_resends: Option<u32>,
    /// W3 shadow record: Wi-Fi searches against waits for game data. Not shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wifi_scan_shadow: Option<ScanShadow>,
    /// Counted seconds on Wi-Fi with the scan hold on; None when not on Wi-Fi.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wifi_hold_s: Option<u32>,
    /// Frame stats by kind of moment; empty in older reports. Shown only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub regimes: Vec<Regime>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    #[serde(default)]
    pub id: i64,
    pub item_id: i64,
    pub game: String,
    pub created_at: i64,
    /// Saved mid-session; the check didn't finish normally.
    pub partial: bool,
    pub session_s: u32,
    pub measured_s: u32,
    /// "gpu" | "cpu" | "capped" | "mixed" | "unknown" | "too_short"
    pub verdict: String,
    /// "high" | "medium" | "low"
    pub confidence: String,
    pub headline: String,
    pub summary: String,
    pub tips: Vec<String>,
    pub shares: Shares,
    pub stats: Stats,
    pub findings: Vec<Finding>,
    pub notes: Vec<String>,
    pub timeline: Vec<Point>,
    /// "ok" | "not_enabled" | "missing" | "failed" | "no_frames"; empty in old reports.
    #[serde(default)]
    pub frame_timing: String,
    /// Driver, display mode and power plan, so before/after comparisons can
    /// tell when something else changed too. None in older reports.
    #[serde(default)]
    pub fingerprint: Option<super::proof::Fingerprint>,
    /// What the PC was doing in the worst stutter seconds. Shown only.
    #[serde(default)]
    pub black_box: Option<blackbox::BlackBox>,
    /// How frames were counted (`FRAMES_VERSION`). 0 in reports from before
    /// double presents were folded, whose FPS can be twice too high.
    #[serde(default)]
    pub frames_v: u32,
    /// Measured automatically during normal play, not a check the user started.
    #[serde(default)]
    pub auto: bool,
    /// WoW only: time per frame by addon, from the FX companion addon's
    /// saved file. None for other games, or when nothing was saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addons: Option<crate::wow_addon::AddonStats>,
    /// WoW only: the kind of place the player was in (city, dungeon…),
    /// from the companion addon. Never a place's name. Shown only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub places: Vec<crate::wow_addon::Place>,
    /// WoW only: the graphics settings the session ran at (a fixed list from
    /// Config.wtf). Sessions at different settings aren't one normal range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_settings: Option<std::collections::BTreeMap<String, String>>,
    /// First full session after a graphics driver or game update
    /// (`proof::warm_up`); it doesn't count toward the normal range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warm_up: Option<String>,
    /// FPS changed between the start and the end of the session. Shown only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drift: Option<Drift>,
    /// Known overlay and background apps that ran beside the game for a
    /// minute or more (`apps`). None in reports from before FX looked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apps: Option<Vec<String>>,
}

/// How the last third of a long session compared with the first third.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Drift {
    /// Fraction: -0.12 is 12% lower FPS at the end.
    pub fps_change: f32,
    /// Only when FPS fell and these rose with it (percentage points):
    /// processor held below its rated speed (often heat), RAM and video memory use.
    #[serde(default)]
    pub perf_limit_up: Option<f32>,
    #[serde(default)]
    pub ram_up: Option<f32>,
    #[serde(default)]
    pub vram_up: Option<f32>,
}

/// Counted seconds needed before drift is judged (heat soak takes a while).
const DRIFT_MIN_S: usize = 15 * 60;
/// Smallest FPS change worth showing, and smallest rise that names a cause.
const DRIFT_FPS: f32 = 0.10;
const DRIFT_POINTS: f32 = 10.0;

/// Compares the first and last third of the counted seconds that have
/// frames. A change of scene looks the same as heat, so causes are named
/// only when a measured signal moved with the FPS.
fn drift(samples: &[Sample], counted: &HashSet<usize>) -> Option<Drift> {
    let idx: Vec<usize> = (0..samples.len()).filter(|i| counted.contains(i) && !samples[*i].frames.is_empty()).collect();
    if idx.len() < DRIFT_MIN_S {
        return None;
    }
    let third = idx.len() / 3;
    let (first, last) = (&idx[..third], &idx[idx.len() - third..]);
    let fps = |part: &[usize]| frames::fps_of(&part.iter().flat_map(|&i| samples[i].frames.iter().copied()).collect::<Vec<u16>>());
    let (a, b) = (fps(first)?, fps(last)?);
    let change = (b - a) / a;
    if change.abs() < DRIFT_FPS {
        return None;
    }
    let rise = |f: fn(&Sample) -> Option<f32>| {
        let (x, y) = (avg(first.iter().filter_map(|&i| f(&samples[i])))?, avg(last.iter().filter_map(|&i| f(&samples[i])))?);
        (change < 0.0 && y - x >= DRIFT_POINTS).then_some(y - x)
    };
    Some(Drift { fps_change: change, perf_limit_up: rise(|s| s.perf_limit), ram_up: rise(|s| s.ram), vram_up: rise(|s| s.vram) })
}

/// Bumped when a change makes frame numbers incomparable with older reports.
/// 2: double presents (WoW on DirectX 12) count as one frame.
/// 3: frames over 50 / 100 ms a minute are recorded; comparisons judge on them.
pub const FRAMES_VERSION: u32 = 3;
/// Reports saved before `frames_v` existed but after the double-present fix
/// (commit c972970, 2026-11-30 14:20 -05:00) already counted frames the new way.
const FOLDED_SINCE: i64 = 1_796_066_424;

fn frames_version(r: &Report) -> u32 {
    if r.frames_v == 0 && r.created_at >= FOLDED_SINCE {
        2
    } else {
        r.frames_v
    }
}

/// Everything about the session that isn't a per-second sample.
#[derive(Debug, Default, Clone)]
pub struct Ctx {
    pub item_id: i64,
    pub game: String,
    pub exe: Option<String>,
    pub boost_on: bool,
    pub cpu_name: String,
    pub adapters: Vec<sys::Adapter>,
    pub game_luid: Option<String>,
    pub has_gpu: bool,
    pub has_threads: bool,
    pub monitor_hz: Option<u32>,
    /// Background program name -> summed % of the whole PC, over `bg_samples`.
    pub bg_cpu: HashMap<String, f64>,
    pub bg_gpu: HashMap<String, f64>,
    pub bg_samples: u32,
    /// Known overlay and background apps, over the same seconds.
    pub apps: apps::Seen,
    pub created_at: i64,
    pub session_s: u32,
    pub frame_timing: String,
    pub fingerprint: Option<super::proof::Fingerprint>,
    /// FX's own cost (procs::own_family): summed % of the whole PC over
    /// `fx_samples` ticks, and the peak combined working set in bytes.
    pub fx_cpu_sum: f64,
    pub fx_samples: u32,
    pub fx_mem_peak: u64,
    pub auto: bool,
}

fn dur(secs: usize) -> String {
    let s = secs as u64;
    if s < 60 {
        format!("{s} sec")
    } else if s < 3600 {
        format!("{} min", s / 60)
    } else {
        format!("{} h {} min", s / 3600, (s % 3600) / 60)
    }
}

fn pct(x: f32) -> String {
    format!("{}%", (x * 100.0).round() as i32)
}

fn share_of(chosen: &[&Sample], f: impl Fn(&Sample) -> bool) -> f32 {
    if chosen.is_empty() {
        return 0.0;
    }
    chosen.iter().filter(|s| f(s)).count() as f32 / chosen.len() as f32
}

/// Share of stutter seconds on Wi-Fi with a network search nearby, kept
/// only when it's at least twice the share of all Wi-Fi seconds with one
/// nearby. Searches come every so often anyway and the window is a few
/// seconds wide, so without that bar a coincidence would read as a cause.
fn scan_lift(samples: &[Sample], counted: &HashSet<usize>, stutter: &[u32]) -> f32 {
    let (mut all, mut all_near, mut hit, mut hit_near) = (0u32, 0u32, 0u32, 0u32);
    for i in (0..samples.len()).filter(|i| counted.contains(i)) {
        let Some(near) = blackbox::scan_near(samples, i) else { continue };
        all += 1;
        all_near += near as u32;
        if stutter.get(i).is_some_and(|&n| n > 0) {
            hit += 1;
            hit_near += near as u32;
        }
    }
    if hit == 0 {
        return 0.0;
    }
    let (share, base) = (hit_near as f32 / hit as f32, all_near as f32 / all as f32);
    if share >= 2.0 * base { share } else { 0.0 }
}

/// A wait for game data this long or longer counts as one (a first guess).
const STALL_MS: u32 = 250;
/// Waits are marked only when they covered less than this share of the
/// counted seconds the network lane saw: a stutter would land in a routine
/// wait by chance, so "happened during" would say nothing.
const WAITS_RARE: f32 = 0.10;
/// Counted seconds with the network lane needed to call waits rare.
const WAITS_MIN_S: usize = 60;

/// One wait for the game's incoming data: the seconds it spans (with a
/// second of slack each side, as events come in batches) and its length.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wait {
    pub from: f32,
    pub to: f32,
    pub ms: u32,
}

/// Every wait of STALL_MS or more. Each is reported in the second it ended
/// and began `ms` earlier. Matched by each sample's time, so a skipped or
/// late tick doesn't shift the spans.
fn stalls(samples: &[Sample]) -> Vec<Wait> {
    samples
        .iter()
        .filter_map(|s| s.net?.gap_ms.filter(|&g| g >= STALL_MS).map(|g| Wait { from: s.t - g as f32 / 1000.0 - 1.0, to: s.t + 1.0, ms: g }))
        .collect()
}

/// Some wait covers time `t`.
fn in_wait(waits: &[Wait], t: f32) -> bool {
    waits.iter().any(|w| (w.from..=w.to).contains(&t))
}

/// The longest wait covering time `t`.
pub fn wait_at(waits: &[Wait], t: f32) -> Option<u32> {
    waits.iter().filter(|w| (w.from..=w.to).contains(&t)).map(|w| w.ms).max()
}

/// The session's waits, or none when they were routine or the network lane
/// saw too little of the session to say.
fn rare_waits(samples: &[Sample], counted: &HashSet<usize>) -> Vec<Wait> {
    let all = stalls(samples);
    let lane: Vec<f32> = samples.iter().enumerate().filter(|(i, s)| counted.contains(i) && s.net.is_some()).map(|(_, s)| s.t).collect();
    if all.is_empty() || lane.len() < WAITS_MIN_S {
        return Vec::new();
    }
    let covered = lane.iter().filter(|&&t| in_wait(&all, t)).count();
    if covered as f32 / lane.len() as f32 >= WAITS_RARE { Vec::new() } else { all }
}

/// W3, shadow only (stored, not shown, nothing acts on it): while playing
/// over Wi-Fi with the network lane on, how many Wi-Fi network searches
/// finished during a wait for game data, next to how much of the session
/// such waits covered. One session proves nothing; a later judge compares
/// many. Never leaves the PC (not in the upload schema).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScanShadow {
    /// Counted seconds with both Wi-Fi readings and the network lane.
    pub seconds: u32,
    /// Of those, seconds inside a wait for game data.
    pub stall_seconds: u32,
    /// Network searches that finished in those seconds.
    pub scans: u32,
    /// Searches that finished inside a wait.
    pub scans_in_stall: u32,
}

/// None unless some counted second had both Wi-Fi readings (so traffic went
/// over Wi-Fi) and the network lane. Matched by each sample's time, so a
/// skipped or late tick doesn't shift the spans. A wait in any second, counted
/// or not, can cover a counted one next to it.
fn scan_shadow(samples: &[Sample], counted: &HashSet<usize>) -> Option<ScanShadow> {
    let stalls = stalls(samples);
    let mut r = ScanShadow::default();
    for (_, s) in samples.iter().enumerate().filter(|(i, s)| counted.contains(i) && s.net.is_some()) {
        let Some(w) = s.wifi else { continue };
        let covered = in_wait(&stalls, s.t);
        r.seconds += 1;
        r.stall_seconds += covered as u32;
        r.scans += w.scans;
        r.scans_in_stall += if covered { w.scans } else { 0 };
    }
    (r.seconds > 0).then_some(r)
}

pub fn build_report(ctx: &Ctx, samples: &[Sample], partial: bool) -> Report {
    let (chosen, sel) = select(samples);
    let measured = chosen.len();
    let sh = shares(&chosen);
    let (v, dominant) = verdict(&sh, measured);
    let gpu_adapter = ctx.game_luid.as_deref().and_then(|l| ctx.adapters.iter().find(|a| a.luid == l));
    let counted: HashSet<usize> = {
        let ptrs: HashSet<*const Sample> = chosen.iter().map(|s| *s as *const Sample).collect();
        samples.iter().enumerate().filter(|(_, s)| ptrs.contains(&(*s as *const Sample))).map(|(i, _)| i).collect()
    };
    let runs: Vec<&[u16]> = samples.iter().map(|s| s.frames.as_slice()).collect();
    let stutter = frames::stutter_counts(&runs);
    let waits = rare_waits(samples, &counted);
    let counted_frames: Vec<u16> = (0..samples.len()).filter(|i| counted.contains(i)).flat_map(|i| samples[i].frames.iter().copied()).collect();
    let fstats = frames::frame_stats(&counted_frames, (0..samples.len()).filter(|i| counted.contains(i)).map(|i| stutter[i]).sum());

    let stats = Stats {
        cpu_name: ctx.cpu_name.clone(),
        gpu_name: gpu_adapter.map(|a| a.name.clone()),
        avg_gpu: avg(chosen.iter().filter_map(|s| s.gpu)),
        avg_cpu: avg(chosen.iter().filter_map(|s| s.cpu)),
        avg_thread: avg(chosen.iter().filter_map(|s| s.thread)),
        peak_vram: chosen.iter().filter_map(|s| s.vram).reduce(f32::max),
        peak_ram: chosen.iter().filter_map(|s| s.ram).reduce(f32::max),
        regimes: regimes(samples, &counted),
        frames: fstats.clone(),
        presentation: {
            let mut p = frames::Presented::default();
            for i in (0..samples.len()).filter(|i| counted.contains(i)) {
                p.merge(&samples[i].pres);
            }
            frames::presentation(&p)
        },
        fx_cpu: (ctx.fx_samples > 0).then(|| (ctx.fx_cpu_sum / ctx.fx_samples as f64) as f32),
        fx_mem_mb: (ctx.fx_mem_peak > 0).then(|| (ctx.fx_mem_peak as f64 / (1024.0 * 1024.0)) as f32),
        avg_perf_limit: avg(chosen.iter().filter_map(|s| s.perf_limit)),
        avg_dpc: avg(chosen.iter().filter_map(|s| s.dpc)),
        avg_hard_faults: avg(chosen.iter().filter_map(|s| s.hard_faults)),
        peak_shared_vram_mb: chosen.iter().filter_map(|s| s.shared_vram).reduce(f32::max),
        wifi_signal: blackbox::median(chosen.iter().filter_map(|s| s.wifi?.rssi).map(|v| v as f32).collect()),
        wifi_retry: blackbox::median(chosen.iter().filter_map(|s| s.wifi?.retry).collect()),
        wifi_searches: chosen.iter().filter_map(|s| s.wifi).map(|w| w.scans).reduce(|a, b| a + b),
        net_rtt_ms: blackbox::median(chosen.iter().filter_map(|s| s.net?.rtt_ms).map(|v| v as f32).collect()),
        net_pause_ms: chosen.iter().filter_map(|s| s.net?.gap_ms).max(),
        net_resends: chosen.iter().filter_map(|s| s.net?.resends).reduce(|a, b| a + b),
        wifi_scan_shadow: scan_shadow(samples, &counted),
        wifi_hold_s: chosen.iter().any(|s| s.wifi.is_some()).then(|| chosen.iter().filter(|s| s.wifi.is_some() && s.scan_hold).count() as u32),
    };

    let mut findings = Vec::new();
    // Wrong graphics chip: the game ran on a small (built-in) one while a
    // real graphics card sits idle. Makes the main verdict meaningless.
    let strong = ctx.adapters.iter().filter(|a| a.dedicated_bytes >= 2 << 30).max_by_key(|a| a.dedicated_bytes);
    let wrong_gpu = match (gpu_adapter, strong) {
        (Some(g), Some(s)) if g.dedicated_bytes < 1 << 30 && g.luid != s.luid && measured > 0 => Some((g, s)),
        _ => None,
    };
    if let Some((weak, strong)) = wrong_gpu {
        let mut steps = vec!["Click \"Open Graphics settings\" below.".to_string()];
        match &ctx.exe {
            Some(exe) => steps.push(format!("Click \"Browse\" (or \"Add desktop app\") and pick the game's program: {exe}")),
            None => steps.push("Click \"Browse\" (or \"Add desktop app\") and pick the game's program (.exe) in its install folder.".into()),
        }
        steps.push("Click the game in the list, choose \"High performance\" (or Options → High performance), then Save.".into());
        steps.push("Restart the game and run this check again.".into());
        findings.push(Finding {
            id: "wrong_gpu".into(),
            important: true,
            title: "The game ran on the weaker graphics chip".into(),
            detail: format!(
                "Your PC has a proper graphics card ({}), but this game was drawn by {}, which is much slower. On laptops this also happens when the charger isn't plugged in.",
                strong.name, weak.name
            ),
            steps,
            link: Some("ms-settings:display-advancedgraphics".into()),
        });
    }

    // Built-in graphics chips borrow system RAM, so "dedicated" memory is a
    // tiny reserve that reads as full all the time. Only judge real cards.
    let real_vram = gpu_adapter.is_some_and(|a| a.dedicated_bytes >= 1 << 30);
    let vram_full = share_of(&chosen, |s| s.vram.is_some_and(|x| x >= 95.0));
    if real_vram && vram_full >= 0.15 {
        findings.push(Finding {
            id: "vram_full".into(),
            important: true,
            title: "Your graphics card ran out of video memory".into(),
            detail: format!(
                "Video memory was nearly full for {} of your game. When it overflows, games stutter, hitch or show blurry textures, even if the frame rate looks fine.",
                pct(vram_full)
            ),
            steps: vec![
                "Lower \"Texture quality\" one step in the game's graphics settings. It's the setting that uses the most video memory.".into(),
                "If it still stutters, lower the resolution or turn off ray tracing.".into(),
                "Close other programs that use the graphics card while you play, like browsers playing video.".into(),
            ],
            link: None,
        });
    }

    let ram_full = share_of(&chosen, |s| s.ram.is_some_and(|x| x >= 92.0));
    if ram_full >= 0.15 {
        findings.push(Finding {
            id: "ram_full".into(),
            important: true,
            title: "Your PC ran low on memory (RAM)".into(),
            detail: format!(
                "Memory was almost full for {} of your game. Windows then swaps to the drive, which causes stutters and long pauses.",
                pct(ram_full)
            ),
            steps: vec![
                "Close browsers and other big programs before you play.".into(),
                "If this happens in most games, adding more RAM (16 GB or more) is the real fix.".into(),
            ],
            link: None,
        });
    }

    // Background programs, averaged over the counted part of the session.
    if ctx.bg_samples > 0 {
        let n = ctx.bg_samples as f64;
        let mut heavy: Vec<(String, f64, f64)> = ctx
            .bg_cpu
            .keys()
            .chain(ctx.bg_gpu.keys())
            .collect::<HashSet<_>>()
            .into_iter()
            .map(|k| (k.clone(), ctx.bg_cpu.get(k).copied().unwrap_or(0.0) / n, ctx.bg_gpu.get(k).copied().unwrap_or(0.0) / n))
            .filter(|(_, c, g)| *c >= BG_THRESHOLD || *g >= BG_THRESHOLD)
            .collect();
        heavy.sort_by(|a, b| (b.1 + b.2).total_cmp(&(a.1 + a.2)));
        heavy.truncate(5);
        if !heavy.is_empty() {
            let list = heavy
                .iter()
                .map(|(name, c, g)| {
                    let mut parts = Vec::new();
                    if *c >= 1.0 {
                        parts.push(format!("{}% processor", c.round()));
                    }
                    if *g >= 1.0 {
                        parts.push(format!("{}% graphics card", g.round()));
                    }
                    format!("{} ({})", name.trim_end_matches(".exe"), parts.join(", "))
                })
                .collect::<Vec<_>>()
                .join("; ");
            findings.push(Finding {
                id: "background".into(),
                important: v == "cpu",
                title: "Other programs were busy while you played".into(),
                detail: format!("These took power away from your game: {list}."),
                steps: vec![
                    "Close the ones you don't need while you play, or check they aren't doing something heavy (a download, an update, a video).".into(),
                    "Leave anti-cheat and security programs (antivirus) running. Games may refuse to start without them.".into(),
                    "Recording or streaming tools are fine to keep if you use them, but they do cost some performance.".into(),
                ],
                link: None,
            });
        }
    }

    let on_battery = share_of(&chosen, |s| s.battery);
    if on_battery >= 0.2 {
        findings.push(Finding {
            id: "battery".into(),
            important: false,
            title: "You were playing on battery".into(),
            detail: "Laptops slow down on battery to save power, so these results may not show what your PC can really do.".into(),
            steps: vec!["Plug in the charger and run the check again.".into()],
            link: None,
        });
    }

    let disk = share_of(&chosen, |s| s.disk.is_some_and(|d| d >= 90.0));
    if disk >= 0.10 {
        findings.push(Finding {
            id: "disk_busy".into(),
            important: false,
            title: "The game's drive was very busy".into(),
            detail: format!(
                "The drive was flat out for {} of your game. That can cause stutters when new areas or textures load.",
                pct(disk)
            ),
            steps: vec![
                "Pause downloads and updates (Steam, Windows Update, cloud sync) while playing.".into(),
                "If the game is installed on a hard drive (HDD), moving it to an SSD helps a lot.".into(),
            ],
            link: None,
        });
    }

    // Stutters: name what was going on when they happened, if anything.
    if let Some(f) = fstats.as_ref().filter(|f| f.stutters >= 10 && f.stutters_per_min >= 3.0) {
        let hit: Vec<&Sample> = (0..samples.len()).filter(|i| counted.contains(i) && stutter[*i] > 0).map(|i| &samples[i]).collect();
        let during = |f: &dyn Fn(&Sample) -> bool| if hit.is_empty() { 0.0 } else { hit.iter().filter(|s| f(s)).count() as f32 / hit.len() as f32 };
        let causes = [
            (during(&|s| s.disk.is_some_and(|d| d >= 90.0)), "the game's drive was flat out (usually loading new areas)", "Pause downloads and updates while you play. If the game is on a hard drive (HDD), moving it to an SSD helps most."),
            (if real_vram { during(&|s| s.vram.is_some_and(|v| v >= 95.0)) } else { 0.0 }, "video memory was full", "Lower \"Texture quality\" one step."),
            (during(&|s| s.ram.is_some_and(|r| r >= 92.0)), "the PC was low on memory (RAM)", "Close browsers and other big programs before you play."),
            (
                scan_lift(samples, &counted, &stutter),
                "Wi-Fi was searching for networks, give or take a few seconds",
                "If this keeps showing up, try a network cable for one session and compare. On Wi-Fi, keep the Windows Wi-Fi list closed while playing, and if the adapter has a \"Roaming aggressiveness\" setting (Device Manager, adapter, Advanced), set it to the lowest.",
            ),
        ];
        let top = causes.iter().filter(|c| c.0 >= 0.3).max_by(|a, b| a.0.total_cmp(&b.0));
        let mut steps = Vec::new();
        let detail = match top {
            Some((share, why, step)) => {
                steps.push(step.to_string());
                format!("{} hitches ({:.1} a minute), where a frame took much longer than the ones around it. {} of them happened while {why}.", f.stutters, f.stutters_per_min, pct(*share))
            }
            None => format!("{} hitches ({:.1} a minute), where a frame took much longer than the ones around it. Nothing else on the PC stood out when they happened, so the game itself (loading, shader compiling) is the likely cause.", f.stutters, f.stutters_per_min),
        };
        steps.push("Stutters in the first minutes after an update or driver change are often the game building its shader cache. They fade as you play.".into());
        findings.push(Finding { id: "stutter".into(), important: f.stutters_per_min >= 10.0, title: "The game stuttered".into(), detail, steps, link: None });
    }

    let mut confidence = if measured >= 600 && dominant >= 0.7 {
        "high"
    } else {
        "medium"
    };
    // A processor verdict while the graphics card was fairly busy may just
    // be a game busy-waiting behind an FPS limit; don't claim certainty.
    // Mixed is never clear-cut. A processor verdict while the graphics card
    // was fairly busy may just be a game busy-waiting behind an FPS limit.
    if confidence == "high" && (v == "mixed" || (v == "cpu" && !stats.avg_gpu.is_some_and(|g| g < 60.0))) {
        confidence = "medium";
    }
    if sel.fallback || !ctx.has_threads || !ctx.has_gpu || measured < 300 || matches!(v, "too_short" | "unknown") {
        confidence = "low";
    }

    let (mut headline, mut summary, mut tips) = texts(v, ctx, &stats, measured);
    if let (Some(f), Some(hz)) = (&fstats, ctx.monitor_hz.filter(|h| *h > 0)) {
        let r = f.avg_fps / hz as f32;
        if v == "capped" && (0.93..=1.03).contains(&r) {
            tips.insert(0, format!("Your FPS sat right at your monitor's refresh rate ({hz} Hz), so V-Sync or a frame limit was holding it there. That's the smoothest setup; more FPS than {hz} wouldn't show on this screen."));
        }
    }
    if wrong_gpu.is_some() {
        headline = "Your game used the wrong graphics chip".into();
        summary = "The game was drawn by the slower built-in graphics chip instead of your graphics card, so its performance was far below what your PC can do. Fix that first; the rest of this report isn't meaningful until then.".into();
        tips = vec!["Follow the steps under \"Fix this first\", then run the check again.".into()];
    }

    let mut notes = Vec::new();
    if partial {
        notes.push("This check didn't finish normally (for example, the app was closed), so this is what was saved up to that point.".into());
    }
    notes.push("The first 20 seconds (loading) aren't counted.".into());
    if sel.skipped_background >= 10 {
        notes.push(format!("{} with another window in front wasn't counted.", dur(sel.skipped_background)));
    }
    if sel.skipped_idle >= 10 {
        notes.push(format!("{} with no keyboard, mouse or controller input wasn't counted.", dur(sel.skipped_idle)));
    }
    if sel.fallback {
        notes.push("The game was mostly in the background, so that time was used anyway. Results are less certain.".into());
    }
    if !ctx.has_gpu {
        notes.push("Windows didn't provide graphics card readings on this PC, so only the processor was measured. Updating your graphics driver usually fixes this.".into());
    }
    match ctx.frame_timing.as_str() {
        "not_enabled" => notes.push("FPS and stutters weren't measured because frame timing is off. Turn it on once under Health → \"Enable frame timing\".".into()),
        "missing" => notes.push("FPS and stutters weren't measured: the frame timing tool is missing. Reinstalling FX Launcher fixes this.".into()),
        "failed" => notes.push("FPS and stutters weren't measured: the frame timing tool couldn't start.".into()),
        "ok" if fstats.is_none() && measured > 0 => notes.push("FPS and stutters weren't measured: Windows didn't report this game's frames.".into()),
        _ => {}
    }
    if !ctx.has_threads {
        notes.push("Detailed processor readings weren't available, so a processor limit could be missed.".into());
    }

    Report {
        id: 0,
        item_id: ctx.item_id,
        game: ctx.game.clone(),
        created_at: ctx.created_at,
        partial,
        session_s: ctx.session_s,
        measured_s: measured as u32,
        verdict: v.into(),
        confidence: confidence.into(),
        headline,
        summary,
        tips,
        shares: sh,
        stats,
        findings,
        notes,
        timeline: downsample(samples, &counted, &stutter, &waits, TIMELINE_POINTS),
        frame_timing: ctx.frame_timing.clone(),
        fingerprint: ctx.fingerprint.clone(),
        black_box: blackbox::black_box(samples, &counted, &stutter, real_vram, &waits),
        frames_v: FRAMES_VERSION,
        auto: ctx.auto,
        addons: None,
        places: Vec::new(),
        game_settings: None,
        warm_up: None,
        drift: drift(samples, &counted),
        apps: ctx.apps.list(),
    }
}

fn texts(v: &str, ctx: &Ctx, stats: &Stats, measured: usize) -> (String, String, Vec<String>) {
    let s = |x: &str| x.to_string();
    match v {
        "too_short" if ctx.has_gpu && ctx.game_luid.is_none() && measured == 0 && ctx.session_s >= MIN_MEASURED as u32 => (
            s("We couldn't see the game drawing anything"),
            s("The game's program was found, but it never used the graphics card while we watched. Usually that means FX Launcher is watching the wrong program, for example a launcher window instead of the game itself."),
            vec![
                s("Open the game's properties in FX Launcher and check that its install folder is right."),
                s("Then run the check again and play for 5 to 10 minutes."),
            ],
        ),
        "too_short" => (
            s("Not enough gameplay to tell yet"),
            format!(
                "We need at least {} of actual gameplay with the game in front. This check got {}.",
                dur(MIN_MEASURED),
                dur(measured)
            ),
            vec![
                s("Start the check, play normally for 5 to 10 minutes, then quit the game."),
                s("Menus, loading screens, pauses and time in other windows don't count."),
            ],
        ),
        "gpu" => (
            s("Your graphics card is the limit"),
            s("Your graphics card was working flat out for most of your game, while your processor had power to spare. That's normal and healthy: you're getting everything your graphics card can give."),
            vec![
                s("Want more FPS? Lower the settings that load the graphics card most: resolution or render scale, shadows, and ray tracing."),
                s("Turn on DLSS, FSR or XeSS in the game's graphics settings if it has one. It's usually the biggest free FPS boost."),
                s("Settings like view distance or crowd size mostly load the processor, so lowering them won't help much here."),
            ],
        ),
        "cpu" => {
            let mut tips = vec![
                s("Close programs you don't need while you play."),
                s("Lower the settings that load the processor: view distance, crowd or traffic density, physics and simulation quality."),
            ];
            if ctx.has_gpu {
                tips.push(s("Your graphics card has power to spare, so you can raise graphics quality or resolution with little or no FPS loss."));
                tips.push(s("If you use an FPS limit or V-Sync, the game may be waiting on purpose. Turn it off and check again to be sure."));
            }
            if stats.avg_cpu.is_some_and(|c| c < 70.0) {
                tips.push(s("Task Manager may show your processor far from 100%. That's expected: most games lean on one main thread, and that one thread was maxed out."));
            }
            if !ctx.boost_on {
                tips.push(s("Turn on Game boost for this game (on this page) to cut background work while you play."));
            }
            (
                s("Your processor is the limit"),
                if ctx.has_gpu {
                    s("Your processor couldn't prepare frames fast enough to keep your graphics card busy, so the graphics card was often waiting.")
                } else {
                    s("Your processor was working flat out for most of your game. Graphics card readings weren't available, so we can't say how busy it was.")
                },
                tips,
            )
        }
        "capped" => {
            let mut tips = vec![s("If you set a frame-rate limit or V-Sync on purpose, that's fine. It keeps the game smooth, cooler and quieter.")];
            match ctx.monitor_hz.filter(|hz| *hz > 0) {
                Some(hz) => tips.push(format!("Want more FPS? Raise the game's FPS limit to your monitor's refresh rate ({hz} Hz), or turn V-Sync off.")),
                None => tips.push(s("Want more FPS? Raise or remove the game's FPS limit, or turn V-Sync off.")),
            }
            tips.push(s("Some games are simply limited by their engine, or by the server in online games."));
            (
                s("Neither part is maxed out"),
                s("Your processor and graphics card both had power to spare. The game is most likely holding its frame rate to a limit, such as V-Sync or an FPS cap."),
                tips,
            )
        }
        "unknown" if !ctx.has_gpu => (
            s("We couldn't read your graphics card"),
            s("Windows didn't provide graphics card readings on this PC, and the processor wasn't clearly the limit, so there's no clear answer."),
            vec![s("Update your graphics driver, restart the PC, then run the check again.")],
        ),
        "unknown" => (
            s("No clear answer this time"),
            s("The readings jumped around without a clear pattern, so we'd rather not guess."),
            vec![s("Run the check again and play one steady part of the game (not menus or cutscenes) for 5 to 10 minutes.")],
        ),
        _ => (
            s("Well balanced"),
            s("Your processor and graphics card took turns being the limit depending on the scene. That's a well-matched PC for this game."),
            vec![s("Busy scenes (cities, big fights) lean on the processor; detailed views lean on the graphics card. Lowering shadows and view distance a step helps both.")],
        ),
    }
}

// ---------- live session ----------

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LiveStatus {
    pub item_id: i64,
    pub game: String,
    /// "waiting" | "warming" | "measuring"
    pub phase: String,
    pub measured_s: u32,
    pub gpu: Option<f32>,
    pub cpu: Option<f32>,
    pub thread: Option<f32>,
    pub in_front: bool,
    pub idle: bool,
    pub fps: Option<f32>,
    /// Measuring in the background during normal play.
    pub auto: bool,
    /// Wi-Fi readings are being recorded this second.
    pub wifi: bool,
    /// The Wi-Fi scan hold is on.
    pub scan_hold: bool,
    /// First full session since a graphics driver or game update
    /// (`proof::warm_up`): "driver" | "game" | "driver_game".
    pub warm_up: Option<String>,
    /// The game's connection, while the network lane hears it.
    pub net: Option<LiveNet>,
}

/// The game's connection on the live card: its round trip, and a pause in
/// its incoming data that ended in the last few seconds (only when pauses
/// have been rare lately, by the same rule as stutter moments).
#[derive(Debug, Clone, Copy, Serialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LiveNet {
    /// Median smoothed round trip over the last 10 seconds, ms.
    pub rtt_ms: Option<u32>,
    pub pause_ms: Option<u32>,
    /// Enough lane to judge, pauses rare, and none just now. False while
    /// too new to tell or when pauses are routine: then only the round
    /// trip is shown, never "steady".
    pub steady: bool,
}

/// Seconds of the lane the live card looks back over.
const LIVE_NET_S: usize = 60;
/// A pause is shown this long after it ended.
const LIVE_PAUSE_S: usize = 5;
/// Lane seconds needed before a pause can be called rare.
const LIVE_RARE_MIN_S: usize = 30;

/// `recent`: the lane's last seconds, oldest first (None while it was off).
/// None when the lane heard nothing from the game.
fn live_net(recent: &[Option<crate::netlane::Second>]) -> Option<LiveNet> {
    let lane: Vec<crate::netlane::Second> = recent.iter().flatten().copied().collect();
    if lane.iter().all(|s| s.rtt_ms.is_none() && s.gap_ms.is_none()) {
        return None;
    }
    // The short windows are wall-clock seconds: a stretch with the lane off
    // doesn't make an older pause count as "just now".
    let mut rtts: Vec<u32> = recent.iter().rev().take(10).flatten().filter_map(|s| s.rtt_ms).collect();
    rtts.sort_unstable();
    let rtt_ms = rtts.get(rtts.len() / 2).copied();
    // Each pause covers its length plus a second either side, as in `stalls`.
    let covered: f32 = lane.iter().filter_map(|s| s.gap_ms).filter(|&g| g >= STALL_MS).map(|g| g as f32 / 1000.0 + 2.0).sum();
    let rare = lane.len() >= LIVE_RARE_MIN_S && covered / (lane.len() as f32) < WAITS_RARE;
    let just_now = recent.iter().rev().take(LIVE_PAUSE_S).flatten().filter_map(|s| s.gap_ms).filter(|&g| g >= STALL_MS).max();
    let pause_ms = just_now.filter(|_| rare);
    Some(LiveNet { rtt_ms, pause_ms, steady: rare && just_now.is_none() })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoneEvent {
    pub item_id: i64,
    pub game: String,
    pub report_id: Option<i64>,
    pub message: Option<String>,
    /// A background session: the app updates quietly, no toast.
    pub auto: bool,
}

struct Active {
    item_id: i64,
    /// Started automatically; cleared when the user turns it into a check.
    auto: AtomicBool,
    /// Set under the ACTIVE lock once the session decides whether to keep
    /// its report; a background session can't be taken over after that.
    ending: AtomicBool,
    /// The partial report saved at the last checkpoint.
    checkpoint: Mutex<Option<i64>>,
    stop: AtomicBool,
    /// Set when the launch itself failed.
    failed: Mutex<Option<String>>,
    /// When the launcher actually started the game's program.
    spawned_at: Mutex<Option<Instant>>,
    live: Mutex<LiveStatus>,
}

static ACTIVE: Mutex<Option<Arc<Active>>> = Mutex::new(None);

fn active() -> Option<Arc<Active>> {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn status() -> Option<LiveStatus> {
    active().map(|a| a.live.lock().unwrap_or_else(|e| e.into_inner()).clone())
}

pub fn is_active() -> bool {
    active().is_some()
}

/// Ends the check. The game keeps running.
pub fn stop() {
    if let Some(a) = active() {
        a.stop.store(true, Ordering::SeqCst);
    }
}

/// Called by the launcher when starting the game failed.
pub fn launch_failed(item_id: i64, why: &str) {
    if let Some(a) = active().filter(|a| a.item_id == item_id) {
        *a.failed.lock().unwrap_or_else(|e| e.into_inner()) = Some(why.to_string());
        a.stop.store(true, Ordering::SeqCst);
    }
}

/// Called by the launcher once the game's program has been started, so the
/// "didn't appear" timer runs from then rather than from before Game boost.
pub fn launched(item_id: i64) {
    if let Some(a) = active().filter(|a| a.item_id == item_id) {
        *a.spawned_at.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }
}

/// Starts a check for `id`. Launches the game unless it's already running.
/// Returns "attached" or "launching".
pub fn start(app: &AppHandle, id: i64) -> Result<&'static str, String> {
    let st = app.state::<AppState>();
    let mut item = st.db.get_item(id).map_err(|e| e.to_string())?.ok_or("That game is no longer in your library.")?;
    // Same edition fix-up that launch does, so the check watches the right program.
    if let Some((path, wd, _)) = crate::versions::repair_target(&item) {
        item.path = Some(path);
        if let Some(w) = wd {
            item.working_dir = w;
        }
    }
    let watch = Watch::for_item(&item, None);
    if !watch.is_trackable() {
        return Err(format!(
            "FX Launcher can't tell which program is {} once it starts, so it can't measure it. Set the game's install folder in its properties, then try again.",
            item.name
        ));
    }
    let act = new_active(&item, false);
    {
        let mut g = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cur) = g.as_ref() {
            // A background session of this game becomes the user's check.
            let name = cur.live.lock().unwrap_or_else(|e| e.into_inner()).game.clone();
            if cur.item_id == id && cur.auto.load(Ordering::SeqCst) {
                if cur.ending.load(Ordering::SeqCst) {
                    return Err(format!("The background measurement of {name} is just finishing. Try again in a moment."));
                }
                cur.auto.store(false, Ordering::SeqCst);
                cur.live.lock().unwrap_or_else(|e| e.into_inner()).auto = false;
                return Ok("attached");
            }
            return Err(if cur.auto.load(Ordering::SeqCst) {
                format!("{name} is being measured in the background right now. Quit it, or stop that measurement first.")
            } else {
                format!("A bottleneck check is already running for {name}. Finish it first.")
            });
        }
        *g = Some(act.clone());
    }
    // Clears ACTIVE on every exit path (error, panic, thread end), but only
    // if it still points at this check.
    let guard = ClearActive(act.clone());

    let running = st.running.lock().unwrap_or_else(|e| e.into_inner()).contains(&id) || already_running(&watch);
    if !running {
        process_manager::launch(app, id)?;
    }
    run(app, act, item, guard);
    Ok(if running { "attached" } else { "launching" })
}

fn new_active(item: &Item, auto: bool) -> Arc<Active> {
    Arc::new(Active {
        item_id: item.id,
        auto: AtomicBool::new(auto),
        ending: AtomicBool::new(false),
        checkpoint: Mutex::new(None),
        stop: AtomicBool::new(false),
        failed: Mutex::new(None),
        spawned_at: Mutex::new(None),
        live: Mutex::new(LiveStatus { item_id: item.id, game: item.name.clone(), phase: "waiting".into(), auto, ..Default::default() }),
    })
}

fn run(app: &AppHandle, act: Arc<Active>, item: Item, guard: ClearActive) {
    let app2 = app.clone();
    std::thread::spawn(move || {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| session(&app2, &act, &item)));
        drop(guard);
        let done = res.unwrap_or_else(|_| {
            let auto = act.auto.load(Ordering::SeqCst);
            // A background session's partial report would count as a
            // normal session; drop it.
            if auto {
                if let Some(id) = *act.checkpoint.lock().unwrap_or_else(|e| e.into_inner()) {
                    let _ = app2.state::<AppState>().db.delete_perf_report(id);
                }
            }
            DoneEvent {
                item_id: item.id,
                game: item.name.clone(),
                report_id: None,
                message: Some("The bottleneck check stopped unexpectedly. Your game wasn't affected.".into()),
                auto,
            }
        });
        let _ = app2.emit("perf-done", done);
    });
}

/// Measures a game started from FX in the background, when the user turned
/// that on. Called by the launcher once the game's program has started.
/// Does nothing while a check is running, for apps, without frame timing
/// (there'd be nothing to learn), or when the game's program can't be told
/// apart.
pub fn auto_start(app: &AppHandle, item: &Item) {
    let st = app.state::<AppState>();
    if !st.db.app_settings().measure_games || item.kind != "game" || is_active() {
        return;
    }
    let spawned = Instant::now();
    let (app, item) = (app.clone(), item.clone());
    // The frame timing check runs a Windows tool; keep it off the launch.
    std::thread::spawn(move || {
        // Tells the app why this game wasn't measured, so it can say so.
        let skipped = |why: String| {
            let _ = app.emit("perf-done", DoneEvent { item_id: item.id, game: item.name.clone(), report_id: None, message: Some(why), auto: true });
        };
        if frames::presentmon_path().is_none() || !frames::permission().in_token {
            return skipped(format!("{} wasn't measured because frame timing isn't set up. Check my PC sets it up.", item.name));
        }
        if !Watch::for_item(&item, None).is_trackable() {
            return skipped(format!(
                "{} wasn't measured because FX Launcher can't tell which program it is once it starts. Set the game's install folder in its properties.",
                item.name
            ));
        }
        let act = new_active(&item, true);
        *act.spawned_at.lock().unwrap_or_else(|e| e.into_inner()) = Some(spawned);
        {
            let mut g = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
            if g.is_some() {
                return;
            }
            *g = Some(act.clone());
        }
        let guard = ClearActive(act.clone());
        run(&app, act, item, guard);
    });
}

struct ClearActive(Arc<Active>);

impl Drop for ClearActive {
    fn drop(&mut self) {
        let mut g = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if g.as_ref().is_some_and(|a| Arc::ptr_eq(a, &self.0)) {
            *g = None;
        }
    }
}

fn already_running(watch: &Watch) -> bool {
    let mut r = sys::ProcReader::default();
    r.snapshot(&HashSet::new()).is_some_and(|procs| !watch.pids_in(&mut r, &procs).is_empty())
}

fn lower_name(n: &str) -> String {
    n.to_ascii_lowercase()
}

/// Processes never reported as "background": Windows itself, the desktop
/// compositor, FX Launcher's own window, and security / anti-cheat programs
/// that must not be closed.
fn is_system(pid: u32, name: &str) -> bool {
    const SKIP: &[&str] = &[
        "dwm.exe", "msedgewebview2.exe", "memory compression", "registry", "secure system", "csrss.exe",
        "svchost.exe", "system", "lsass.exe", "services.exe", "wininit.exe", "smss.exe", "audiodg.exe",
        "msmpeng.exe", "mpdefendercoreservice.exe", "nissrv.exe", "securityhealthservice.exe",
        "easyanticheat.exe", "easyanticheat_eos.exe", "beservice.exe", "beservice_x64.exe", "vgc.exe", "vgtray.exe",
        "faceitservice.exe", "faceit.exe", "gameguard.exe", "nprotect.exe", "xigncode.exe", "eaanticheat.gameservice.exe",
        "battleye.exe", "ricochet.exe", "atvi-randgrid_sr.exe", "punkbuster.exe", "pnkbstra.exe",
    ];
    pid <= 4 || name.is_empty() || SKIP.contains(&name)
}

fn session(app: &AppHandle, act: &Active, item: &Item) -> DoneEvent {
    let st = app.state::<AppState>();
    let done = |report_id: Option<i64>, message: Option<String>| DoneEvent {
        item_id: item.id,
        game: item.name.clone(),
        report_id,
        message,
        auto: act.auto.load(Ordering::SeqCst),
    };
    let watch = Watch::for_item(item, None);
    let ncpu = crate::procs::cpu_count() as f64;
    // Game boost runs its launch steps before the game starts, which can
    // take minutes when a step is slow; that's only an outer bound; once
    // the game is started the normal timer applies.
    let boost_bound = if item.optimize_on_launch { APPEAR_TIMEOUT + Duration::from_secs(660) } else { APPEAR_TIMEOUT };
    let drive = item
        .install_dir
        .as_deref()
        .or(item.path.as_deref())
        .and_then(|p| {
            let b = p.as_bytes();
            (b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic()).then(|| b[0] as char)
        });
    let me = std::process::id();
    let my_name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| lower_name(&n.to_string_lossy())))
        .unwrap_or_default();

    let mut ctx = Ctx {
        item_id: item.id,
        game: item.name.clone(),
        exe: item.path.clone().filter(|p| p.to_ascii_lowercase().ends_with(".exe")),
        boost_on: item.optimize_on_launch,
        cpu_name: crate::procs::cpu_name(),
        adapters: sys::adapters(),
        monitor_hz: win::displays().iter().map(|d| d.max_hz).max(),
        fingerprint: Some(super::proof::fingerprint()),
        created_at: now_unix(),
        ..Default::default()
    };
    // The last full session's fingerprint, chosen as the end of the session
    // does, so the live card's warm-up line matches the report's tag.
    let prev_fp = reports(&st)
        .ok()
        .and_then(|rs| rs.into_iter().filter(|r| r.item_id == item.id && super::proof::played(r)).max_by_key(|r| r.created_at))
        .and_then(|r| r.fingerprint);
    let mut counters = sys::Counters::open(drive);
    let mut counters_at = Instant::now();
    ctx.has_gpu = counters.as_ref().is_some_and(|c| c.has_gpu());
    let mut reader = sys::ProcReader::default();
    let no_threads: HashSet<u32> = HashSet::new();

    let started = Instant::now();
    let mut game_pids: HashSet<u32> = HashSet::new();
    let mut pids_at: Option<Instant> = None;
    let mut first_seen: Option<Instant> = None;
    let mut last_alive = Instant::now();
    let mut prev: Option<(Instant, HashMap<u32, i64>, HashMap<(u32, i64), i64>)> = None;
    let mut luid_weight: HashMap<String, f64> = HashMap::new();
    let mut pads: Vec<(u32, u32)> = Vec::new();
    let mut last_pad = Instant::now();
    let mut wifi: Option<crate::wifi::Probe> = None;
    let mut wifi_at: Option<Instant> = None;
    // Started once the game's process is known; stops when dropped.
    let mut lane: Option<crate::netlane::Lane> = None;
    let mut lane_tried = false;
    let mut samples: Vec<Sample> = Vec::new();
    let mut live_at = Instant::now() - LIVE_EVERY;
    let mut checkpoint_at = Instant::now();
    let mut report_id: Option<i64> = None;
    let mut ended_by_cap = false;
    let mut tap: Option<frames::FrameTap> = None;
    let mut recent: std::collections::VecDeque<Vec<u16>> = std::collections::VecDeque::new();
    let mut net_recent: std::collections::VecDeque<Option<crate::netlane::Second>> = std::collections::VecDeque::new();
    // The program drawing the game's window: its pid and "name=size-mtime".
    let mut build: Option<(u32, String)> = None;

    loop {
        if act.stop.load(Ordering::SeqCst) {
            break;
        }
        let tick_start = Instant::now();
        if first_seen.is_some_and(|fs| tick_start.duration_since(fs) > MAX_SESSION) {
            ended_by_cap = true;
            break;
        }
        if pids_at.is_none_or(|t| tick_start.duration_since(t) >= PID_REFRESH) {
            if let Some(procs) = reader.snapshot(&no_threads) {
                game_pids = watch.pids_in(&mut reader, &procs).into_iter().collect();
                // Only the program that draws the frames: launchers and
                // anti-cheat in the same folder update (and download) on their own.
                let main = tap.as_ref().and_then(|t| t.main_pid());
                // The network lane follows the drawing program once it's
                // known, the game's folder until then.
                let net_pids: Vec<u32> = match main.filter(|m| game_pids.contains(m)) {
                    Some(m) => vec![m],
                    None => game_pids.iter().copied().collect(),
                };
                if !net_pids.is_empty() && !lane_tried {
                    lane_tried = true;
                    lane = crate::netlane::Lane::start(&net_pids);
                }
                if let Some(l) = &lane {
                    l.watch(&net_pids);
                }
                if let Some(m) = main.filter(|m| build.as_ref().is_none_or(|b| b.0 != *m)) {
                    let token = procs.iter().find(|p| p.pid == m).and_then(|p| reader.image_path(p)).and_then(|x| super::proof::exe_token(&x));
                    if let Some((name, token)) = token {
                        let s = format!("{name}={token}");
                        if let Some(f) = ctx.fingerprint.as_mut() {
                            f.game_build = s.clone();
                        }
                        build = Some((m, s));
                    }
                }
            }
            pids_at = Some(tick_start);
        }
        let snap = reader.snapshot(&game_pids);
        let alive: HashSet<u32> = match &snap {
            Some(procs) => procs.iter().map(|p| p.pid).filter(|p| game_pids.contains(p)).collect(),
            None => game_pids.clone(),
        };
        let now = Instant::now();

        if alive.is_empty() {
            match first_seen {
                None if now.duration_since(started) > boost_bound
                    || act.spawned_at.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| now.duration_since(t) > APPEAR_TIMEOUT) =>
                {
                    let why = act.failed.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    return done(None, Some(why.unwrap_or_else(|| format!(
                        "{} didn't start in time, so there was nothing to measure. If it did start, it may be installed somewhere FX Launcher doesn't know about. Check the install folder in the game's properties.",
                        item.name
                    ))));
                }
                Some(_) if now.duration_since(last_alive) >= GONE_AFTER => break,
                _ => {}
            }
            prev = None;
            set_live(act, |l| {
                l.phase = if first_seen.is_some() { "measuring".into() } else { "waiting".into() };
                l.in_front = false;
            });
            maybe_emit_live(app, act, &mut live_at);
            sleep_rest(tick_start);
            continue;
        }
        last_alive = now;
        let fs = *first_seen.get_or_insert(now);
        let tap = tap.get_or_insert_with(frames::FrameTap::start);
        ctx.frame_timing = tap.state().as_str().into();

        // ---- processor ----
        let mut s = Sample { t: now.duration_since(fs).as_secs_f32(), ..Default::default() };
        let names: HashMap<u32, String> = snap.as_ref().map(|p| p.iter().map(|p| (p.pid, lower_name(&p.name))).collect()).unwrap_or_default();
        let fg = sys::foreground_pid();
        s.in_front = fg.is_some_and(|p| alive.contains(&p));
        let warm = s.t >= WARMUP_S;
        let count_bg = warm && s.in_front;
        let mut bg_cpu_now: Vec<(String, f64)> = Vec::new();
        // Same, minus FX's own WebView and PresentMon, for the stutter black box.
        let mut top_cand: Vec<(String, f64)> = Vec::new();
        if let Some(procs) = &snap {
            let times: HashMap<u32, i64> = procs.iter().map(|p| (p.pid, p.cpu_time)).collect();
            let threads: HashMap<(u32, i64), i64> =
                procs.iter().filter(|p| alive.contains(&p.pid)).flat_map(|p| p.threads.iter().map(|t| ((t.0, t.1), t.2))).collect();
            if let Some((pt, ptimes, pthreads)) = &prev {
                let dt = now.duration_since(*pt).as_nanos() as f64 / 100.0;
                if dt > 0.0 {
                    if let (Some(i0), Some(i1)) = (ptimes.get(&0), times.get(&0)) {
                        s.cpu = Some((100.0 * (1.0 - (i1 - i0) as f64 / (dt * ncpu))).clamp(0.0, 100.0) as f32);
                    }
                    let busiest = threads
                        .iter()
                        .filter_map(|(k, v)| pthreads.get(k).map(|p| (v - p) as f64 / dt * 100.0))
                        .fold(None, |a: Option<f64>, x| Some(a.map_or(x, |a| a.max(x))));
                    if let Some(b) = busiest {
                        s.thread = Some(b.clamp(0.0, 100.0) as f32);
                        ctx.has_threads = true;
                    }
                    // FX's own cost. Only processes seen in both snapshots count.
                    let fam = crate::procs::own_family(procs, me);
                    let used: i64 = fam.iter().filter_map(|p| ptimes.get(&p.pid).map(|b| (p.cpu_time - b).max(0))).sum();
                    ctx.fx_cpu_sum += used as f64 / (dt * ncpu) * 100.0;
                    ctx.fx_samples += 1;
                    ctx.fx_mem_peak = ctx.fx_mem_peak.max(fam.iter().map(|p| p.working_set).sum());
                    if count_bg {
                        for p in procs {
                            let name = names.get(&p.pid).cloned().unwrap_or_default();
                            if alive.contains(&p.pid) || p.pid == me || name == my_name || is_system(p.pid, &name) {
                                continue;
                            }
                            if let Some(before) = ptimes.get(&p.pid) {
                                let pct = (p.cpu_time - before) as f64 / (dt * ncpu) * 100.0;
                                if pct > 0.1 {
                                    bg_cpu_now.push((p.name.clone(), pct));
                                    if !fam.iter().any(|f| f.pid == p.pid) {
                                        top_cand.push((p.name.clone(), pct));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            prev = Some((now, times, threads));
        }

        // ---- graphics card ----
        let cs = counters.as_mut().map(|c| c.sample()).unwrap_or_default();
        let mut bg_gpu_now: Vec<(String, f64)> = Vec::new();
        match &cs.engines {
            // No GPU data: judge on processor only. If the PC normally has GPU
            // data, this is a hiccup; carry the previous tick's state.
            None => s.rendering = !ctx.has_gpu || samples.last().is_some_and(|p| p.rendering),
            Some(engs) => {
                let mut all: HashMap<(&str, u32), f32> = HashMap::new();
                let mut game: HashMap<(&str, u32), f32> = HashMap::new();
                for e in engs {
                    *all.entry((e.luid.as_str(), e.eng)).or_default() += e.util;
                    if alive.contains(&e.pid) {
                        *game.entry((e.luid.as_str(), e.eng)).or_default() += e.util;
                    }
                }
                let mut game_by_luid: HashMap<&str, f32> = HashMap::new();
                for ((l, _), v) in &game {
                    let x = game_by_luid.entry(l).or_default();
                    *x = x.max(*v);
                }
                for (l, v) in &game_by_luid {
                    *luid_weight.entry(l.to_string()).or_default() += *v as f64;
                }
                // The adapter the game draws on, judged over the whole session.
                ctx.game_luid = luid_weight.iter().filter(|(_, w)| **w > 0.0).max_by(|a, b| a.1.total_cmp(b.1)).map(|(l, _)| l.clone());
                if let Some(gl) = ctx.game_luid.as_deref() {
                    s.gpu = all.iter().filter(|((l, _), _)| *l == gl).map(|(_, v)| *v).reduce(f32::max).map(|v| v.min(100.0));
                    s.rendering = game_by_luid.get(gl).is_some_and(|v| *v >= 1.0);
                    if let Some((_, used)) = cs.vram_used.iter().find(|(l, _)| l == gl) {
                        if let Some(a) = ctx.adapters.iter().find(|a| a.luid == gl).filter(|a| a.dedicated_bytes > 0) {
                            s.vram = Some((*used as f64 / a.dedicated_bytes as f64 * 100.0).min(100.0) as f32);
                        }
                    }
                    s.shared_vram = cs.shared_vram.iter().find(|(l, _)| l == gl).map(|(_, used)| (*used as f64 / (1024.0 * 1024.0)) as f32);
                    if count_bg {
                        let mut per_pid: HashMap<u32, f32> = HashMap::new();
                        for e in engs.iter().filter(|e| e.luid == gl && !alive.contains(&e.pid) && e.pid != me) {
                            let x = per_pid.entry(e.pid).or_default();
                            *x = x.max(e.util);
                        }
                        for (pid, v) in per_pid {
                            let name = names.get(&pid).cloned().unwrap_or_default();
                            if v > 0.1 && !is_system(pid, &name) && name != my_name {
                                let display = snap.as_ref().and_then(|ps| ps.iter().find(|p| p.pid == pid)).map(|p| p.name.clone()).unwrap_or(name);
                                bg_gpu_now.push((display, v as f64));
                            }
                        }
                    }
                }
            }
        }
        s.disk = cs.disk_busy;
        s.perf_limit = cs.perf_limit;
        s.dpc = cs.dpc;
        s.hard_faults = cs.hard_faults;

        // ---- memory, input, power ----
        if let Some((total, avail)) = crate::procs::memory() {
            s.ram = Some(((total - avail.min(total)) as f64 / total as f64 * 100.0) as f32);
        }
        let now_pads = sys::controller_packets();
        if now_pads != pads {
            pads = now_pads;
            last_pad = now;
        }
        s.idle = sys::idle_ms() >= AFK_MS && now.duration_since(last_pad).as_millis() as u64 >= AFK_MS;
        s.battery = win::on_battery();
        if wifi_at.is_none_or(|t| now.duration_since(t) >= WIFI_REFRESH) {
            if wifi.as_ref().map(|p| p.guid) != crate::wifi::route_guid() {
                wifi = crate::wifi::Probe::open(true);
            }
            wifi_at = Some(now);
        }
        s.wifi = wifi.as_mut().and_then(|p| p.read());
        s.scan_hold = s.wifi.is_some() && super::wifihold::held_for(ctx.item_id);
        s.net = lane.as_ref().and_then(|l| l.read());
        net_recent.push_back(s.net);
        if net_recent.len() > LIVE_NET_S {
            net_recent.pop_front();
        }
        s.frames = tap.drain(&alive);
        s.pres = std::mem::take(&mut tap.presented);
        s.rendering |= !s.frames.is_empty();
        recent.push_back(s.frames.clone());
        if recent.len() > 2 {
            recent.pop_front();
        }

        // The first tick after the game appears has no earlier snapshot to
        // compare with; skip it rather than record a half sample.
        if s.cpu.is_some() || snap.is_none() {
            // Per program, not per process, so multi-process apps aren't understated.
            let mut by_name: HashMap<&str, f64> = HashMap::new();
            for (n, v) in &top_cand {
                *by_name.entry(n.as_str()).or_default() += v;
            }
            s.top_bg = by_name.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|(n, v)| (n.to_string(), v as f32));
            if count_bg && s.rendering {
                ctx.bg_samples += 1;
                if snap.is_some() {
                    ctx.apps.add(names.values().map(String::as_str));
                }
                for (n, v) in bg_cpu_now {
                    *ctx.bg_cpu.entry(n).or_default() += v;
                }
                for (n, v) in bg_gpu_now {
                    *ctx.bg_gpu.entry(n).or_default() += v;
                }
            }
            samples.push(s.clone());
        }

        let measured = samples.iter().filter(|x| x.t >= WARMUP_S && x.rendering && x.in_front && !x.idle).count();
        // The game build is filled in once its program is found, so this can
        // change from none to "game" during the session.
        let warm_up = prev_fp.as_ref().zip(ctx.fingerprint.as_ref()).and_then(|(a, b)| super::proof::warm_up_fp(a, b));
        let net_now = live_net(net_recent.make_contiguous());
        set_live(act, |l| {
            l.net = net_now;
            l.warm_up = warm_up;
            l.phase = if warm { "measuring".into() } else { "warming".into() };
            l.measured_s = measured as u32;
            l.gpu = s.gpu;
            l.cpu = s.cpu;
            l.thread = s.thread;
            l.in_front = s.in_front;
            l.idle = s.idle;
            l.fps = frames::fps_of(&recent.iter().flatten().copied().collect::<Vec<u16>>()).map(|f| f.round());
            l.wifi = s.wifi.is_some();
            l.scan_hold = s.scan_hold;
        });
        maybe_emit_live(app, act, &mut live_at);

        if checkpoint_at.elapsed() >= CHECKPOINT_EVERY && samples.iter().any(|x| x.t >= WARMUP_S) {
            checkpoint_at = Instant::now();
            ctx.session_s = fs.elapsed().as_secs() as u32;
            ctx.auto = act.auto.load(Ordering::SeqCst);
            report_id = save(&st, report_id, &build_report(&ctx, &samples, true)).ok().or(report_id);
            *act.checkpoint.lock().unwrap_or_else(|e| e.into_inner()) = report_id;
        }

        // Reopen the counters now and then so new GPU engine instances are
        // picked up; done after sampling so the next tick has a full interval.
        if counters_at.elapsed() >= COUNTER_REOPEN {
            // Keep the old query if reopening fails.
            if let Some(c) = sys::Counters::open(drive).filter(|c| c.has_gpu() || !ctx.has_gpu) {
                counters = Some(c);
            }
            counters_at = Instant::now();
        }
        sleep_rest(tick_start);
    }

    let Some(fs) = first_seen else {
        let why = act.failed.lock().unwrap_or_else(|e| e.into_inner()).clone();
        return done(None, Some(why.unwrap_or_else(|| "Check cancelled before the game started.".into())));
    };
    ctx.session_s = last_alive.duration_since(fs).as_secs() as u32;
    // Decided once, under the same lock start() takes, so a check started
    // now can't take over a session whose report is about to be dropped.
    ctx.auto = {
        let _g = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        act.ending.store(true, Ordering::SeqCst);
        act.auto.load(Ordering::SeqCst)
    };
    let mut report = build_report(&ctx, &samples, false);
    // WoW saves the companion addon's numbers when the player logs out,
    // which is before the game closes. Only loads that ended during this
    // session count.
    let until = now_unix();
    let began = until - fs.elapsed().as_secs() as i64;
    (report.addons, report.places) = crate::wow_addon::session(item, began - 60, until + 60, began, (until - began).max(0) as u32);
    // WoW writes Config.wtf on exit, so this is what the session ran at.
    report.game_settings = crate::wow_config::read(item);
    let past = reports(&st).unwrap_or_default();
    if let Some(now) = &report.game_settings {
        let prev = past
            .iter()
            .filter(|r| r.item_id == item.id && !r.partial && r.game_settings.is_some())
            .max_by_key(|r| r.created_at)
            .and_then(|r| r.game_settings.clone());
        let what = prev.as_ref().map(|p| crate::wow_config::changed(p, now)).unwrap_or_default();
        if !what.is_empty() {
            report.notes.push(format!(
                "Graphics settings changed since the last session ({}). Sessions at the old settings don't count toward this game's normal range.",
                crate::wow_config::list(&what)
            ));
        }
    }
    // A background session that can't teach anything (too short, no frame
    // timing) isn't kept, so quick launches don't fill the list.
    // Compared with the last full session (warm-ups included, so only the
    // first session after an update is one). A session too short to count
    // isn't tagged; the next full one is.
    if super::proof::played(&report) {
        let prev = past.iter().filter(|r| r.item_id == item.id && Some(r.id) != report_id && super::proof::played(r)).max_by_key(|r| r.created_at);
        report.warm_up = prev.and_then(|p| super::proof::warm_up(p, &report));
    }
    if let Some(w) = &report.warm_up {
        let what = match w.as_str() {
            "driver" => "your graphics driver was updated",
            "game" => "the game was updated",
            _ => "your graphics driver and the game were updated",
        };
        report.notes.push(format!(
            "First session since {what}. Games rebuild their shader caches then, so it often stutters more than usual. It doesn't count toward this game's normal range or \"Did it help?\"."
        ));
    }
    // Warm-ups are kept (the next session must compare with them).
    if ctx.auto && !super::proof::played(&report) {
        if let Some(id) = report_id {
            let _ = st.db.delete_perf_report(id);
        }
        // A panic past here must not delete a report that was kept.
        *act.checkpoint.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let why = if report.stats.frames.is_none() {
            format!("{} wasn't measured because no frame timing was recorded.", item.name)
        } else {
            format!("{} was measured for under 3 minutes, so that session wasn't kept.", item.name)
        };
        return done(None, Some(why));
    }
    match save(&st, report_id, &report) {
        Ok(id) => {
            notice_changes(&st, &past, &report, report_id);
            let msg = ended_by_cap.then(|| "The check stopped after 4 hours. Here's what it found.".to_string());
            done(Some(id), msg)
        }
        Err(e) => done(None, Some(format!("The check finished but couldn't be saved: {e}"))),
    }
}

/// Registers what changed since the last full sessions (driver, Windows,
/// game update, graphics settings, addons) so "Did it help?" can judge it.
/// Errors are ignored.
fn notice_changes(st: &AppState, past: &[Report], r: &Report, this: Option<i64>) {
    for n in super::proof::changes_since(past, r, this) {
        let _ = super::proof::record(&st.db, n.kind, &n.label, n.item_id, n.at);
    }
}

fn set_live(act: &Active, f: impl FnOnce(&mut LiveStatus)) {
    f(&mut act.live.lock().unwrap_or_else(|e| e.into_inner()));
}

fn maybe_emit_live(app: &AppHandle, act: &Active, at: &mut Instant) {
    if at.elapsed() >= LIVE_EVERY {
        *at = Instant::now();
        let l = act.live.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let _ = app.emit("perf-live", l);
    }
}

fn sleep_rest(tick_start: Instant) {
    if let Some(rest) = TICK.checked_sub(tick_start.elapsed()) {
        std::thread::sleep(rest);
    }
}

fn save(st: &AppState, id: Option<i64>, r: &Report) -> anyhow::Result<i64> {
    let data = serde_json::to_string(r)?;
    st.db.save_perf_report(id, r.item_id, r.created_at, &data, KEEP_REPORTS)
}

pub fn reports(st: &AppState) -> anyhow::Result<Vec<Report>> {
    Ok(st
        .db
        .perf_reports()?
        .into_iter()
        .filter_map(|(id, data)| {
            let mut r: Report = serde_json::from_str(&data).ok()?;
            r.id = id;
            r.frames_v = frames_version(&r);
            Some(r)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn smp(t: f32, gpu: Option<f32>, thread: Option<f32>, cpu: f32) -> Sample {
        Sample { t, in_front: true, rendering: true, gpu, thread, cpu: Some(cpu), ..Default::default() }
    }

    #[test]
    fn regimes_group_counted_seconds_by_what_limited_them() {
        // 80 graphics-limited seconds at 100 FPS, 40 processor-limited at
        // 50 FPS, 30 capped at 60 FPS, one uncounted graphics second at 10 FPS.
        let mut samples: Vec<Sample> = (0..151)
            .map(|i| {
                let (mut s, ms) = match i {
                    0..80 => (smp(i as f32, Some(95.0), Some(50.0), 40.0), 10.0),
                    80..120 => (smp(i as f32, Some(60.0), Some(95.0), 40.0), 20.0),
                    _ => (smp(i as f32, Some(40.0), Some(30.0), 20.0), 1000.0 / 60.0),
                };
                s.frames = vec![(ms * frames::UNIT) as u16; (1000.0 / ms) as usize];
                s
            })
            .collect();
        samples[150] = smp(150.0, Some(95.0), Some(50.0), 40.0);
        samples[150].frames = vec![(100.0 * frames::UNIT) as u16; 10];
        assert_eq!(classify(&samples[130]), Class::Capped);
        let counted: HashSet<usize> = (0..150).collect();
        let r = regimes(&samples, &counted);
        // Processor-limited time is under a minute, so it isn't its own kind;
        // "any" has graphics and processor seconds but not the capped ones.
        let got: Vec<(&str, u32)> = r.iter().map(|g| (g.kind.as_str(), g.seconds)).collect();
        assert_eq!(got, [("gpu", 80), ("any", 120)]);
        assert!((r[0].avg_fps - 100.0).abs() < 0.5, "{}", r[0].avg_fps);
        // 80 s at 100 FPS + 40 s at 50 FPS: 10,000 frames in 120 s.
        assert!((r[1].avg_fps - 83.3).abs() < 0.5, "{}", r[1].avg_fps);
        let counted: HashSet<usize> = (0..151).collect();
        assert_eq!(regimes(&samples, &counted)[0].seconds, 81);
    }

    #[test]
    fn old_reports_get_frame_version_by_date() {
        let mut r: Report = serde_json::from_value(serde_json::json!({
            "itemId": 1, "game": "G", "createdAt": FOLDED_SINCE - 1, "partial": false, "sessionS": 600, "measuredS": 600,
            "verdict": "gpu", "confidence": "high", "headline": "", "summary": "", "tips": [],
            "shares": {"gpu": 1.0, "cpu": 0.0, "capped": 0.0, "balanced": 0.0, "unknown": 0.0},
            "stats": {"cpuName": "", "gpuName": null, "avgGpu": null, "avgCpu": null, "avgThread": null, "peakVram": null, "peakRam": null},
            "findings": [], "notes": [], "timeline": []
        }))
        .unwrap();
        assert_eq!((r.frames_v, r.auto), (0, false));
        assert_eq!(frames_version(&r), 0);
        r.created_at = FOLDED_SINCE;
        assert_eq!(frames_version(&r), 2);
        assert!(frames_version(&r) < FRAMES_VERSION);
        r.frames_v = 3;
        assert_eq!(frames_version(&r), 3);
    }

    #[test]
    fn classifies_samples() {
        assert_eq!(classify(&smp(30.0, Some(97.0), Some(60.0), 30.0)), Class::Gpu);
        // GPU busy wins even when a thread spins at 100%.
        assert_eq!(classify(&smp(30.0, Some(95.0), Some(100.0), 30.0)), Class::Gpu);
        assert_eq!(classify(&smp(30.0, Some(60.0), Some(98.0), 25.0)), Class::Cpu);
        assert_eq!(classify(&smp(30.0, Some(60.0), Some(40.0), 95.0)), Class::Cpu);
        assert_eq!(classify(&smp(30.0, Some(45.0), Some(40.0), 20.0)), Class::Capped);
        assert_eq!(classify(&smp(30.0, Some(45.0), None, 20.0)), Class::Unknown);
        assert_eq!(classify(&smp(30.0, Some(80.0), Some(50.0), 30.0)), Class::Balanced);
        assert_eq!(classify(&smp(30.0, None, Some(99.0), 30.0)), Class::Cpu);
        assert_eq!(classify(&smp(30.0, None, Some(50.0), 30.0)), Class::Unknown);
    }

    #[test]
    fn verdict_rules() {
        let v = |gpu, cpu, capped, balanced, unknown| verdict(&Shares { gpu, cpu, capped, balanced, unknown }, 600).0;
        assert_eq!(verdict(&Shares { gpu: 1.0, ..Default::default() }, 119).0, "too_short");
        assert_eq!(v(0.8, 0.1, 0.0, 0.1, 0.0), "gpu");
        assert_eq!(v(0.35, 0.45, 0.1, 0.1, 0.0), "cpu");
        assert_eq!(v(0.1, 0.1, 0.7, 0.1, 0.0), "capped");
        assert_eq!(v(0.35, 0.35, 0.1, 0.2, 0.0), "mixed");
        assert_eq!(v(0.1, 0.1, 0.1, 0.1, 0.6), "unknown");
        assert_eq!(v(0.5, 0.1, 0.2, 0.2, 0.0), "gpu");
        assert_eq!(v(0.2, 0.2, 0.3, 0.3, 0.0), "mixed");
    }

    #[test]
    fn selection_skips_warmup_background_and_idle() {
        let mut v: Vec<Sample> = (0..300).map(|i| smp(i as f32, Some(95.0), Some(50.0), 30.0)).collect();
        for s in v.iter_mut().skip(100).take(40) {
            s.in_front = false;
        }
        for s in v.iter_mut().skip(200).take(30) {
            s.idle = true;
        }
        let (chosen, sel) = select(&v);
        assert_eq!(chosen.len(), 300 - 20 - 40 - 30);
        assert_eq!(sel.skipped_background, 40);
        assert_eq!(sel.skipped_idle, 30);
        assert!(!sel.fallback);

        // Mostly "idle" (controller Windows can't see): keep it all.
        let mut v: Vec<Sample> = (0..300).map(|i| smp(i as f32, Some(95.0), Some(50.0), 30.0)).collect();
        for s in v.iter_mut().skip(50) {
            s.idle = true;
        }
        let (chosen, sel) = select(&v);
        assert_eq!(chosen.len(), 280);
        assert!(!sel.idle_filtered);

        // Game almost never in front: fall back to background samples.
        let mut v: Vec<Sample> = (0..300).map(|i| smp(i as f32, Some(95.0), Some(50.0), 30.0)).collect();
        for s in v.iter_mut().skip(40) {
            s.in_front = false;
        }
        let (chosen, sel) = select(&v);
        assert_eq!(chosen.len(), 280);
        assert!(sel.fallback);

        // Menus with no rendering don't count.
        let v: Vec<Sample> = (0..300).map(|i| Sample { rendering: i % 2 == 0, ..smp(i as f32, Some(95.0), None, 30.0) }).collect();
        assert_eq!(select(&v).0.len(), 140);
    }

    #[test]
    fn wifi_scans_count_only_above_their_usual_rate() {
        use crate::wifi::Second;
        let on = |t: usize, scans: u32| Sample { wifi: Some(Second { rssi: Some(-65), retry: None, scans }), ..smp(t as f32, Some(50.0), Some(20.0), 10.0) };
        let counted: HashSet<usize> = (0..200).collect();
        // A search every 20 s; stutters right before half of them.
        let v: Vec<Sample> = (0..200).map(|t| on(t, (t % 20 == 10) as u32)).collect();
        let mut st = vec![0u32; 200];
        for t in (8..200).step_by(40) {
            st[t] = 1;
        }
        assert_eq!(scan_lift(&v, &counted, &st), 1.0);
        // Stutters spread evenly: about as near searches as any second.
        let st: Vec<u32> = (0..200).map(|t| (t % 3 == 0) as u32).collect();
        assert_eq!(scan_lift(&v, &counted, &st), 0.0);
        // Searches nearly all the time: nothing stands out.
        let v: Vec<Sample> = (0..200).map(|t| on(t, (t % 2 == 0) as u32)).collect();
        let mut st = vec![0u32; 200];
        st[50] = 1;
        assert_eq!(scan_lift(&v, &counted, &st), 0.0);
        // Not on Wi-Fi.
        let v: Vec<Sample> = (0..200).map(|t| smp(t as f32, Some(50.0), Some(20.0), 10.0)).collect();
        assert_eq!(scan_lift(&v, &counted, &st), 0.0);
    }

    #[test]
    fn downsamples_to_limit() {
        let v: Vec<Sample> = (0..1000).map(|i| smp(i as f32, Some(50.0), Some(20.0), 10.0)).collect();
        let counted: HashSet<usize> = (0..1000).collect();
        let pts = downsample(&v, &counted, &[], &[], 240);
        assert!(pts.len() <= 240 && pts.len() >= 200);
        assert_eq!(pts[0].gpu, Some(50));
        assert!(pts.iter().all(|p| p.counted));
        assert!(downsample(&[], &counted, &[], &[], 240).is_empty());
    }

    #[test]
    fn drift_needs_a_long_session_and_a_real_change() {
        let s = |ms: u16, limit: f32| Sample { t: 0.0, frames: vec![ms; 50], perf_limit: Some(limit), ram: Some(50.0), ..Default::default() };
        // 100 FPS for the first third, 80 for the last; the processor held back by 20 points more.
        let mut v: Vec<Sample> = (0..1000).map(|_| s(1000, 0.0)).collect();
        v.extend((0..500).map(|_| s(1250, 20.0)));
        let all: HashSet<usize> = (0..v.len()).collect();
        let d = drift(&v, &all).unwrap();
        assert!((d.fps_change + 0.2).abs() < 1e-4, "{}", d.fps_change);
        assert_eq!((d.perf_limit_up, d.ram_up, d.vram_up), (Some(20.0), None, None));
        // FPS rising names no cause.
        let mut up: Vec<Sample> = (0..1000).map(|_| s(1250, 0.0)).collect();
        up.extend((0..500).map(|_| s(1000, 20.0)));
        let d = drift(&up, &all).unwrap();
        assert!(d.fps_change > 0.2 && d.perf_limit_up.is_none());
        // Too short, or a small change: nothing.
        let short: HashSet<usize> = (0..800).collect();
        assert!(drift(&v[..800], &short).is_none());
        let flat: Vec<Sample> = (0..1500).map(|i| s(if i < 500 { 1000 } else { 1050 }, 0.0)).collect();
        assert!(drift(&flat, &all).is_none());
        // Uncounted seconds (menus, alt-tab) are left out.
        let first_only: HashSet<usize> = (0..1000).collect();
        assert!(drift(&v, &first_only).is_none());
    }

    fn ctx() -> Ctx {
        Ctx {
            item_id: 1,
            game: "Test".into(),
            cpu_name: "CPU".into(),
            adapters: vec![sys::Adapter { luid: "a".into(), name: "Big GPU".into(), dedicated_bytes: 8 << 30 }],
            game_luid: Some("a".into()),
            has_gpu: true,
            has_threads: true,
            monitor_hz: Some(144),
            ..Default::default()
        }
    }

    #[test]
    fn report_gpu_bound_with_findings() {
        let mut v: Vec<Sample> = (0..700).map(|i| smp(i as f32, Some(97.0), Some(55.0), 35.0)).collect();
        for s in v.iter_mut().skip(100).take(200) {
            s.vram = Some(98.0);
        }
        let mut c = ctx();
        c.bg_samples = 100;
        c.bg_cpu.insert("Discord.exe".into(), 800.0);
        c.bg_cpu.insert("tiny.exe".into(), 100.0);
        let r = build_report(&c, &v, false);
        assert_eq!(r.verdict, "gpu");
        assert_eq!(r.confidence, "high");
        assert!(r.findings.iter().any(|f| f.id == "vram_full" && f.important));
        let bg = r.findings.iter().find(|f| f.id == "background").expect("bg");
        assert!(bg.detail.contains("Discord") && !bg.detail.contains("tiny"));
        assert!(r.timeline.len() <= TIMELINE_POINTS);
        // Round-trips through the stored JSON.
        let back: Report = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(back, r);
    }

    #[test]
    fn report_wrong_gpu_and_short() {
        let mut c = ctx();
        c.adapters.push(sys::Adapter { luid: "igpu".into(), name: "Intel UHD".into(), dedicated_bytes: 128 << 20 });
        c.game_luid = Some("igpu".into());
        c.exe = Some(r"C:\Games\x.exe".into());
        let v: Vec<Sample> = (0..400).map(|i| smp(i as f32, Some(99.0), Some(40.0), 20.0)).collect();
        let r = build_report(&c, &v, false);
        assert_eq!(r.headline, "Your game used the wrong graphics chip");
        assert!(r.findings[0].steps.iter().any(|s| s.contains(r"C:\Games\x.exe")));

        let v: Vec<Sample> = (0..60).map(|i| smp(i as f32, Some(99.0), Some(40.0), 20.0)).collect();
        let r = build_report(&ctx(), &v, true);
        assert_eq!(r.verdict, "too_short");
        assert!(r.partial && r.notes[0].contains("didn't finish"));
    }

    #[test]
    fn report_sums_up_wifi_only_when_on_wifi() {
        use crate::wifi::Second;
        let v: Vec<Sample> = (0..400).map(|i| smp(i as f32, Some(55.0), Some(99.0), 30.0)).collect();
        let s = build_report(&ctx(), &v, false).stats;
        assert_eq!((s.wifi_signal, s.wifi_retry, s.wifi_searches), (None, None, None));
        let v: Vec<Sample> = (0..400)
            .map(|i| Sample { wifi: Some(Second { rssi: Some(-60 - (i % 3)), retry: (i % 2 == 0).then_some(5.0), scans: (i % 100 == 50) as u32 }), ..smp(i as f32, Some(55.0), Some(99.0), 30.0) })
            .collect();
        let s = build_report(&ctx(), &v, false).stats;
        assert_eq!(s.wifi_signal, Some(-61.0));
        assert_eq!(s.wifi_retry, Some(5.0));
        assert_eq!(s.wifi_searches, Some(4));
    }

    /// Waits are marked on the chart and the moments only when rare, and
    /// only with the network lane on for enough of the session.
    #[test]
    fn rare_waits_mark_points_and_moments() {
        use crate::netlane::Second as Net;
        let counted: HashSet<usize> = (0..120).collect();
        let net = |gap: Option<u32>| Some(Net { rtt_ms: Some(40), resends: Some(0), gap_ms: gap });
        let mut v: Vec<Sample> = (0..120).map(|i| Sample { net: net(Some(30)), ..smp(i as f32, Some(55.0), Some(50.0), 30.0) }).collect();
        // One 800 ms wait that ended at 60: covers 58.2 through 61, so seconds 59 to 61.
        v[60].net = net(Some(800));
        let w = rare_waits(&v, &counted);
        assert_eq!(w.len(), 1);
        assert_eq!((wait_at(&w, 58.0), wait_at(&w, 59.0), wait_at(&w, 61.0), wait_at(&w, 62.0)), (None, Some(800), Some(800), None));
        let pts = downsample(&v, &counted, &[], &w, 12);
        assert_eq!(pts.iter().filter(|p| p.wait).map(|p| p.t).collect::<Vec<_>>(), vec![50, 60]);
        // A stutter at 60 lands in it; the moment says so.
        v[60].frames = vec![1000, 9000];
        let mut st = vec![0u32; 120];
        st[60] = 1;
        let bb = blackbox::black_box(&v, &counted, &st, true, &w).unwrap();
        assert_eq!(bb.moments[0].wait_ms, Some(800));
        // Routine waits (one every 5 s covers well over 10% of seconds): none marked.
        let mut routine = v.clone();
        for i in (0..120).step_by(5) {
            routine[i].net = net(Some(400));
        }
        assert!(rare_waits(&routine, &counted).is_empty());
        // Too little of the session with the lane: none.
        let short: HashSet<usize> = (0..50).collect();
        assert!(rare_waits(&v, &short).is_empty());
        // Without the lane: none.
        let off: Vec<Sample> = v.iter().map(|s| Sample { net: None, ..s.clone() }).collect();
        assert!(rare_waits(&off, &counted).is_empty());
    }

    #[test]
    fn live_connection_line() {
        use crate::netlane::Second as Net;
        let net = |rtt: Option<u32>, gap: Option<u32>| Some(Net { rtt_ms: rtt, resends: None, gap_ms: gap });
        // Lane off, or nothing heard from the game: no line.
        assert_eq!(live_net(&[None, None]), None);
        assert_eq!(live_net(&[net(None, None); 40]), None);
        // Steady: the median of the last 10 round trips, no pause.
        let mut v: Vec<_> = (0..40).map(|i| net(Some(40 + i % 3), Some(30))).collect();
        assert_eq!(live_net(&v), Some(LiveNet { rtt_ms: Some(41), pause_ms: None, steady: true }));
        // A rare pause shows for a few seconds after it ended.
        v[38] = net(Some(41), Some(800));
        assert_eq!(live_net(&v).unwrap().pause_ms, Some(800));
        assert!(!live_net(&v).unwrap().steady);
        // Lane-off seconds still count as time: the pause isn't "just now".
        let mut off = v.clone();
        off.extend([None; LIVE_PAUSE_S]);
        assert_eq!(live_net(&off).unwrap().pause_ms, None);
        v.extend((0..LIVE_PAUSE_S).map(|_| net(Some(41), Some(30))));
        assert_eq!(live_net(&v).unwrap().pause_ms, None);
        assert!(live_net(&v).unwrap().steady);
        // Too little lane to judge, or pauses are routine: no pause shown,
        // and not called steady either.
        let short: Vec<_> = (0..20).map(|i| net(Some(40), Some(if i == 19 { 800 } else { 30 }))).collect();
        assert_eq!(live_net(&short), Some(LiveNet { rtt_ms: Some(40), pause_ms: None, steady: false }));
        let routine: Vec<_> = (0..40).map(|i| net(Some(40), Some(if i % 5 == 0 { 400 } else { 30 }))).collect();
        assert_eq!(live_net(&routine), Some(LiveNet { rtt_ms: Some(40), pause_ms: None, steady: false }));
    }

    /// Reports stored before slow-frame kinds and waits still load, and the
    /// new fields stay out of the JSON when empty.
    #[test]
    fn old_points_and_moments_still_load() {
        let p: Point = serde_json::from_value(serde_json::json!({"t": 10, "gpu": null, "thread": null, "cpu": null, "counted": true})).unwrap();
        assert!(!p.wait);
        assert!(serde_json::to_value(&p).unwrap().get("wait").is_none());
        let m: blackbox::Moment = serde_json::from_value(serde_json::json!({"t": 50, "stutters": 3, "worstMs": 88.0})).unwrap();
        assert_eq!((m.slow_frame, m.wait_ms), (None, None));
        let j = serde_json::to_value(&m).unwrap();
        assert!(j.get("slowFrame").is_none() && j.get("waitMs").is_none());
    }

    #[test]
    fn wifi_searches_are_matched_against_waits_for_game_data() {
        use crate::netlane::Second as Net;
        use crate::wifi::Second as Wifi;
        let counted: HashSet<usize> = (0..60).collect();
        let net = |gap: Option<u32>| Some(Net { rtt_ms: Some(40), resends: Some(0), gap_ms: gap });
        let wifi = |scans: u32| Some(Wifi { rssi: Some(-60), retry: None, scans });
        let mut v: Vec<Sample> = (0..60).map(|i| Sample { net: net(Some(30)), wifi: wifi(0), ..smp(i as f32, Some(55.0), Some(50.0), 30.0) }).collect();
        // A search at 10 inside a 2.5 s wait that ended at 12; one at 40
        // with no wait near it.
        v[10].wifi = wifi(1);
        v[12].net = net(Some(2500));
        v[40].wifi = wifi(2);
        let r = scan_shadow(&v, &counted).unwrap();
        // The wait covers 12 - 2.5 - 1 = 8.5 through 13: seconds 9 to 13.
        assert_eq!(r, ScanShadow { seconds: 60, stall_seconds: 5, scans: 3, scans_in_stall: 1 });
        // Times, not positions: with second 5 missing (a skipped tick) the
        // same wait covers the same seconds.
        let mut gap: Vec<Sample> = v.clone();
        gap.remove(5);
        let counted59: HashSet<usize> = (0..59).collect();
        assert_eq!(scan_shadow(&gap, &counted59).unwrap(), ScanShadow { seconds: 59, ..r });
        // A wait at the very start is clipped, not out of range.
        let mut early = v.clone();
        early[0].net = net(Some(5000));
        assert_eq!(scan_shadow(&early, &counted).unwrap().stall_seconds, 7);
        // A wait under STALL_MS isn't one.
        v[12].net = net(Some(STALL_MS - 1));
        assert_eq!(scan_shadow(&v, &counted).unwrap().scans_in_stall, 0);
        // Uncounted seconds are left out.
        assert_eq!(scan_shadow(&v, &(0..30).collect()).unwrap().seconds, 30);
        // Over Ethernet (no Wi-Fi readings) or without the lane: nothing.
        let wired: Vec<Sample> = v.iter().map(|s| Sample { wifi: None, ..s.clone() }).collect();
        assert_eq!(scan_shadow(&wired, &counted), None);
        let no_lane: Vec<Sample> = v.iter().map(|s| Sample { net: None, ..s.clone() }).collect();
        assert_eq!(scan_shadow(&no_lane, &counted), None);
    }

    #[test]
    fn report_sums_up_the_network_lane_only_when_it_ran() {
        use crate::netlane::Second;
        let v: Vec<Sample> = (0..400).map(|i| smp(i as f32, Some(55.0), Some(99.0), 30.0)).collect();
        let s = build_report(&ctx(), &v, false).stats;
        assert_eq!((s.net_rtt_ms, s.net_pause_ms, s.net_resends), (None, None, None));
        let v: Vec<Sample> = (0..400)
            .map(|i| Sample {
                net: Some(Second { rtt_ms: (i % 2 == 0).then_some(40 + i as u32 % 3), resends: (i % 2 == 0).then_some((i == 300) as u32), gap_ms: Some(if i == 250 { 1800 } else { 60 }) }),
                ..smp(i as f32, Some(55.0), Some(99.0), 30.0)
            })
            .collect();
        let s = build_report(&ctx(), &v, false).stats;
        assert_eq!(s.net_rtt_ms, Some(41.0));
        assert_eq!(s.net_pause_ms, Some(1800));
        assert_eq!(s.net_resends, Some(1));
    }

    #[test]
    fn report_cpu_bound_explains_task_manager() {
        let v: Vec<Sample> = (0..400).map(|i| smp(i as f32, Some(55.0), Some(99.0), 30.0)).collect();
        let r = build_report(&ctx(), &v, false);
        assert_eq!(r.verdict, "cpu");
        assert!(r.tips.iter().any(|t| t.contains("Task Manager")));
        assert!(r.tips.iter().any(|t| t.contains("Game boost")));
        let mut c = ctx();
        c.has_threads = false;
        assert_eq!(build_report(&c, &v, false).confidence, "low");
    }

    #[test]
    fn report_review_fixes() {
        // No GPU data: low confidence and no "graphics card has power to spare".
        let v: Vec<Sample> = (0..700).map(|i| smp(i as f32, None, Some(99.0), 30.0)).collect();
        let mut c = ctx();
        c.has_gpu = false;
        let r = build_report(&c, &v, false);
        assert_eq!(r.verdict, "cpu");
        assert_eq!(r.confidence, "low");
        assert!(!r.tips.iter().any(|t| t.contains("power to spare")));

        // CPU verdict with a fairly busy GPU: at most medium.
        let v: Vec<Sample> = (0..700).map(|i| smp(i as f32, Some(75.0), Some(99.0), 30.0)).collect();
        let r = build_report(&ctx(), &v, false);
        assert_eq!(r.verdict, "cpu");
        assert_eq!(r.confidence, "medium");
        assert!(r.tips.iter().any(|t| t.contains("FPS limit")));

        // Unknown verdict is never confident.
        let v: Vec<Sample> = (0..700).map(|i| smp(i as f32, Some(40.0), None, 20.0)).collect();
        let mut c = ctx();
        c.has_threads = true;
        let r = build_report(&c, &v, false);
        assert_eq!(r.verdict, "unknown");
        assert_eq!(r.confidence, "low");

        // Built-in graphics: tiny dedicated memory reads full, not reported.
        let mut c = ctx();
        c.adapters = vec![sys::Adapter { luid: "igpu".into(), name: "Intel UHD".into(), dedicated_bytes: 128 << 20 }];
        c.game_luid = Some("igpu".into());
        let v: Vec<Sample> = (0..400).map(|i| Sample { vram: Some(100.0), ..smp(i as f32, Some(97.0), Some(40.0), 20.0) }).collect();
        assert!(!build_report(&c, &v, false).findings.iter().any(|f| f.id == "vram_full"));

        // Wrong GPU replaces the summary too.
        c.adapters.push(sys::Adapter { luid: "a".into(), name: "Big GPU".into(), dedicated_bytes: 8 << 30 });
        let r = build_report(&c, &v, false);
        assert!(r.summary.contains("built-in graphics chip") && !r.summary.contains("flat out"));

        // Never saw the game on the GPU: a distinct message.
        let mut c = ctx();
        c.game_luid = None;
        c.session_s = 300;
        let v: Vec<Sample> = (0..300).map(|i| Sample { rendering: false, ..smp(i as f32, Some(5.0), Some(10.0), 5.0) }).collect();
        assert!(build_report(&c, &v, false).headline.contains("couldn't see"));

        // Quitting seconds in is "too short", not "wrong install folder".
        let v: Vec<Sample> = (0..10).map(|i| Sample { rendering: false, ..smp(i as f32, Some(5.0), Some(10.0), 5.0) }).collect();
        let mut c = ctx();
        c.game_luid = None;
        c.session_s = 10;
        assert_eq!(build_report(&c, &v, false).headline, "Not enough gameplay to tell yet");

        // A mixed result is never "high".
        let v: Vec<Sample> = (0..700)
            .map(|i| if i % 2 == 0 { smp(i as f32, Some(97.0), Some(40.0), 30.0) } else { smp(i as f32, Some(60.0), Some(99.0), 30.0) })
            .collect();
        let r = build_report(&ctx(), &v, false);
        assert_eq!(r.verdict, "mixed");
        assert_ne!(r.confidence, "high");
    }

    #[test]
    fn fallback_drops_minority_idle() {
        let mut v: Vec<Sample> = (0..300).map(|i| smp(i as f32, Some(95.0), Some(50.0), 30.0)).collect();
        for s in v.iter_mut().skip(40) {
            s.in_front = false;
        }
        for s in v.iter_mut().skip(250) {
            s.idle = true;
        }
        let (chosen, sel) = select(&v);
        assert!(sel.fallback && sel.idle_filtered);
        assert_eq!(chosen.len(), 230);
        assert_eq!(sel.skipped_idle, 50);
    }
}
