//! Proof of fix: did a change actually help?
//!
//! When a fix is applied (a Health fix or game boost), it's recorded with the
//! time. Performance checks before and after it are compared on frame timing:
//! average FPS, 1% lows and frames over 50 ms. A change has to beat the normal
//! session-to-session wobble of that game, over at least `MIN_AFTER` sessions,
//! before it's called better or worse.
//! Undo is offered for "worse" results but never done automatically.
//! Changes FX didn't make (a driver, Windows or game update, the game's
//! settings, addons) are noticed between sessions and judged the same way.

use serde::{Deserialize, Serialize};

use super::perfcheck::{frames::FrameStats, Regime, Report};
use crate::db::Db;

const KEY: &str = "module.proof.experiments";
/// Sessions shorter than this (counted gameplay) aren't compared.
pub const MIN_MEASURED_S: u32 = 180;
/// How many sessions on each side are compared (medians).
const PER_SIDE: usize = 3;
/// Sessions after a change needed before it's judged: one session alone is
/// too easily a good or bad day.
pub const MIN_AFTER: usize = 2;
/// Changes FX makes that can be judged (and undone).
pub const TRACKED: &[&str] = &["gamemode", "gamedvr", "gpupref", "boost", "fso"];
/// Changes FX notices on its own between sessions. Judged the same way, but
/// FX didn't make them, so it can't undo them.
pub const NOTICED: &[&str] = &["noticed_driver", "noticed_windows", "noticed_game", "noticed_settings", "noticed_addons", "noticed_apps"];

/// What else about the PC could explain a difference.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Fingerprint {
    pub gpu_driver: String,
    pub display: String,
    pub power_plan: String,
    /// The game's programs as `name=size-modified` pairs (file name only,
    /// never the folder), so a game update can be noticed. Empty in older
    /// reports and when unknown.
    #[serde(default)]
    pub game_build: String,
    /// Windows build and update number, e.g. "26200.7171". Empty in older
    /// reports.
    #[serde(default)]
    pub windows: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Experiment {
    pub id: i64,
    /// Health fix id, "boost", or one of `NOTICED`.
    pub fix: String,
    pub label: String,
    /// The game, for per-game changes (boost).
    pub item_id: Option<i64>,
    pub applied_at: i64,
    pub undone_at: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub avg_fps: f32,
    pub low1_fps: f32,
    /// Frames of 50 ms or more, a minute.
    pub hitches_per_min: f32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GameResult {
    pub item_id: i64,
    pub game: String,
    /// "helped" | "no_change" | "worse" | "not_enough"
    pub verdict: String,
    pub before_n: usize,
    pub after_n: usize,
    pub before: Option<Metrics>,
    pub after: Option<Metrics>,
    /// Plain-language one-liner.
    pub text: String,
    pub caveat: Option<String>,
    /// Reports counted as "after", so the report view can mention the result.
    pub after_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExperimentResult {
    pub experiment: Experiment,
    /// Worst-first summary over the games: "worse" > "helped" > "no_change" > "not_enough".
    pub verdict: String,
    pub games: Vec<GameResult>,
    /// Undo is possible (the fix is still in effect).
    pub can_undo: bool,
}

pub fn label(fix: &str) -> &'static str {
    match fix {
        "gamemode" => "Turned on Game Mode",
        "gamedvr" => "Turned off background recording",
        "gpupref" => "Set games to use the fast graphics card",
        _ => "Change",
    }
}

// ---------- storage ----------

/// Serializes the read-modify-write of the stored list.
static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn load(db: &Db) -> Vec<Experiment> {
    db.get_setting(KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn store(db: &Db, v: &[Experiment]) -> anyhow::Result<()> {
    db.set_setting(KEY, &serde_json::to_string(v)?)
}

/// Records that `fix` was just applied (or noticed). Anything not in
/// `TRACKED` or `NOTICED` is ignored.
/// Returns the new comparison's id.
pub fn record(db: &Db, fix: &str, label: &str, item_id: Option<i64>, now: i64) -> anyhow::Result<Option<i64>> {
    if !TRACKED.contains(&fix) && !NOTICED.contains(&fix) {
        return Ok(None);
    }
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut v = load(db);
    // Re-applying the same change starts a fresh comparison.
    v.retain(|e| !(e.fix == fix && e.item_id == item_id && e.undone_at.is_none()));
    let id = v.iter().map(|e| e.id).max().unwrap_or(0) + 1;
    v.push(Experiment { id, fix: fix.into(), label: label.into(), item_id, applied_at: now, undone_at: None });
    // Keep the list short: drop finished ones first, then the oldest
    // noticed changes (they come often), so the user's fixes stay.
    while v.len() > 20 {
        let i = v
            .iter()
            .position(|e| e.undone_at.is_some())
            .or_else(|| v.iter().position(|e| NOTICED.contains(&e.fix.as_str())))
            .unwrap_or(0);
        v.remove(i);
    }
    store(db, &v)?;
    Ok(Some(id))
}

/// Marks the open experiment for this change as undone (also when undone
/// from Health or the game's settings).
pub fn mark_undone(db: &Db, fix: &str, item_id: Option<i64>, now: i64) -> anyhow::Result<()> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut v = load(db);
    let mut changed = false;
    for e in v.iter_mut().filter(|e| e.fix == fix && e.item_id == item_id && e.undone_at.is_none()) {
        e.undone_at = Some(now);
        changed = true;
    }
    if changed {
        store(db, &v)?;
    }
    Ok(())
}

pub fn dismiss(db: &Db, id: i64) -> anyhow::Result<()> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut v = load(db);
    v.retain(|e| e.id != id);
    store(db, &v)
}

// ---------- comparison (pure, unit-tested) ----------

fn median(mut v: Vec<f32>) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f32::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

fn metrics(rs: &[&Report]) -> Option<Metrics> {
    let f: Vec<_> = rs.iter().filter_map(|r| r.stats.frames.as_ref()).collect();
    (!f.is_empty()).then(|| Metrics {
        avg_fps: median(f.iter().map(|x| x.avg_fps).collect()),
        low1_fps: median(f.iter().map(|x| x.low1_fps).collect()),
        hitches_per_min: median(f.iter().map(|x| x.over50_per_min.unwrap_or(0.0)).collect()),
    })
}

/// A full session with frame timing, counted the current way. Reports
/// counted before double presents were folded don't qualify.
pub fn played(r: &Report) -> bool {
    !r.partial && r.measured_s >= MIN_MEASURED_S && r.stats.frames.is_some() && r.frames_v >= super::perfcheck::FRAMES_VERSION
}

/// A session that counts for comparisons and for learning a game's normal
/// range: played, and not a warm-up right after an update.
pub fn usable(r: &Report) -> bool {
    played(r) && r.warm_up.is_none()
}

/// A token for one of the game's programs: its file name and its size and
/// modified time. Only file metadata is read (like the install-folder scan);
/// the file isn't opened.
pub fn exe_token(path: &str) -> Option<(String, String)> {
    let p = std::path::Path::new(path);
    let name = p.file_name()?.to_string_lossy().to_lowercase();
    let m = std::fs::metadata(p).ok()?;
    let at = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some((name, format!("{}-{at}", m.len())))
}

/// True when a program present in both lists changed. Programs seen in only
/// one session (helpers, crash reporters) don't count.
fn build_changed(a: &str, b: &str) -> bool {
    let pairs = |s: &str| -> std::collections::HashMap<String, String> {
        s.split(';').filter_map(|p| p.split_once('=')).map(|(n, t)| (n.to_string(), t.to_string())).collect()
    };
    let (a, b) = (pairs(a), pairs(b));
    a.iter().any(|(n, t)| b.get(n).is_some_and(|u| u != t))
}

/// Why a session is a warm-up: the first full session after a graphics
/// driver or game update, while shader caches rebuild and it stutters more.
/// "driver", "game" or "driver_game"; None when nothing changed or unknown.
pub fn warm_up(prev: &Report, r: &Report) -> Option<String> {
    let (Some(a), Some(b)) = (&prev.fingerprint, &r.fingerprint) else { return None };
    warm_up_fp(a, b)
}

/// `warm_up` for two fingerprints, so the live card gives the same answer
/// before the report exists.
pub fn warm_up_fp(a: &Fingerprint, b: &Fingerprint) -> Option<String> {
    let driver = !new_drivers(&a.gpu_driver, &b.gpu_driver).is_empty();
    let game = build_changed(&a.game_build, &b.game_build);
    match (driver, game) {
        (true, true) => Some("driver_game".into()),
        (true, false) => Some("driver".into()),
        (false, true) => Some("game".into()),
        _ => None,
    }
}

/// Driver versions in `b` that replaced ones in `a`. Replaced, not only
/// added or removed: a virtual display adapter (streaming, VR, remote
/// desktop) coming or going isn't an update. Empty when unknown.
fn new_drivers(a: &str, b: &str) -> Vec<String> {
    let set = |s: &str| s.split(',').filter(|v| !v.is_empty()).map(str::to_string).collect::<std::collections::BTreeSet<_>>();
    let (da, db) = (set(a), set(b));
    if da.difference(&db).next().is_none() {
        return Vec::new();
    }
    db.difference(&da).cloned().collect()
}

/// PC-wide changes since `prev`, the last full session of any game, as
/// (kind, label). A value unknown on either side is never a change (older
/// reports have no Windows build).
pub fn noticed_pc(prev: &Report, r: &Report) -> Vec<(&'static str, String)> {
    let (Some(a), Some(b)) = (&prev.fingerprint, &r.fingerprint) else { return Vec::new() };
    let mut out = Vec::new();
    let drivers = new_drivers(&a.gpu_driver, &b.gpu_driver);
    if !drivers.is_empty() {
        out.push(("noticed_driver", format!("Graphics driver updated ({})", drivers.join(", "))));
    }
    if !a.windows.is_empty() && !b.windows.is_empty() && a.windows != b.windows {
        out.push(("noticed_windows", format!("Windows updated (build {})", b.windows)));
    }
    out
}

/// Changes to one game since `prev`, its last full session: the game's
/// programs and its graphics settings (addons: `noticed_addons`).
pub fn noticed_game(prev: &Report, r: &Report) -> Vec<(&'static str, String)> {
    let game = &r.game;
    let mut out = Vec::new();
    if let (Some(a), Some(b)) = (&prev.fingerprint, &r.fingerprint) {
        if build_changed(&a.game_build, &b.game_build) {
            out.push(("noticed_game", format!("{game} was updated")));
        }
    }
    if let (Some(a), Some(b)) = (&prev.game_settings, &r.game_settings) {
        let what = crate::wow_config::changed(a, b);
        if !what.is_empty() {
            out.push(("noticed_settings", format!("Changed {game}'s graphics settings ({})", crate::wow_config::list(&what))));
        }
    }
    out
}

/// Addons added or removed between `older` and `prev`, the game's two
/// sessions before `r`, once `r` shows the new set held. Addons are chosen
/// per character, so one session on another character isn't a change; two
/// in a row on it still reads as one. The change dates from `prev`.
pub fn noticed_addons(older: &Report, prev: &Report, r: &Report) -> Option<String> {
    let set = |x: &Report| x.addons.as_ref().filter(|a| a.profiler_on && !a.loaded.is_empty()).map(|a| a.loaded.clone());
    let (o, p, n) = (set(older)?, set(prev)?, set(r)?);
    if !uncovered(&n, &p).is_empty() || !uncovered(&p, &n).is_empty() {
        return None;
    }
    let (added, removed) = (uncovered(&p, &o), uncovered(&o, &p));
    let mut parts = Vec::new();
    if !added.is_empty() {
        parts.push(format!("added {}", crate::wow_config::list(&added)));
    }
    if !removed.is_empty() {
        parts.push(format!("removed {}", crate::wow_config::list(&removed)));
    }
    (!parts.is_empty()).then(|| format!("Addons changed in {}: {}", r.game, parts.join("; ")))
}

/// Known apps (`perfcheck::apps`) closed or newly running beside the game
/// between `older` and `prev`, once `r` had the same apps: Discord open one
/// evening isn't a change. The change dates from `prev`.
pub fn noticed_apps(older: &Report, prev: &Report, r: &Report) -> Option<String> {
    let (Some(o), Some(p), Some(n)) = (&older.apps, &prev.apps, &r.apps) else { return None };
    if p != n {
        return None;
    }
    fn diff<'a>(a: &'a [String], b: &[String]) -> Vec<&'a str> {
        a.iter().filter(|x| !b.contains(x)).map(String::as_str).collect()
    }
    let (closed, opened) = (diff(o, p), diff(p, o));
    let mut parts = Vec::new();
    if !closed.is_empty() {
        parts.push(format!("{} closed", crate::wow_config::list(&closed)));
    }
    if !opened.is_empty() {
        parts.push(format!("{} running", crate::wow_config::list(&opened)));
    }
    (!parts.is_empty()).then(|| format!("Played {} with {}", r.game, parts.join(" and ")))
}

