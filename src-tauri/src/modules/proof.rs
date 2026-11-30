//! Proof of fix: did a change actually help?
//!
//! When a fix is applied (a Health fix or game boost), it's recorded with the
//! time. Performance checks before and after it are compared on frame timing:
//! average FPS, 1% lows and stutters. A change has to beat the normal
//! session-to-session wobble of that game before it's called better or worse.
//! Undo is offered for "worse" results but never done automatically.

use serde::{Deserialize, Serialize};

use super::perfcheck::Report;
use crate::db::Db;

const KEY: &str = "module.proof.experiments";
/// Sessions shorter than this (counted gameplay) aren't compared.
pub const MIN_MEASURED_S: u32 = 180;
/// How many sessions on each side are compared (medians).
const PER_SIDE: usize = 3;
/// Changes that can be judged; anything else isn't recorded.
pub const TRACKED: &[&str] = &["gamemode", "gamedvr", "gpupref", "boost"];

/// What else about the PC could explain a difference.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Fingerprint {
    pub gpu_driver: String,
    pub display: String,
    pub power_plan: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Experiment {
    pub id: i64,
    /// Health fix id, or "boost".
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
    pub stutters_per_min: f32,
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

/// Records that `fix` was just applied. Untracked fixes are ignored.
/// Returns the new comparison's id.
pub fn record(db: &Db, fix: &str, label: &str, item_id: Option<i64>, now: i64) -> anyhow::Result<Option<i64>> {
    if !TRACKED.contains(&fix) {
        return Ok(None);
    }
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut v = load(db);
    // Re-applying the same change starts a fresh comparison.
    v.retain(|e| !(e.fix == fix && e.item_id == item_id && e.undone_at.is_none()));
    let id = v.iter().map(|e| e.id).max().unwrap_or(0) + 1;
    v.push(Experiment { id, fix: fix.into(), label: label.into(), item_id, applied_at: now, undone_at: None });
    // Keep the list short: drop the oldest finished ones first.
    while v.len() > 20 {
        let i = v.iter().position(|e| e.undone_at.is_some()).unwrap_or(0);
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
        stutters_per_min: median(f.iter().map(|x| x.stutters_per_min).collect()),
    })
}

fn usable(r: &Report) -> bool {
    !r.partial && r.measured_s >= MIN_MEASURED_S && r.stats.frames.is_some()
}

/// The normal wobble between sessions of this game, as a fraction of FPS.
/// With few earlier sessions a wide default is used.
pub fn noise_band(history: &[&Report]) -> f32 {
    let fps: Vec<f32> = history.iter().filter_map(|r| r.stats.frames.as_ref().map(|f| f.avg_fps)).filter(|f| *f > 0.0).collect();
    if fps.len() < 3 {
        return 0.07;
    }
    let m = median(fps.clone());
    let mad = median(fps.iter().map(|f| (f - m).abs()).collect());
    (2.0 * mad / m).clamp(0.03, 0.25)
}

fn rel(after: f32, before: f32) -> f32 {
    if before > 0.0 {
        (after - before) / before
    } else {
        0.0
    }
}

pub fn judge(before: &Metrics, after: &Metrics, band: f32) -> &'static str {
    let fps = rel(after.avg_fps, before.avg_fps);
    let low = rel(after.low1_fps, before.low1_fps);
    // Stutters: relative to at least 1 a minute, so 0.1 -> 0.3 isn't "3x worse".
    // Stutters also need a real change of at least 1 a minute.
    let d = after.stutters_per_min - before.stutters_per_min;
    let st = d / before.stutters_per_min.max(1.0);
    let better = fps >= band || low >= band * 1.5 || (st <= -0.3 && d <= -1.0);
    let worse = fps <= -band || low <= -band * 1.5 || (st >= 0.3 && d >= 1.0);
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
    let fp = |rs: &[&Report]| rs.iter().rev().find_map(|r| r.fingerprint.clone());
    let (Some(a), Some(b)) = (fp(before), fp(after)) else { return None };
    let mut what = Vec::new();
    if a.gpu_driver != b.gpu_driver && !a.gpu_driver.is_empty() && !b.gpu_driver.is_empty() {
        what.push("your graphics driver");
    }
    if a.display != b.display && !a.display.is_empty() && !b.display.is_empty() {
        what.push("your screen resolution or refresh rate");
    }
    // Game boost switches the power plan itself.
    if fix != "boost" && a.power_plan != b.power_plan && !a.power_plan.is_empty() && !b.power_plan.is_empty() {
        what.push("your power plan");
    }
    (!what.is_empty()).then(|| format!("{} also changed in between, so part of the difference may come from that.", capitalize(&what.join(" and "))))
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