/// A change noticed at the end of a session.
#[derive(Debug, PartialEq)]
pub struct Noticed {
    pub kind: &'static str,
    pub label: String,
    /// None for PC-wide changes.
    pub item_id: Option<i64>,
    /// When it took effect: the start of the first session that had it.
    pub at: i64,
}

/// Everything that changed since the last full sessions in `past`, for the
/// full session `r` (`this`: r's own checkpoint row, skipped). PC-wide
/// changes compare with the last full session of any game, the rest with
/// this game's.
pub fn changes_since(past: &[Report], r: &Report, this: Option<i64>) -> Vec<Noticed> {
    if !played(r) {
        return Vec::new();
    }
    let mut earlier: Vec<&Report> = past.iter().filter(|p| Some(p.id) != this && p.created_at < r.created_at && played(p)).collect();
    earlier.sort_by_key(|p| std::cmp::Reverse(p.created_at));
    let mut out = Vec::new();
    if let Some(p) = earlier.first() {
        out.extend(noticed_pc(p, r).into_iter().map(|(kind, label)| Noticed { kind, label, item_id: None, at: r.created_at }));
    }
    let game: Vec<&Report> = earlier.iter().copied().filter(|p| p.item_id == r.item_id).take(2).collect();
    if let Some(p) = game.first() {
        out.extend(noticed_game(p, r).into_iter().map(|(kind, label)| Noticed { kind, label, item_id: Some(r.item_id), at: r.created_at }));
    }
    if let [p, older] = game[..] {
        if let Some(label) = noticed_addons(older, p, r) {
            out.push(Noticed { kind: "noticed_addons", label, item_id: Some(r.item_id), at: p.created_at });
        }
        if let Some(label) = noticed_apps(older, p, r) {
            out.push(Noticed { kind: "noticed_apps", label, item_id: Some(r.item_id), at: p.created_at });
        }
    }
    out
}

/// Addons in `xs` with nothing like them in `other`. WoW loads some addons
/// only when needed (a dungeon module, an options panel), so an addon counts
/// as present when one shares the start of its name ("WeakAuras" /
/// "WeakAurasOptions") or its first part ("DBM-Core" / "DBM-Party-...").
/// Blizzard's own addons are skipped. Known limit: a new addon whose name
/// starts like an installed one ("AtlasLoot" next to "Atlas") isn't noticed.
fn uncovered<'a>(xs: &'a [String], other: &[String]) -> Vec<&'a str> {
    let head = |s: &str| s.split(['-', '_', ' ']).next().unwrap_or("").to_string();
    let other: Vec<String> = other.iter().map(|o| o.to_lowercase()).collect();
    xs.iter()
        .filter(|x| {
            let n = x.to_lowercase();
            let h = head(&n);
            !n.starts_with("blizzard_")
                && !other.iter().any(|o| {
                    (o.len() >= 3 && n.starts_with(o.as_str())) || (n.len() >= 3 && o.starts_with(n.as_str())) || (h.len() >= 3 && h == head(o))
                })
        })
        .map(String::as_str)
        .collect()
}

/// The normal session-to-session wobble of one game, per measure. A change
/// has to go beyond it to count as better or worse.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Floor {
    /// Fraction of average FPS.
    pub fps: f32,
    /// Fraction of the 1% low.
    pub low: f32,
    /// Frames over 50 ms a minute (absolute).
    pub hitch: f32,
    /// FPS varies more than the cap, so only big changes show up.
    pub wide: bool,
}

const FPS_BAND: (f32, f32) = (0.03, 0.25);
const LOW_BAND: (f32, f32) = (0.045, 0.40);

/// 2 × sample standard deviation. Not the median absolute deviation: with a
/// few sessions that collapses toward 0 whenever two of them happen to match
/// (80, 96, 80 FPS gave 0.5%).
fn spread(v: &[f32]) -> f32 {
    let n = v.len() as f32;
    if n < 2.0 {
        return 0.0;
    }
    let mean = v.iter().sum::<f32>() / n;
    2.0 * (v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / (n - 1.0)).sqrt()
}

/// `spread` relative to the median.
fn rel_spread(v: &[f32]) -> f32 {
    let m = median(v.to_vec());
    if m <= 0.0 {
        return f32::INFINITY;
    }
    spread(v) / m
}

/// The game's normal range from its recent sessions, or None while there are
/// fewer than `LEARN_SESSIONS`: comparing before then would call ordinary
/// ups and downs a change.
pub fn noise_floor(history: &[&Report]) -> Option<Floor> {
    let f: Vec<_> = history.iter().rev().take(LEARN_WINDOW).filter_map(|r| r.stats.frames.as_ref()).filter(|f| f.avg_fps > 0.0).collect();
    if f.len() < LEARN_SESSIONS {
        return None;
    }
    let fps = rel_spread(&f.iter().map(|x| x.avg_fps).collect::<Vec<_>>());
    let low = rel_spread(&f.iter().map(|x| x.low1_fps).collect::<Vec<_>>());
    let hitches: Vec<f32> = f.iter().map(|x| x.over50_per_min.unwrap_or(0.0)).collect();
    Some(Floor {
        fps: fps.clamp(FPS_BAND.0, FPS_BAND.1),
        low: low.clamp(LOW_BAND.0, LOW_BAND.1),
        hitch: spread(&hitches).max(1.0),
        wide: fps > FPS_BAND.1,
    })
}

/// Sessions needed before a game's normal range is known.
pub const LEARN_SESSIONS: usize = 3;
/// Only the most recent sessions count, so an old driver or patch fades out.
const LEARN_WINDOW: usize = 10;

/// What FX knows about one game's normal range, for the UI.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Baseline {
    pub item_id: i64,
    pub game: String,
    /// Usable sessions so far (at most `LEARN_WINDOW` are used).
    pub sessions: usize,
    pub needed: usize,
    /// Median of the recent sessions' average FPS.
    pub avg_fps: Option<f32>,
    /// Median of the recent sessions' 1% low. Shown only.
    pub low1_fps: Option<f32>,
    /// Median of the recent sessions' frames of 50 ms or more a minute, from
    /// sessions that counted them. Shown only.
    pub hitches_per_min: Option<f32>,
    pub floor: Option<Floor>,
    /// Older sessions were left out because the game's graphics settings
    /// changed since; learning restarted at the current settings.
    pub settings_changed: bool,
    /// Typical input-to-screen latency (ms) over recent sessions, for games
    /// that report it. Shown only; verdicts stay FPS-based.
    pub latency_ms: Option<f32>,
    /// The latest full session was a warm-up after an update, so it didn't count.
    pub last_warm_up: bool,
    /// Shadow only: the spread within one kind of moment. Not used by `judge`.
    pub like_for_like: Option<LikeForLike>,
    /// Shown only: the last session's hitches against the game's usual.
    pub smoothness: Option<Smoothness>,
    /// Shown only: apps that ran in clearly worse sessions. A pattern, not a cause.
    pub app_patterns: Vec<AppPattern>,
}

/// An app that ran beside the game in sessions that were clearly worse than
/// the sessions without it. Nothing was changed on purpose, so it's a
/// pattern only: other things can differ between those sessions too.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppPattern {
    pub app: String,
    pub with_n: usize,
    pub without_n: usize,
    pub with: Metrics,
    pub without: Metrics,
}

/// Sessions needed on each side, with the app and without it. More than a
/// change's `PER_SIDE`: here nothing was changed on purpose, so chance has
/// more room.
const PATTERN_PER_SIDE: usize = 5;
/// Recent sessions looked at: enough for both sides, few enough that an old
/// driver or patch fades out.
const PATTERN_WINDOW: usize = 20;

/// A game's hitch allowance and how its last session did against it. Shown
/// only; `judge` is unchanged.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Smoothness {
    /// Hitches (frames of 50 ms or more) an hour at the top of the normal
    /// range, from the sessions before the last one.
    pub allowance_per_hour: f32,
    /// The last session's hitches an hour.
    pub last_per_hour: f32,
    /// Parts of the last session's frame times slower than their normal
    /// range: "typical" (median frame), "low1", "low01".
    pub slower: Vec<String>,
}

/// How much a game's average FPS varies between sessions within one kind of
/// moment (say, when the processor was busiest), next to the spread over all
/// three kinds together in the same sessions. If it's clearly tighter,
/// comparing like with like would let smaller changes show.
///
/// Shadow only, not used by `judge`: the kinds come from load, and load
/// follows the frame rate, so grouping by them narrows the spread on its own
/// a little; and a change can itself move time between kinds (one that
/// helps the processor turns processor-busy seconds into graphics-busy ones).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LikeForLike {
    /// "gpu" | "cpu" | "balanced"
    pub kind: String,
    pub sessions: usize,
    /// `rel_spread` of average FPS within the kind.
    pub fps: f32,
    /// The same over all kinds together, for the same sessions.
    pub all_fps: f32,
}

/// Sessions with a kind before its spread is shown: with fewer, two spreads
/// differ mostly by chance.
const LIKE_SESSIONS: usize = 5;

/// The kind of moment found in the most of `recent` (ties: the most seconds).
fn like_for_like(recent: &[&Report]) -> Option<LikeForLike> {
    ["balanced", "gpu", "cpu"]
        .into_iter()
        .filter_map(|kind| {
            let find = |r: &Report, k: &str| r.stats.regimes.iter().find(|g| g.kind == k).cloned();
            let pairs: Vec<_> = recent.iter().filter_map(|r| Some((find(r, kind)?, find(r, "any")?))).collect();
            if pairs.len() < LIKE_SESSIONS {
                return None;
            }
            let spread_of = |f: fn(&(Regime, Regime)) -> f32| rel_spread(&pairs.iter().map(f).collect::<Vec<_>>());
            let l = LikeForLike { kind: kind.into(), sessions: pairs.len(), fps: spread_of(|p| p.0.avg_fps), all_fps: spread_of(|p| p.1.avg_fps) };
            let secs: u32 = pairs.iter().map(|p| p.0.seconds).sum();
            (l.fps.is_finite() && l.all_fps.is_finite()).then_some((l, secs))
        })
        .max_by_key(|(l, secs)| (l.sessions, *secs))
        .map(|(l, _)| l)
}

/// `sorted`: one game's usable sessions at the current settings, oldest
/// first. Only sessions where FX looked for apps count. "Worse" is `judge`
/// with the sessions without the app as "before", against their own normal
/// wobble (as a change is judged against the sessions before it).
fn app_patterns(sorted: &[&Report]) -> Vec<AppPattern> {
    let mut recent: Vec<&Report> = sorted.iter().rev().filter(|r| r.apps.is_some()).take(PATTERN_WINDOW).copied().collect();
    recent.reverse();
    let has = |r: &Report, a: &str| r.apps.as_ref().is_some_and(|v| v.iter().any(|x| x == a));
    let mut names: Vec<&str> = recent.iter().flat_map(|r| r.apps.iter().flatten().map(String::as_str)).collect();
    names.sort_unstable();
    names.dedup();
    names
        .into_iter()
        .filter_map(|app| {
            let (with, without): (Vec<&Report>, Vec<&Report>) = recent.iter().partition(|r| has(r, app));
            if with.len() < PATTERN_PER_SIDE || without.len() < PATTERN_PER_SIDE {
                return None;
            }
            let floor = noise_floor(&without)?;
            let (w, wo) = (metrics(&with)?, metrics(&without)?);
            (judge(&wo, &w, &floor) == "worse").then(|| AppPattern { app: app.to_string(), with_n: with.len(), without_n: without.len(), with: w, without: wo })
        })
        .collect()
}

/// Median of the recent sessions' typical latency, once enough have it.
/// Frame generation changes latency, so those sessions are left out.
/// `metrics` counts a missing hitch rate as none; for showing a usual rate,
/// only sessions that counted hitches are used.
fn normal_hitches(recent: &[&Report]) -> Option<f32> {
    let h: Vec<f32> = recent.iter().filter_map(|r| r.stats.frames.as_ref()?.over50_per_min).collect();
    (!h.is_empty()).then(|| median(h))
}

fn normal_latency(recent: &[&Report]) -> Option<f32> {
    let l: Vec<f32> = recent
        .iter()
        .filter_map(|r| r.stats.presentation.as_ref().filter(|p| p.frame_gen.is_none())?.latency_ms)
        .collect();
    (l.len() >= LEARN_SESSIONS).then(|| median(l))
}

/// A part of the frame times: name, reading, higher is slower, (narrowest,
/// widest) band. The 0.1% low is noisy, so it gets a wider floor.
type Part = (&'static str, fn(&FrameStats) -> f32, bool, (f32, f32));

/// `sorted`: one game's usable sessions at the current settings, oldest
/// first. The last one is measured against up to `LEARN_WINDOW` before it.
fn smoothness(sorted: &[&Report]) -> Option<Smoothness> {
    let (last, before) = sorted.split_last()?;
    let lf = last.stats.frames.as_ref()?;
    let last_per_min = lf.over50_per_min?;
    let prior: Vec<&FrameStats> = before.iter().rev().filter_map(|r| r.stats.frames.as_ref()).filter(|f| f.over50_per_min.is_some()).take(LEARN_WINDOW).collect();
    if prior.len() < LEARN_SESSIONS {
        return None;
    }
    let hitches: Vec<f32> = prior.iter().filter_map(|f| f.over50_per_min).collect();
    // The same wobble `noise_floor` allows hitches: at least 1 a minute.
    let allowance = (median(hitches.clone()) + spread(&hitches).max(1.0)) * 60.0;
    let parts: [Part; 3] = [
        ("typical", |f| f.median_ms, true, FPS_BAND),
        ("low1", |f| f.low1_fps, false, LOW_BAND),
        ("low01", |f| f.low01_fps, false, (LOW_BAND.1 * 0.5, LOW_BAND.1)),
    ];
    let slower = parts
        .into_iter()
        .filter(|(_, get, up, (lo, hi))| {
            let v: Vec<f32> = prior.iter().map(|f| get(f)).filter(|x| *x > 0.0).collect();
            let x = get(lf);
            if v.len() < LEARN_SESSIONS || x <= 0.0 {
                return false;
            }
            let (m, band) = (median(v.clone()), rel_spread(&v).clamp(*lo, *hi));
            if *up {
                x > m * (1.0 + band)
            } else {
                x < m * (1.0 - band)
            }
        })
        .map(|(name, ..)| name.to_string())
        .collect();
    Some(Smoothness { allowance_per_hour: allowance, last_per_hour: last_per_min * 60.0, slower })
}

/// The sessions that ran at the same game settings as the last one. Sessions
/// at other settings aren't the same normal range. Games FX can't read
/// settings for all match (None).
fn same_settings<'a>(sorted: &[&'a Report]) -> Vec<&'a Report> {
    let Some(last) = sorted.last() else { return Vec::new() };
    sorted.iter().copied().filter(|r| r.game_settings == last.game_settings).collect()
}

pub fn baselines(reports: &[Report]) -> Vec<Baseline> {
    let mut ids: Vec<i64> = reports.iter().map(|r| r.item_id).collect();
    ids.sort_unstable();
    ids.dedup();
    let mut out: Vec<Baseline> = ids
        .into_iter()
        .map(|id| {
            let mut all: Vec<&Report> = reports.iter().filter(|r| r.item_id == id && usable(r)).collect();
            all.sort_by_key(|r| r.created_at);
            let mine = same_settings(&all);
            let game = reports.iter().filter(|r| r.item_id == id).max_by_key(|r| r.created_at).map(|r| r.game.clone()).unwrap_or_default();
            let recent: Vec<&Report> = mine.iter().rev().take(LEARN_WINDOW).copied().collect();
            let m = metrics(&recent);
            Baseline {
                item_id: id,
                game,
                sessions: mine.len(),
                needed: LEARN_SESSIONS,
                avg_fps: m.as_ref().map(|m| m.avg_fps),
                low1_fps: m.as_ref().map(|m| m.low1_fps),
                hitches_per_min: normal_hitches(&recent),
                floor: noise_floor(&mine),
                settings_changed: mine.len() < all.len(),
                latency_ms: normal_latency(&recent),
                last_warm_up: reports.iter().filter(|r| r.item_id == id && played(r)).max_by_key(|r| r.created_at).is_some_and(|r| r.warm_up.is_some()),
                like_for_like: like_for_like(&recent),
                smoothness: smoothness(&mine),
                app_patterns: app_patterns(&mine),
            }
        })
        .collect();
    out.sort_by(|a, b| a.game.cmp(&b.game));
    out
}

fn rel(after: f32, before: f32) -> f32 {
    if before > 0.0 {
        (after - before) / before
    } else {
        0.0
    }
}