pub fn compare_game(e: &Experiment, item_id: i64, reports: &[Report]) -> GameResult {
    let mut mine: Vec<&Report> = reports.iter().filter(|r| r.item_id == item_id && usable(r)).collect();
    mine.sort_by_key(|r| r.created_at);
    let history: Vec<&Report> = mine.iter().copied().filter(|r| r.created_at < e.applied_at).collect();
    let before: Vec<&Report> = history.iter().rev().take(PER_SIDE).rev().copied().collect();
    let after: Vec<&Report> = mine
        .iter()
        .copied()
        .filter(|r| r.created_at >= e.applied_at && e.undone_at.is_none_or(|u| r.created_at < u))
        .take(PER_SIDE)
        .collect();
    let game = reports.iter().filter(|r| r.item_id == item_id).max_by_key(|r| r.created_at).map(|r| r.game.clone()).unwrap_or_default();
    let (bm, am) = (metrics(&before), metrics(&after));
    let (verdict, text) = match (&bm, &am) {
        (None, _) => ("not_enough", "No performance check with FPS from before this change.".to_string()),
        (_, None) => ("not_enough", "Run a performance check of 3 minutes or more to see if it helped.".to_string()),
        (Some(b), Some(a)) => {
            let v = judge(b, a, noise_band(&history));
            let nums = format!(
                "FPS {} → {} ({}), 1% low {} → {}, stutters {:.1} → {:.1} a minute.",
                b.avg_fps.round(),
                a.avg_fps.round(),
                pct_change(a.avg_fps, b.avg_fps),
                b.low1_fps.round(),
                a.low1_fps.round(),
                b.stutters_per_min,
                a.stutters_per_min
            );
            let lead = match v {
                "helped" => "It helped.",
                "worse" => "It made things worse.",
                _ => "No clear change: the difference is within this game's normal ups and downs.",
            };
            (v, format!("{lead} {nums}"))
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

/// Driver version(s), main display mode and power plan, read-only.
pub fn fingerprint() -> Fingerprint {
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
    let display = crate::win::displays().first().map(|d| format!("{}x{}@{}", d.width, d.height, d.current_hz)).unwrap_or_default();
    let power_plan = super::optimizer::powercfg(&["/getactivescheme"])
        .ok()
        .and_then(|o| super::optimizer::parse_active_scheme(&o))
        .map(|(g, _)| g)
        .unwrap_or_default();
    Fingerprint { gpu_driver: drivers.join(","), display, power_plan }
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
        r.stats.frames = Some(FrameStats { avg_fps: fps, low1_fps: low, stutters_per_min: st, ..Default::default() });
        r
    }

    fn exp(at: i64) -> Experiment {
        Experiment { id: 1, fix: "gamedvr".into(), label: "x".into(), item_id: None, applied_at: at, undone_at: None }
    }

    #[test]
    fn old_reports_without_new_fields_still_load() {
        let r = rep(1, 1, 1, 60.0, 50.0, 0.0);
        assert!(r.fingerprint.is_none());
        assert_eq!(r.frame_timing, "");
    }

    #[test]
    fn helped_when_beyond_noise() {
        let rs = vec![rep(1, 7, 10, 100.0, 70.0, 1.0), rep(2, 7, 20, 101.0, 71.0, 1.0), rep(3, 7, 30, 99.0, 69.0, 1.0), rep(4, 7, 50, 112.0, 80.0, 1.0)];
        let g = compare_game(&exp(40), 7, &rs);
        assert_eq!(g.verdict, "helped", "{}", g.text);
        assert_eq!((g.before_n, g.after_n), (3, 1));
        assert_eq!(g.after_ids, vec![4]);
    }

    #[test]
    fn within_noise_is_no_change() {
        let rs = vec![rep(1, 7, 10, 90.0, 60.0, 1.0), rep(2, 7, 20, 110.0, 75.0, 1.0), rep(3, 7, 30, 100.0, 70.0, 1.0), rep(4, 7, 50, 106.0, 72.0, 1.0)];
        assert_eq!(compare_game(&exp(40), 7, &rs).verdict, "no_change");
    }

    #[test]
    fn worse_and_mixed() {
        let b = Metrics { avg_fps: 100.0, low1_fps: 70.0, stutters_per_min: 1.0 };
        assert_eq!(judge(&b, &Metrics { avg_fps: 90.0, ..b.clone() }, 0.05), "worse");
        assert_eq!(judge(&b, &Metrics { stutters_per_min: 4.0, ..b.clone() }, 0.05), "worse");
        assert_eq!(judge(&b, &Metrics { avg_fps: 110.0, stutters_per_min: 4.0, ..b.clone() }, 0.05), "no_change");
        assert_eq!(judge(&Metrics { stutters_per_min: 3.0, ..b.clone() }, &Metrics { stutters_per_min: 0.5, ..b.clone() }, 0.05), "helped");
        // One extra stutter in a short session isn't "worse".
        assert_eq!(judge(&Metrics { stutters_per_min: 0.0, ..b.clone() }, &Metrics { stutters_per_min: 0.3, ..b.clone() }, 0.05), "no_change");
    }

    #[test]
    fn not_enough_without_both_sides() {
        let rs = vec![rep(1, 7, 50, 100.0, 70.0, 1.0)];
        assert_eq!(compare_game(&exp(40), 7, &rs).verdict, "not_enough");
        let rs = vec![rep(1, 7, 10, 100.0, 70.0, 1.0)];
        assert_eq!(compare_game(&exp(40), 7, &rs).verdict, "not_enough");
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
        let rs = vec![
            rep(1, 1, 10, 100.0, 70.0, 1.0),
            rep(2, 1, 50, 120.0, 85.0, 1.0),
            rep(3, 2, 10, 100.0, 70.0, 1.0),
            rep(4, 2, 50, 80.0, 50.0, 1.0),
        ];
        let r = evaluate(&exp(40), &rs, true);
        assert_eq!(r.verdict, "worse");
        assert_eq!(r.games.len(), 2);
        assert!(r.can_undo);
    }

    #[test]
    fn noise_band_bounds() {
        let rs = [rep(1, 1, 1, 100.0, 1.0, 0.0), rep(2, 1, 2, 100.0, 1.0, 0.0), rep(3, 1, 3, 100.0, 1.0, 0.0)];
        let refs: Vec<&Report> = rs.iter().collect();
        assert_eq!(noise_band(&refs), 0.03);
        assert_eq!(noise_band(&refs[..1]), 0.07);
    }

    #[test]
    fn caveat_names_the_driver() {
        let mut a = rep(1, 7, 10, 100.0, 70.0, 1.0);
        let mut b = rep(2, 7, 50, 100.0, 70.0, 1.0);
        a.fingerprint = Some(Fingerprint { gpu_driver: "1".into(), display: "d".into(), power_plan: "p".into() });
        b.fingerprint = Some(Fingerprint { gpu_driver: "2".into(), display: "d".into(), power_plan: "q".into() });
        let c = caveat("boost", &[&a], &[&b]).unwrap();
        assert!(c.starts_with("Your graphics driver also changed"), "{c}");
    }
}