pub fn judge(before: &Metrics, after: &Metrics, floor: &Floor) -> &'static str {
    let fps = rel(after.avg_fps, before.avg_fps);
    let low = rel(after.low1_fps, before.low1_fps);
    // Hitches: relative to at least 1 a minute, so 0.1 -> 0.3 isn't "3x worse",
    // and the change has to beat the game's normal hitch wobble.
    let d = after.hitches_per_min - before.hitches_per_min;
    let h = d / before.hitches_per_min.max(1.0);
    let better = fps >= floor.fps || low >= floor.low || (h <= -0.3 && d <= -floor.hitch);
    let worse = fps <= -floor.fps || low <= -floor.low || (h >= 0.3 && d >= floor.hitch);
    match (better, worse) {
        (true, false) => "helped",
        (false, true) => "worse",
        _ => "no_change",
    }
}

fn pct_change(a: f32, b: f32) -> String {
    let c = (rel(a, b) * 100.0).round() as i32;
    if c >= 0 {
        format!("+{c}%")
    } else {
        format!("{c}%")
    }
}

fn caveat(fix: &str, before: &[&Report], after: &[&Report]) -> Option<String> {
    let mut what = Vec::new();
    // Before and after each come from one settings group (history is
    // filtered); after can still differ. A noticed change isn't its own
    // caveat.
    if let (Some(b), Some(a)) = (before.last(), after.last()) {
        if fix != "noticed_settings" && b.game_settings.is_some() && a.game_settings.is_some() && b.game_settings != a.game_settings {
            what.push("the game's graphics settings");
        }
    }
    if fix != "noticed_apps" && (apps_swapped(before, after) || apps_swapped(after, before)) {
        what.push("the apps running beside the game");
    }
    let fp = |rs: &[&Report]| rs.iter().rev().find_map(|r| r.fingerprint.clone());
    let (Some(a), Some(b)) = (fp(before), fp(after)) else {
        return also_changed(&what);
    };
    if fix != "noticed_driver" && a.gpu_driver != b.gpu_driver && !a.gpu_driver.is_empty() && !b.gpu_driver.is_empty() {
        what.push("your graphics driver");
    }
    if a.display != b.display && !a.display.is_empty() && !b.display.is_empty() {
        what.push("your screen resolution or refresh rate");
    }
    // Game boost switches the power plan itself.
    if fix != "boost" && a.power_plan != b.power_plan && !a.power_plan.is_empty() && !b.power_plan.is_empty() {
        what.push("your power plan");
    }
    if fix != "noticed_windows" && a.windows != b.windows && !a.windows.is_empty() && !b.windows.is_empty() {
        what.push("the Windows version");
    }
    if fix != "noticed_game" && build_changed(&a.game_build, &b.game_build) {
        what.push("the game version");
    }
    also_changed(&what)
}

/// An app ran in every session of `a` and in none of `b`. Apps that come and
/// go from session to session aren't a change.
fn apps_swapped(a: &[&Report], b: &[&Report]) -> bool {
    let has = |r: &Report, x: &str| r.apps.as_ref().map(|v| v.iter().any(|y| y == x));
    let Some(first) = a.first().and_then(|r| r.apps.as_ref()) else { return false };
    !b.is_empty() && first.iter().any(|x| a.iter().all(|r| has(r, x) == Some(true)) && b.iter().all(|r| has(r, x) == Some(false)))
}

fn also_changed(what: &[&str]) -> Option<String> {
    let list = match what {
        [] => return None,
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    Some(format!("{} also changed in between, so part of the difference may come from that.", capitalize(&list)))
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

pub fn compare_game(e: &Experiment, item_id: i64, reports: &[Report]) -> GameResult {
    let mut mine: Vec<&Report> = reports.iter().filter(|r| r.item_id == item_id && usable(r)).collect();
    mine.sort_by_key(|r| r.created_at);
    let history: Vec<&Report> = mine.iter().copied().filter(|r| r.created_at < e.applied_at).collect();
    let history = same_settings(&history);
    let before: Vec<&Report> = history.iter().rev().take(PER_SIDE).rev().copied().collect();
    let after: Vec<&Report> = mine
        .iter()
        .copied()
        .filter(|r| r.created_at >= e.applied_at && e.undone_at.is_none_or(|u| r.created_at < u))
        .take(PER_SIDE)
        .collect();
    let game = reports.iter().filter(|r| r.item_id == item_id).max_by_key(|r| r.created_at).map(|r| r.game.clone()).unwrap_or_default();
    let (bm, am) = (metrics(&before), metrics(&after));
    let floor = noise_floor(&history);
    let (verdict, text) = match (&bm, &am, &floor) {
        (None, _, _) => ("not_enough", "No measured session with FPS from before this change.".to_string()),
        (_, _, None) => (
            "not_enough",
            format!(
                "Still learning this game's normal ups and downs: {} of {LEARN_SESSIONS} sessions of 3 minutes or more from before this change. Until then a difference can't be told apart from an ordinary good or bad day.",
                history.len()
            ),
        ),
        (_, None, _) => ("not_enough", "Needs a measured session of 3 minutes or more to see if it helped.".to_string()),
        _ if after.len() < MIN_AFTER => (
            "not_enough",
            format!(
                "{} of {MIN_AFTER} sessions since this change. One session can be a good or bad day, so it's judged after {MIN_AFTER} sessions of 3 minutes or more.",
                after.len()
            ),
        ),
        (Some(b), Some(a), Some(fl)) => {
            let v = judge(b, a, fl);
            let nums = format!(
                "FPS {} → {} ({}), 1% low {} → {}, frames over 50 ms {:.1} → {:.1} a minute.",
                b.avg_fps.round(),
                a.avg_fps.round(),
                pct_change(a.avg_fps, b.avg_fps),
                b.low1_fps.round(),
                a.low1_fps.round(),
                b.hitches_per_min,
                a.hitches_per_min
            );
            let lead = match v {
                "helped" => "It helped.",
                "worse" => "It made things worse.",
                _ => "No clear change: the difference is within this game's normal ups and downs.",
            };
            let wide = if fl.wide { " This game's frame rate varies a lot from session to session, so only big changes show up." } else { "" };
            (v, format!("{lead} {nums}{wide}"))
        }
    };
    GameResult {
        item_id,
        game,
        verdict: verdict.into(),
        before_n: before.len(),
        after_n: after.len(),
        caveat: if bm.is_some() && am.is_some() { caveat(&e.fix, &before, &after) } else { None },
        before: bm,
        after: am,
        text,
        after_ids: after.iter().map(|r| r.id).collect(),
    }
}

pub fn evaluate(e: &Experiment, reports: &[Report], in_effect: bool) -> ExperimentResult {
    let mut ids: Vec<i64> = match e.item_id {
        Some(id) => vec![id],
        None => reports
            .iter()
            .filter(|r| r.created_at >= e.applied_at && e.undone_at.is_none_or(|u| r.created_at < u) && usable(r))
            .map(|r| r.item_id)
            .collect(),
    };
    ids.sort_unstable();
    ids.dedup();
    let mut games: Vec<GameResult> = ids.into_iter().map(|id| compare_game(e, id, reports)).collect();
    let rank = |v: &str| match v {
        "worse" => 0,
        "helped" => 1,
        "no_change" => 2,
        _ => 3,
    };
    games.sort_by_key(|g| rank(&g.verdict));
    let verdict = games.first().map(|g| g.verdict.clone()).unwrap_or_else(|| "not_enough".into());
    ExperimentResult { experiment: e.clone(), verdict, games, can_undo: in_effect && e.undone_at.is_none() }
}

// ---------- fingerprint ----------

/// The graphics driver version(s) from the registry, sorted and joined with
/// commas, as a fingerprint stores them. Read-only.
pub fn gpu_drivers() -> String {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    use winreg::RegKey;
    const DISPLAY_CLASS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let mut drivers: Vec<String> = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(DISPLAY_CLASS)
        .map(|k| {
            k.enum_keys()
                .flatten()
                .filter(|n| n.chars().all(|c| c.is_ascii_digit()))
                .filter_map(|n| k.open_subkey(&n).ok()?.get_value::<String, _>("DriverVersion").ok())
                .collect()
        })
        .unwrap_or_default();
    drivers.sort();
    drivers.dedup();
    drivers.join(",")
}

/// Driver version(s), main display mode, power plan and Windows build, read-only.
pub fn fingerprint() -> Fingerprint {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    use winreg::RegKey;
    let display = crate::win::displays().first().map(|d| format!("{}x{}@{}", d.width, d.height, d.current_hz)).unwrap_or_default();
    let power_plan = super::optimizer::powercfg(&["/getactivescheme"])
        .ok()
        .and_then(|o| super::optimizer::parse_active_scheme(&o))
        .map(|(g, _)| g)
        .unwrap_or_default();
    let windows = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .ok()
        .and_then(|k| Some(format!("{}.{}", k.get_value::<String, _>("CurrentBuild").ok()?, k.get_value::<u32, _>("UBR").ok()?)))
        .unwrap_or_default();
    Fingerprint { gpu_driver: gpu_drivers(), display, power_plan, game_build: String::new(), windows }
}

// ---------- warm-up hint ----------

/// A game whose next session will likely be a warm-up, said before Play.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WarmHint {
    pub item_id: i64,
    /// "driver" | "game" | "driver_game", as `warm_up`.
    pub why: String,
}

/// What changed since each game's last measured session: the graphics
/// driver (`drivers`, from `gpu_drivers`) or the game's program. Read-only
/// (file metadata); never on the launch path.
pub fn warm_up_hints(reports: &[Report], items: &[crate::models::Item], drivers: &str) -> Vec<WarmHint> {
    let mut last: std::collections::HashMap<i64, &Report> = std::collections::HashMap::new();
    for r in reports.iter().filter(|r| played(r)) {
        let e = last.entry(r.item_id).or_insert(r);
        if r.created_at > e.created_at {
            *e = r;
        }
    }
    items
        .iter()
        .filter(|i| !i.hidden)
        .filter_map(|i| {
            let before = last.get(&i.id)?.fingerprint.as_ref()?;
            let now = Fingerprint { gpu_driver: drivers.to_string(), game_build: game_build_now(i, &before.game_build), ..Default::default() };
            Some(WarmHint { item_id: i.id, why: warm_up_fp(before, &now)? })
        })
        .collect()
}

/// The programs named in `before` as they are now, looked for beside the
/// item's own program and in its install folder (or one folder below it, as
/// WoW's `_retail_`). Only file metadata is read. A program that isn't found
/// is left out, so it doesn't count as changed.
fn game_build_now(item: &crate::models::Item, before: &str) -> String {
    use std::path::{Path, PathBuf};
    if before.is_empty() {
        return String::new();
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(p) = item.path.as_deref().and_then(|p| Path::new(p).parent()) {
        dirs.push(p.to_path_buf());
    }
    let install = item.install_dir.as_deref().map(PathBuf::from);
    dirs.extend(install.clone());
    // The folders below the install folder are listed only if needed. Found
    // in more than one (two editions side by side), it's left out: FX can't
    // tell which one was played.
    let mut below: Option<Vec<PathBuf>> = None;
    let find = |n: &str, below: &mut Option<Vec<PathBuf>>| {
        let token = |d: &PathBuf| exe_token(&d.join(n).to_string_lossy());
        dirs.iter().find_map(token).or_else(|| {
            let d = install.as_ref()?;
            let mut found = below
                .get_or_insert_with(|| {
                    std::fs::read_dir(d).map(|rd| rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).take(64).map(|e| e.path()).collect()).unwrap_or_default()
                })
                .iter()
                .filter_map(token)
                .collect::<Vec<_>>();
            (found.len() == 1).then(|| found.remove(0))
        })
    };
    before
        .split(';')
        .filter_map(|p| p.split_once('=').map(|(n, _)| n))
        // A plain file name only: never a path from the saved report.
        .filter(|n| !n.is_empty() && !n.contains(['/', '\\', ':']) && *n != "..")
        .filter_map(|n| find(n, &mut below))
        .map(|(n, t)| format!("{n}={t}"))
        .collect::<Vec<_>>()
        .join(";")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::perfcheck::frames::FrameStats;

    fn rep(id: i64, item: i64, at: i64, fps: f32, low: f32, st: f32) -> Report {
        let mut r: Report = serde_json::from_value(serde_json::json!({
            "itemId": item, "game": "G", "createdAt": at, "partial": false, "sessionS": 600, "measuredS": 600,
            "verdict": "gpu", "confidence": "high", "headline": "", "summary": "", "tips": [],
            "shares": {"gpu": 1.0, "cpu": 0.0, "capped": 0.0, "balanced": 0.0, "unknown": 0.0},
            "stats": {"cpuName": "", "gpuName": null, "avgGpu": null, "avgCpu": null, "avgThread": null, "peakVram": null, "peakRam": null},
            "findings": [], "notes": [], "timeline": []
        }))
        .unwrap();
        r.id = id;
        r.frames_v = crate::modules::perfcheck::FRAMES_VERSION;
        r.stats.frames = Some(FrameStats { avg_fps: fps, low1_fps: low, over50_per_min: Some(st), ..Default::default() });
        r
    }

    fn floor(fps: f32) -> Floor {
        Floor { fps, low: fps * 1.5, hitch: 1.0, wide: false }
    }

    #[test]
    fn smoothness_measures_the_last_session_against_the_ones_before() {
        let with = |id: i64, hitches: f32, typical: f32, low1: f32, low01: f32| {
            let mut r = rep(id, 1, id * 100, 100.0, low1, hitches);
            let f = r.stats.frames.as_mut().unwrap();
            (f.median_ms, f.low01_fps) = (typical, low01);
            r
        };
        // Four steady sessions: 1 to 2 hitches a minute.
        let mut rs: Vec<Report> = [1.0, 2.0, 1.0, 2.0].iter().enumerate().map(|(i, &h)| with(i as i64, h, 10.0, 40.0, 30.0)).collect();
        // Median 1.5 a minute plus a spread of about 1.15: about 159 an hour.
        rs.push(with(4, 2.0, 10.2, 35.0, 29.0));
        let refs: Vec<&Report> = rs.iter().collect();
        let s = smoothness(&refs).unwrap();
        assert!((s.allowance_per_hour - 159.3).abs() < 0.5, "{s:?}");
        assert_eq!(s.last_per_hour, 120.0);
        // Typical frames and the slowest 0.1% stayed within their range; the slowest 1% didn't.
        assert_eq!(s.slower, ["low1"]);
        // A bad session goes over, and the baseline carries it.
        rs[4] = with(4, 5.0, 12.0, 40.0, 20.0);
        let s = baselines(&rs)[0].smoothness.clone().unwrap();
        assert_eq!(s.last_per_hour, 300.0);
        assert_eq!(s.slower, ["typical", "low01"]);
        // Steady sessions with no hitches still allow 1 a minute.
        let calm: Vec<Report> = (0..4).map(|i| with(i, 0.0, 10.0, 40.0, 30.0)).collect();
        let refs: Vec<&Report> = calm.iter().collect();
        assert_eq!(smoothness(&refs).unwrap().allowance_per_hour, 60.0);
        // Fewer than 3 sessions before the last, or ones from before hitches
        // were counted: nothing to measure against.
        assert_eq!(smoothness(&refs[..3]), None);
        let mut old = calm.clone();
        old[0].stats.frames.as_mut().unwrap().over50_per_min = None;
        let refs: Vec<&Report> = old.iter().collect();
        assert_eq!(smoothness(&refs), None);
    }

    #[test]
    fn like_for_like_compares_the_same_kind_of_moment() {
        let reg = |kind: &str, secs: u32, fps: f32| Regime { kind: kind.into(), seconds: secs, avg_fps: fps };
        // All moments swing (raid nights vs quiet nights), but the
        // processor-busy moments are steady.
        let mut rs: Vec<Report> = [(80.0, 60.0), (110.0, 61.0), (70.0, 59.0), (95.0, 60.0), (75.0, 60.5)]
            .iter()
            .enumerate()
            .map(|(i, &(any, cpu))| {
                let mut r = rep(i as i64, 1, i as i64 * 100, any, 40.0, 0.0);
                r.stats.regimes = vec![reg("cpu", 100, cpu), reg("gpu", 200, any + 20.0), reg("any", 400, any)];
                r
            })
            .collect();
        let refs: Vec<&Report> = rs.iter().collect();
        // Both kinds are in all 5 sessions: the one with more seconds wins.
        let l = like_for_like(&refs).unwrap();
        assert_eq!((l.kind.as_str(), l.sessions), ("gpu", 5));
        // Graphics-busy moments in only 4 sessions: processor-busy shows.
        rs[0].stats.regimes.remove(1);
        let refs: Vec<&Report> = rs.iter().collect();
        let l = like_for_like(&refs).unwrap();
        assert_eq!((l.kind.as_str(), l.sessions), ("cpu", 5));
        assert!(l.fps < 0.05 && l.all_fps > 0.3, "{l:?}");
        // The baseline carries it; fewer than 5 sessions with a kind: none.
        assert_eq!(baselines(&rs)[0].like_for_like, Some(l));
        assert_eq!(like_for_like(&refs[..4]), None);
        // Old reports have no kinds at all.
        assert!(rep(9, 1, 0, 60.0, 40.0, 0.0).stats.regimes.is_empty());
    }

    fn exp(at: i64) -> Experiment {
        Experiment { id: 1, fix: "gamedvr".into(), label: "x".into(), item_id: None, applied_at: at, undone_at: None }
    }

    fn fp(driver: &str, build: &str) -> Option<Fingerprint> {
        Some(Fingerprint { gpu_driver: driver.into(), game_build: build.into(), ..Default::default() })
    }

    #[test]
    fn fingerprint_without_game_build_still_loads() {
        let f: Fingerprint = serde_json::from_value(serde_json::json!({"gpuDriver": "1", "display": "d", "powerPlan": "p"})).unwrap();
        assert_eq!(f.game_build, "");
        assert_eq!(f.windows, "");
    }

    #[test]
    fn noticed_pc_needs_known_values_and_a_real_replacement() {
        let (mut a, mut b) = (rep(1, 7, 10, 100.0, 70.0, 1.0), rep(2, 8, 20, 100.0, 70.0, 1.0));
        // An older report has no Windows build; a virtual adapter went away.
        a.fingerprint = Some(Fingerprint { gpu_driver: "1,9".into(), ..Default::default() });
        b.fingerprint = Some(Fingerprint { gpu_driver: "1".into(), windows: "26200.7171".into(), ..Default::default() });
        assert!(noticed_pc(&a, &b).is_empty());
        a.fingerprint.as_mut().unwrap().windows = "26200.7019".into();
        b.fingerprint.as_mut().unwrap().gpu_driver = "2".into();
        let n = noticed_pc(&a, &b);
        assert_eq!(n, [("noticed_driver", "Graphics driver updated (2)".to_string()), ("noticed_windows", "Windows updated (build 26200.7171)".to_string())]);
    }

    fn addons(names: &[&str]) -> Option<crate::wow_addon::AddonStats> {
        Some(crate::wow_addon::AddonStats { profiler_on: true, loaded: names.iter().map(|s| s.to_string()).collect(), ..Default::default() })
    }

    #[test]
    fn noticed_game_build_and_settings() {
        let (mut a, mut b) = (rep(1, 7, 10, 100.0, 70.0, 1.0), rep(2, 7, 20, 100.0, 70.0, 1.0));
        a.fingerprint = fp("1", "wow.exe=10-1");
        b.fingerprint = fp("1", "wow.exe=11-2");
        let (a, b) = (with_settings(a, "1"), with_settings(b, "2"));
        let n = noticed_game(&a, &b);
        assert_eq!(n.iter().map(|x| x.0).collect::<Vec<_>>(), ["noticed_game", "noticed_settings"]);
        assert_eq!(n[0].1, "G was updated");
        assert!(n[1].1.starts_with("Changed G's graphics settings ("), "{}", n[1].1);
        assert!(noticed_game(&b, &b).is_empty());
    }

    fn with_addons(id: i64, names: &[&str]) -> Report {
        let mut r = rep(id, 7, id * 10, 100.0, 70.0, 1.0);
        r.addons = addons(names);
        r
    }

    #[test]
    fn addons_count_once_the_new_set_held_two_sessions() {
        let old = ["Details", "DBM-Core", "WeakAuras"];
        let new = ["DBM-Core", "WeakAuras", "Plater"];
        let (a, b, c) = (with_addons(1, &old), with_addons(2, &new), with_addons(3, &new));
        assert_eq!(noticed_addons(&a, &b, &c).as_deref(), Some("Addons changed in G: added Plater; removed Details"));
        // One session on another character, then back: not a change.
        assert_eq!(noticed_addons(&a, &b, &with_addons(3, &old)), None);
        // Not yet held, or nothing changed.
        assert_eq!(noticed_addons(&a, &with_addons(2, &old), &b), None);
        assert_eq!(noticed_addons(&b, &c, &with_addons(4, &new)), None);
    }

    #[test]
    fn addons_loaded_only_when_needed_arent_a_change() {
        // Same addons installed: a dungeon loaded a DBM module and the
        // WeakAuras options were opened in some sessions only.
        let base = ["DBM-Core", "Details", "WeakAuras"];
        let busy = ["Blizzard_Collections", "DBM-Core", "DBM-Party-Midnight", "Details", "WeakAuras", "WeakAurasOptions"];
        assert_eq!(noticed_addons(&with_addons(1, &base), &with_addons(2, &busy), &with_addons(3, &busy)), None);
        assert_eq!(noticed_addons(&with_addons(1, &busy), &with_addons(2, &base), &with_addons(3, &base)), None);
        // Older reports have no full list; a profiler that was off says nothing.
        let plater = ["Plater"];
        assert_eq!(noticed_addons(&with_addons(1, &[]), &with_addons(2, &plater), &with_addons(3, &plater)), None);
        let mut off = with_addons(1, &["Details"]);
        off.addons.as_mut().unwrap().profiler_on = false;
        assert_eq!(noticed_addons(&off, &with_addons(2, &plater), &with_addons(3, &plater)), None);
    }

    fn with_apps(id: i64, names: &[&str]) -> Report {
        let mut r = rep(id, 7, id * 10, 100.0, 70.0, 1.0);
        r.apps = Some(names.iter().map(|s| s.to_string()).collect());
        r
    }

    /// Discord in five slow sessions, not in five normal ones: a pattern.
    /// OBS in all ten has no "without" side. Too few on a side, the same
    /// numbers on both sides, or sessions FX didn't look in: nothing.
    #[test]
    fn app_patterns_need_enough_sessions_and_a_real_gap() {
        let s = |id: i64, fps: f32, names: &[&str]| {
            let mut r = rep(id, 7, id * 10, fps, fps * 0.6, 1.0);
            r.apps = Some(names.iter().map(|s| s.to_string()).collect());
            r
        };
        let mut rs: Vec<Report> = Vec::new();
        for (i, fps) in [100.0, 102.0, 98.0, 101.0, 99.0].into_iter().enumerate() {
            rs.push(s(i as i64 * 2, fps, &["OBS"]));
            rs.push(s(i as i64 * 2 + 1, fps - 20.0, &["OBS", "Discord"]));
        }
        let refs: Vec<&Report> = rs.iter().collect();
        let got = app_patterns(&refs);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!((got[0].app.as_str(), got[0].with_n, got[0].without_n), ("Discord", 5, 5));
        assert_eq!((got[0].with.avg_fps, got[0].without.avg_fps), (80.0, 100.0));
        // Four with Discord: not enough.
        assert!(app_patterns(&refs[..9]).is_empty());
        // Sessions without an apps list don't count as "without".
        let mut unknown = rs.clone();
        for r in unknown.iter_mut().filter(|r| r.id % 2 == 0) {
            r.apps = None;
        }
        assert!(app_patterns(&unknown.iter().collect::<Vec<_>>()).is_empty());
        // No gap between the sides: nothing.
        let same: Vec<Report> = (0..10).map(|i| s(i, 100.0 + (i % 3) as f32, if i % 2 == 0 { &["OBS"] } else { &["OBS", "Discord"] })).collect();
        assert!(app_patterns(&same.iter().collect::<Vec<_>>()).is_empty());
        // Better with the app: not shown (only worse sessions are the point).
        let better: Vec<Report> = rs.iter().map(|r| { let mut r = r.clone(); if r.id % 2 == 1 { r.stats.frames.as_mut().unwrap().avg_fps += 40.0; r.stats.frames.as_mut().unwrap().low1_fps += 24.0; } r }).collect();
        assert!(app_patterns(&better.iter().collect::<Vec<_>>()).is_empty());
    }

    #[test]
    fn apps_count_once_the_change_held_two_sessions() {
        let (a, b, c) = (with_apps(1, &["Discord", "OBS"]), with_apps(2, &["OBS", "Overwolf"]), with_apps(3, &["OBS", "Overwolf"]));
        assert_eq!(noticed_apps(&a, &b, &c).as_deref(), Some("Played G with Discord closed and Overwolf running"));
        assert_eq!(noticed_apps(&a, &with_apps(2, &["OBS"]), &with_apps(3, &["OBS"])).as_deref(), Some("Played G with Discord closed"));
        // Back to the old set, nothing changed, or an older report without the list.
        assert_eq!(noticed_apps(&a, &b, &with_apps(3, &["Discord", "OBS"])), None);
        assert_eq!(noticed_apps(&b, &c, &with_apps(4, &["OBS", "Overwolf"])), None);
        assert_eq!(noticed_apps(&rep(1, 7, 10, 100.0, 70.0, 1.0), &b, &c), None);
        // The caveat names them for other changes, not for this one.
        assert!(caveat("gamedvr", &[&a], &[&b]).unwrap().starts_with("The apps running beside the game also changed"));
        assert_eq!(caveat("noticed_apps", &[&a], &[&b]), None);
        assert_eq!(caveat("gamedvr", &[&rep(1, 7, 10, 100.0, 70.0, 1.0)], &[&b]), None);
        // Discord in one "before" session only: it comes and goes, so not a change.
        let obs = with_apps(4, &["OBS"]);
        assert_eq!(caveat("gamedvr", &[&a, &obs], &[&obs]), None);
        assert!(caveat("gamedvr", &[&obs, &obs], &[&with_apps(5, &[]), &with_apps(6, &[])]).is_some());
        // Registered by changes_since, dated from the first session without Discord.
        let n = changes_since(&[a, b.clone(), c.clone()], &c, Some(3));
        assert_eq!(n, [Noticed { kind: "noticed_apps", label: "Played G with Discord closed and Overwolf running".into(), item_id: Some(7), at: 20 }]);
    }

    #[test]
    fn changes_since_picks_the_right_earlier_sessions() {
        let at = |id: i64, item: i64, t: i64, driver: &str, build: &str| {
            let mut r = rep(id, item, t, 100.0, 70.0, 1.0);
            r.fingerprint = fp(driver, build);
            r
        };
        // Game 7 earlier, then game 8 after a driver update, then game 7
        // again (updated). r's own checkpoint row must be skipped.
        let past = vec![at(1, 7, 10, "1", "wow.exe=1-1"), at(2, 8, 20, "2", "x.exe=1-1"), at(9, 7, 30, "3", "wow.exe=9-9")];
        let r = at(9, 7, 30, "2", "wow.exe=2-2");
        let n = changes_since(&past, &r, Some(9));
        // The driver changed before game 8's session, so it isn't new here.
        assert_eq!(n, [Noticed { kind: "noticed_game", label: "G was updated".into(), item_id: Some(7), at: 30 }]);
        // Without game 8's session, the driver change is noticed here.
        let n = changes_since(&past[..1], &r, None);
        assert_eq!(n[0], Noticed { kind: "noticed_driver", label: "Graphics driver updated (2)".into(), item_id: None, at: 30 });
        // A session too short to count notices nothing.
        let mut short = r.clone();
        short.partial = true;
        assert!(changes_since(&past, &short, Some(9)).is_empty());
        // Addons date from the first session that had the new set.
        let mut past = vec![with_addons(1, &["Details"]), with_addons(2, &["Plater"])];
        let r = with_addons(3, &["Plater"]);
        past.push(r.clone());
        let n = changes_since(&past, &r, Some(3));
        assert_eq!(n, [Noticed { kind: "noticed_addons", label: "Addons changed in G: added Plater; removed Details".into(), item_id: Some(7), at: 20 }]);
    }

    #[test]
    fn caveat_names_other_changes_but_not_the_one_judged() {
        let (mut a, mut b) = (rep(1, 7, 10, 100.0, 70.0, 1.0), rep(2, 7, 20, 100.0, 70.0, 1.0));
        a.fingerprint = Some(Fingerprint { gpu_driver: "1".into(), windows: "1.1".into(), game_build: "wow.exe=1-1".into(), ..Default::default() });
        b.fingerprint = Some(Fingerprint { gpu_driver: "2".into(), windows: "1.2".into(), game_build: "wow.exe=2-2".into(), ..Default::default() });
        let tail = "also changed in between, so part of the difference may come from that.";
        assert_eq!(caveat("gamedvr", &[&a], &[&b]).unwrap(), format!("Your graphics driver, the Windows version and the game version {tail}"));
        assert_eq!(caveat("noticed_driver", &[&a], &[&b]).unwrap(), format!("The Windows version and the game version {tail}"));
        assert_eq!(caveat("noticed_windows", &[&a], &[&b]).unwrap(), format!("Your graphics driver and the game version {tail}"));
        assert_eq!(caveat("noticed_game", &[&a], &[&b]).unwrap(), format!("Your graphics driver and the Windows version {tail}"));
        let (a, b) = (with_settings(rep(1, 7, 10, 100.0, 70.0, 1.0), "1"), with_settings(rep(2, 7, 20, 100.0, 70.0, 1.0), "2"));
        assert_eq!(caveat("noticed_settings", &[&a], &[&b]), None);
        assert!(caveat("gamedvr", &[&a], &[&b]).is_some());
    }

    #[test]
    fn noticed_changes_never_push_out_the_users_fixes() {
        let db = Db::open_in_memory().unwrap();
        assert!(record(&db, "gamedvr", "x", None, 1).unwrap().is_some());
        assert!(record(&db, "something_else", "x", None, 1).unwrap().is_none());
        for i in 0..30 {
            assert!(record(&db, "noticed_game", "u", Some(i), 2 + i).unwrap().is_some());
        }
        let v = load(&db);
        assert_eq!(v.len(), 20);
        assert!(v.iter().any(|e| e.fix == "gamedvr"));
        assert_eq!(v.iter().filter(|e| e.fix == "noticed_game").filter_map(|e| e.item_id).min(), Some(11));
    }

    #[test]
    fn warm_up_hint_before_play() {
        let dir = std::env::temp_dir().join(format!("fx-warm-{}", std::process::id()));
        let sub = dir.join("_retail_");
        std::fs::create_dir_all(&sub).unwrap();
        let exe = sub.join("Game.exe");
        std::fs::write(&exe, b"one").unwrap();
        let (name, token) = exe_token(&exe.to_string_lossy()).unwrap();
        let item = |id: i64| crate::models::Item {
            id,
            name: "G".into(),
            kind: "game".into(),
            source: "folder".into(),
            path: None,
            launch_uri: None,
            args: None,
            working_dir: None,
            install_dir: Some(dir.to_string_lossy().into()),
            steam_appid: None,
            artwork_path: None,
            icon_path: None,
            hero_path: None,
            category: None,
            favorite: false,
            hidden: false,
            optimize_on_launch: false,
            total_playtime_seconds: 0,
            last_played: None,
            added_at: 0,
        };
        let mut a = rep(1, 7, 10, 100.0, 70.0, 1.0);
        a.fingerprint = fp("1", &format!("{name}={token}"));
        // Nothing changed; a game without a measured session gets no hint.
        assert!(warm_up_hints(&[a.clone()], &[item(7), item(8)], "1").is_empty());
        assert_eq!(warm_up_hints(&[a.clone()], &[item(7)], "2"), [WarmHint { item_id: 7, why: "driver".into() }]);
        // The newest measured session is the one compared.
        let mut old = rep(0, 7, 5, 100.0, 70.0, 1.0);
        old.fingerprint = fp("0", "game.exe=1-1");
        assert!(warm_up_hints(&[old, a.clone()], &[item(7)], "1").is_empty());
        std::fs::write(&exe, b"one two").unwrap();
        assert_eq!(warm_up_hints(&[a.clone()], &[item(7)], "2")[0].why, "driver_game");
        // A program FX can't find, or a name that's a path, doesn't count.
        a.fingerprint = fp("1", "other.exe=1-1;..\\Game.exe=1-1");
        assert!(warm_up_hints(&[a], &[item(7)], "1").is_empty());
        // The same program in two folders below the install folder: no game hint.
        std::fs::create_dir_all(dir.join("_beta_")).unwrap();
        std::fs::write(dir.join("_beta_").join("Game.exe"), b"x").unwrap();
        let mut b = rep(3, 7, 30, 100.0, 70.0, 1.0);
        b.fingerprint = fp("1", "game.exe=1-1");
        assert!(warm_up_hints(&[b], &[item(7)], "1").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn warm_up_after_driver_or_game_update_only() {
        let (mut a, mut b) = (rep(1, 7, 10, 100.0, 70.0, 1.0), rep(2, 7, 20, 100.0, 70.0, 1.0));
        a.fingerprint = fp("1", "wow.exe=10-1;crash.exe=5-1");
        // A helper seen in one session only, or unknown values, aren't an update.
        b.fingerprint = fp("1", "wow.exe=10-1;launcher.exe=3-3");
        assert_eq!(warm_up(&a, &b), None);
        b.fingerprint = fp("", "");
        assert_eq!(warm_up(&a, &b), None);
        // A virtual display adapter's driver appearing or going isn't one either.
        b.fingerprint = fp("1,9", "wow.exe=10-1");
        assert_eq!(warm_up(&a, &b), None);
        a.fingerprint = fp("1,9", "wow.exe=10-1");
        b.fingerprint = fp("1", "wow.exe=10-1");
        assert_eq!(warm_up(&a, &b), None);
        b.fingerprint = fp("2,9", "wow.exe=10-1");
        assert_eq!(warm_up(&a, &b).as_deref(), Some("driver"));
        a.fingerprint = fp("1", "wow.exe=10-1;crash.exe=5-1");
        b.fingerprint = None;
        assert_eq!(warm_up(&a, &b), None);
        b.fingerprint = fp("2", "wow.exe=10-1");
        assert_eq!(warm_up(&a, &b).as_deref(), Some("driver"));
        b.fingerprint = fp("1", "wow.exe=11-2");
        assert_eq!(warm_up(&a, &b).as_deref(), Some("game"));
        b.fingerprint = fp("2", "wow.exe=11-2");
        assert_eq!(warm_up(&a, &b).as_deref(), Some("driver_game"));
    }

    #[test]
    fn warm_ups_dont_count_anywhere() {
        let mut rs: Vec<Report> = (0..3).map(|k| rep(k, 7, 10 + k, 100.0, 70.0, 1.0)).collect();
        rs[2].warm_up = Some("driver".into());
        assert!(played(&rs[2]) && !usable(&rs[2]));
        let b = &baselines(&rs)[0];
        assert_eq!((b.sessions, b.floor.is_none(), b.last_warm_up), (2, true, true));
        // "Did it help?": a warm-up after the change isn't an "after" session.
        let mut after = rep(3, 7, 30, 100.0, 70.0, 1.0);
        after.warm_up = Some("game".into());
        rs.push(after);
        rs.push(rep(4, 7, 31, 100.0, 70.0, 1.0));
        let g = compare_game(&exp(25), 7, &rs);
        assert_eq!((g.verdict.as_str(), g.after_n), ("not_enough", 1));
        rs.push(rep(5, 7, 32, 100.0, 70.0, 1.0));
        assert!(!baselines(&rs)[0].last_warm_up);
    }

    #[test]
    fn exe_token_reads_size_and_date_only() {
        let dir = std::env::temp_dir().join(format!("fx-token-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("Game.EXE");
        std::fs::write(&f, b"12345").unwrap();
        let (name, token) = exe_token(&f.to_string_lossy()).unwrap();
        assert_eq!(name, "game.exe");
        assert!(token.starts_with("5-"), "{token}");
        assert!(exe_token(&dir.join("missing.exe").to_string_lossy()).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn old_reports_without_new_fields_still_load() {
        let r = rep(1, 1, 1, 60.0, 50.0, 0.0);
        assert!(r.fingerprint.is_none());
        assert_eq!(r.frame_timing, "");
    }

    #[test]
    fn helped_when_beyond_noise() {
        let mut rs = vec![rep(1, 7, 10, 100.0, 70.0, 1.0), rep(2, 7, 20, 101.0, 71.0, 1.0), rep(3, 7, 30, 99.0, 69.0, 1.0), rep(4, 7, 50, 112.0, 80.0, 1.0)];
        // One session after isn't judged yet.
        let g = compare_game(&exp(40), 7, &rs);
        assert_eq!(g.verdict, "not_enough");
        assert!(g.text.starts_with("1 of 2 sessions"), "{}", g.text);
        rs.push(rep(5, 7, 60, 111.0, 79.0, 1.0));
        let g = compare_game(&exp(40), 7, &rs);
        assert_eq!(g.verdict, "helped", "{}", g.text);
        assert_eq!((g.before_n, g.after_n), (3, 2));
        assert_eq!(g.after_ids, vec![4, 5]);
    }

    #[test]
    fn within_noise_is_no_change() {
        let rs = vec![
            rep(1, 7, 10, 90.0, 60.0, 1.0),
            rep(2, 7, 20, 110.0, 75.0, 1.0),
            rep(3, 7, 30, 100.0, 70.0, 1.0),
            rep(4, 7, 50, 106.0, 72.0, 1.0),
            rep(5, 7, 60, 104.0, 71.0, 1.0),
        ];
        assert_eq!(compare_game(&exp(40), 7, &rs).verdict, "no_change");
    }

    #[test]
    fn worse_and_mixed() {
        let b = Metrics { avg_fps: 100.0, low1_fps: 70.0, hitches_per_min: 1.0 };
        let f = floor(0.05);
        assert_eq!(judge(&b, &Metrics { avg_fps: 90.0, ..b.clone() }, &f), "worse");
        assert_eq!(judge(&b, &Metrics { hitches_per_min: 4.0, ..b.clone() }, &f), "worse");
        assert_eq!(judge(&b, &Metrics { avg_fps: 110.0, hitches_per_min: 4.0, ..b.clone() }, &f), "no_change");
        assert_eq!(judge(&Metrics { hitches_per_min: 3.0, ..b.clone() }, &Metrics { hitches_per_min: 0.5, ..b.clone() }, &f), "helped");
        // One extra hitch in a short session isn't "worse".
        assert_eq!(judge(&Metrics { hitches_per_min: 0.0, ..b.clone() }, &Metrics { hitches_per_min: 0.3, ..b.clone() }, &f), "no_change");
        // A game whose hitches normally swing by 30 a minute: +20 is ordinary.
        let wobbly = Floor { hitch: 30.0, ..f.clone() };
        assert_eq!(judge(&Metrics { hitches_per_min: 60.0, ..b.clone() }, &Metrics { hitches_per_min: 80.0, ..b.clone() }, &wobbly), "no_change");
    }

    #[test]
    fn not_enough_without_both_sides() {
        let rs = vec![rep(1, 7, 50, 100.0, 70.0, 1.0)];
        assert_eq!(compare_game(&exp(40), 7, &rs).verdict, "not_enough");
        let rs = vec![rep(1, 7, 10, 100.0, 70.0, 1.0)];
        assert_eq!(compare_game(&exp(40), 7, &rs).verdict, "not_enough");
    }

    #[test]
    fn still_learning_with_fewer_than_three_sessions_before() {
        // A big jump, but only two sessions before: no verdict yet.
        let rs = vec![rep(1, 7, 10, 100.0, 70.0, 1.0), rep(2, 7, 20, 100.0, 70.0, 1.0), rep(3, 7, 50, 150.0, 100.0, 1.0)];
        let g = compare_game(&exp(40), 7, &rs);
        assert_eq!(g.verdict, "not_enough");
        assert!(g.text.starts_with("Still learning") && g.text.contains("2 of 3"), "{}", g.text);
    }

    #[test]
    fn reports_from_before_the_double_present_fix_dont_count() {
        let mut old = rep(1, 7, 5, 150.0, 30.0, 100.0);
        old.frames_v = 0;
        let rs = [old, rep(2, 7, 10, 75.0, 30.0, 50.0), rep(3, 7, 20, 80.0, 30.0, 55.0)];
        let refs: Vec<&Report> = rs.iter().collect();
        assert!(!usable(&rs[0]));
        let b = baselines(&rs);
        assert_eq!((b[0].sessions, b[0].floor.is_none()), (2, true));
        assert!(noise_floor(&refs[1..]).is_none());
    }

    #[test]
    fn normal_latency_needs_enough_sessions_that_report_it() {
        use crate::modules::perfcheck::frames::Presentation;
        let mut rs: Vec<Report> = (0..4).map(|k| rep(k, 7, 10 + k, 100.0, 70.0, 1.0)).collect();
        for (r, l) in rs.iter_mut().zip([None, Some(30.0), Some(20.0), Some(25.0)]) {
            r.stats.presentation = Some(Presentation { latency_ms: l, ..Default::default() });
        }
        assert_eq!(baselines(&rs)[0].latency_ms, Some(25.0));
        rs[3].stats.presentation.as_mut().unwrap().frame_gen = Some("AMD AFMF".into());
        assert_eq!(baselines(&rs)[0].latency_ms, None);
    }

    #[test]
    fn usual_low_and_hitches_skip_sessions_without_a_hitch_count() {
        let mut rs: Vec<Report> = [(100.0, 70.0, 1.0), (110.0, 60.0, 3.0), (90.0, 80.0, 2.0)]
            .iter()
            .enumerate()
            .map(|(k, &(f, l, h))| rep(k as i64, 7, 10 + k as i64, f, l, h))
            .collect();
        let b = &baselines(&rs)[0];
        assert_eq!((b.low1_fps, b.hitches_per_min), (Some(70.0), Some(2.0)));
        rs[0].stats.frames.as_mut().unwrap().over50_per_min = None;
        assert_eq!(baselines(&rs)[0].hitches_per_min, Some(2.5));
    }

    #[test]
    fn short_and_partial_sessions_ignored_and_undo_ends_after() {
        let mut short = rep(2, 7, 50, 200.0, 150.0, 0.0);
        short.measured_s = 60;
        let mut e = exp(40);
        e.undone_at = Some(60);
        let rs = vec![rep(1, 7, 10, 100.0, 70.0, 1.0), short, rep(3, 7, 70, 200.0, 150.0, 0.0)];
        assert_eq!(compare_game(&e, 7, &rs).verdict, "not_enough");
    }

    #[test]
    fn evaluate_ranks_worst_first_and_finds_games() {
        let mut rs = Vec::new();
        for (game, i) in [(1, 0), (2, 10)] {
            for k in 0..3 {
                rs.push(rep(i + k, game, 10 + k, 100.0, 70.0, 1.0));
            }
        }
        rs.push(rep(100, 1, 50, 120.0, 85.0, 1.0));
        rs.push(rep(101, 2, 50, 80.0, 50.0, 1.0));
        rs.push(rep(102, 1, 60, 121.0, 86.0, 1.0));
        rs.push(rep(103, 2, 60, 81.0, 51.0, 1.0));
        let r = evaluate(&exp(40), &rs, true);
        assert_eq!(r.verdict, "worse");
        assert_eq!(r.games.len(), 2);
        assert!(r.can_undo);
    }

    #[test]
    fn noise_floor_bounds_and_spread() {
        let rs = [rep(1, 1, 1, 100.0, 1.0, 0.0), rep(2, 1, 2, 100.0, 1.0, 0.0), rep(3, 1, 3, 100.0, 1.0, 0.0)];
        let refs: Vec<&Report> = rs.iter().collect();
        assert_eq!(noise_floor(&refs), Some(Floor { fps: 0.03, low: 0.045, hitch: 1.0, wide: false }));
        assert_eq!(noise_floor(&refs[..2]), None);
        // Like the first two real WoW sessions plus one more: FPS ~9% apart,
        // lows and stutters ~2x apart.
        let rs = [rep(1, 1, 1, 73.6, 15.5, 111.0), rep(2, 1, 2, 80.4, 30.3, 58.0), rep(3, 1, 3, 77.0, 22.0, 80.0)];
        let refs: Vec<&Report> = rs.iter().collect();
        let f = noise_floor(&refs).unwrap();
        assert!((f.fps - 2.0 * 3.4 / 77.0).abs() < 1e-3, "{f:?}");
        assert_eq!(f.low, 0.40);
        // 111, 58, 80 a minute: 2 x sample SD.
        assert!((f.hitch - 2.0 * 709f32.sqrt()).abs() < 1e-2, "{f:?}");
        assert!(!f.wide);
        // Real WoW sessions 4-6: two nearly equal, one far off. The median
        // absolute deviation gave 0.5% here; the spread is closer to 20%.
        let rs = [rep(1, 1, 1, 80.4, 30.0, 50.0), rep(2, 1, 2, 95.9, 30.0, 50.0), rep(3, 1, 3, 80.2, 30.0, 50.0)];
        let refs: Vec<&Report> = rs.iter().collect();
        let f = noise_floor(&refs).unwrap();
        assert!(f.fps > 0.18 && f.fps < 0.25, "{f:?}");
        // Swings past the cap are flagged.
        let rs = [rep(1, 1, 1, 50.0, 1.0, 0.0), rep(2, 1, 2, 100.0, 1.0, 0.0), rep(3, 1, 3, 150.0, 1.0, 0.0)];
        let refs: Vec<&Report> = rs.iter().collect();
        assert!(noise_floor(&refs).unwrap().wide);
    }

    #[test]
    fn floor_uses_only_recent_sessions() {
        // Ten steady sessions after three wild old ones: the old ones fade out.
        let mut rs = vec![rep(1, 1, 1, 50.0, 10.0, 0.0), rep(2, 1, 2, 150.0, 10.0, 0.0), rep(3, 1, 3, 20.0, 10.0, 0.0)];
        rs.extend((0..10).map(|k| rep(10 + k, 1, 10 + k, 100.0, 70.0, 1.0)));
        let refs: Vec<&Report> = rs.iter().collect();
        assert_eq!(noise_floor(&refs).unwrap().fps, 0.03);
        let b = &baselines(&rs)[0];
        assert_eq!((b.sessions, b.avg_fps), (13, Some(100.0)));
    }

    #[test]
    fn caveat_names_the_driver() {
        let mut a = rep(1, 7, 10, 100.0, 70.0, 1.0);
        let mut b = rep(2, 7, 50, 100.0, 70.0, 1.0);
        a.fingerprint = Some(Fingerprint { gpu_driver: "1".into(), display: "d".into(), power_plan: "p".into(), ..Default::default() });
        b.fingerprint = Some(Fingerprint { gpu_driver: "2".into(), display: "d".into(), power_plan: "q".into(), ..Default::default() });
        let c = caveat("boost", &[&a], &[&b]).unwrap();
        assert!(c.starts_with("Your graphics driver also changed"), "{c}");
    }

    fn with_settings(mut r: Report, view: &str) -> Report {
        r.game_settings = Some([("graphicsviewdistance".to_string(), view.to_string())].into());
        r
    }

    #[test]
    fn learning_restarts_when_game_settings_change() {
        // Two sessions before FX read settings, then two at new settings.
        let rs = vec![
            rep(1, 6, 10, 95.0, 37.0, 55.0),
            rep(2, 6, 20, 96.0, 38.0, 54.0),
            with_settings(rep(3, 6, 30, 80.0, 36.0, 56.0), "1"),
            with_settings(rep(4, 6, 40, 82.0, 36.0, 50.0), "1"),
        ];
        let b = &baselines(&rs)[0];
        assert_eq!((b.sessions, b.settings_changed, b.floor.is_none()), (2, true, true));
        // A change judged against history keeps only the latest settings group.
        let g = compare_game(&exp(35), 6, &rs);
        assert!(g.text.contains("1 of 3"), "{}", g.text);
        // Unchanged settings: nothing is left out.
        let same: Vec<Report> = rs[2..].to_vec();
        assert!(!baselines(&same)[0].settings_changed);
    }

    #[test]
    fn caveat_names_changed_game_settings() {
        let a = with_settings(rep(1, 7, 10, 100.0, 70.0, 1.0), "1");
        let b = with_settings(rep(2, 7, 50, 100.0, 70.0, 1.0), "3");
        let c = caveat("gamemode", &[&a], &[&b]).unwrap();
        assert!(c.starts_with("The game's graphics settings also changed"), "{c}");
        assert!(caveat("gamemode", &[&a], &[&a]).is_none());
    }
}
