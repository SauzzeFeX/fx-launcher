//! What a session may look like when it leaves the PC. FX never sends it:
//! the player saves the Wi-Fi log to a file and decides whether to send it.
//!
//! `SessionSummary`: only numbers and values from closed lists. No game name,
//! no paths, no hardware names, no timestamps, no ids, no free text.
//!
//! `WifiLog` (W4 evidence) adds, per Wi-Fi session, the Wi-Fi and connection
//! numbers, how long the scan hold was on, the day (not the time), the game's
//! policy, and "game 1", "game 2"… instead of names. Once per log: the FX
//! version, the Windows build, the hold setting, and the Wi-Fi adapter's
//! model and driver version (filtered to look like one). Never the network
//! name, access point, location, addresses or serial numbers.

use serde::Serialize;

use super::{frames, Report, ScanShadow};
use crate::compat::Policy;

pub const SCHEMA_VERSION: u32 = 1;

const VERDICTS: [&str; 6] = ["gpu", "cpu", "capped", "mixed", "unknown", "too_short"];
const CONFIDENCES: [&str; 3] = ["high", "medium", "low"];

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub schema: u32,
    pub verdict: &'static str,
    pub confidence: &'static str,
    pub partial: bool,
    /// Rounded to whole minutes so it can't line up with a specific session.
    pub session_min: u32,
    pub measured_min: u32,
    pub share_gpu: f32,
    pub share_cpu: f32,
    pub share_capped: f32,
    pub avg_gpu: Option<f32>,
    pub avg_cpu: Option<f32>,
    pub avg_thread: Option<f32>,
    pub avg_fps: Option<f32>,
    pub low1_fps: Option<f32>,
    pub stutters_per_min: Option<f32>,
    pub gpu_limited_share: Option<f32>,
    pub dropped_share: Option<f32>,
    pub present_mode: Option<&'static str>,
    pub pacing_ms: Option<f32>,
    pub avg_perf_limit: Option<f32>,
    pub avg_dpc: Option<f32>,
    pub avg_hard_faults: Option<f32>,
    pub fx_cpu: Option<f32>,
}

/// A value from a closed list, or None when the input isn't on it.
fn closed(v: &str, list: &[&'static str]) -> Option<&'static str> {
    list.iter().copied().find(|x| *x == v)
}

pub fn summarize(r: &Report) -> SessionSummary {
    let s = &r.stats;
    let f = s.frames.as_ref();
    let p = s.presentation.as_ref();
    SessionSummary {
        schema: SCHEMA_VERSION,
        verdict: closed(&r.verdict, &VERDICTS).unwrap_or("unknown"),
        confidence: closed(&r.confidence, &CONFIDENCES).unwrap_or("low"),
        partial: r.partial,
        session_min: (r.session_s + 30) / 60,
        measured_min: (r.measured_s + 30) / 60,
        share_gpu: r.shares.gpu,
        share_cpu: r.shares.cpu,
        share_capped: r.shares.capped,
        avg_gpu: s.avg_gpu,
        avg_cpu: s.avg_cpu,
        avg_thread: s.avg_thread,
        avg_fps: f.map(|f| f.avg_fps),
        low1_fps: f.map(|f| f.low1_fps),
        stutters_per_min: f.map(|f| f.stutters_per_min),
        gpu_limited_share: p.and_then(|p| p.gpu_limited_share),
        dropped_share: p.and_then(|p| p.dropped_share),
        present_mode: p.and_then(|p| p.present_mode.as_deref()).and_then(|m| closed(m, &frames::PRESENT_MODES)),
        pacing_ms: p.and_then(|p| p.pacing_ms),
        avg_perf_limit: s.avg_perf_limit,
        avg_dpc: s.avg_dpc,
        avg_hard_faults: s.avg_hard_faults,
        fx_cpu: s.fx_cpu,
    }
}

/// 2: adds the Wi-Fi adapter's model and driver version.
pub const WIFI_LOG_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WifiLog {
    pub format: &'static str,
    pub version: u32,
    pub fx: &'static str,
    /// Windows build, e.g. "26200.7171" (digits and dots only).
    pub windows: Option<String>,
    /// Whether the scan hold setting is on now.
    pub hold_setting: bool,
    /// The Wi-Fi adapter's model, e.g. "Intel(R) Wi-Fi 6E AX211 160MHz",
    /// read when the log is saved.
    pub adapter: Option<String>,
    /// Its driver version, e.g. "23.60.0.10" (digits and dots only).
    pub driver: Option<String>,
    pub sessions: Vec<WifiSession>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WifiSession {
    /// "2026-11-30" (UTC), never the time.
    pub day: String,
    /// "game 1", "game 2"… in the order the games first appear in this log.
    pub game: String,
    /// "standard" | "strict"
    pub policy: &'static str,
    #[serde(flatten)]
    pub summary: SessionSummary,
    pub wifi_signal: Option<f32>,
    pub wifi_retry: Option<f32>,
    pub wifi_searches: Option<u32>,
    /// Counted seconds with the scan hold on.
    pub hold_s: Option<u32>,
    pub scan_shadow: Option<ScanShadow>,
    pub net_rtt_ms: Option<f32>,
    pub net_pause_ms: Option<u32>,
    pub net_resends: Option<u32>,
}

/// "YYYY-MM-DD" for a unix time, UTC (Howard Hinnant's civil_from_days).
fn day(unix: i64) -> String {
    let z = unix.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + (m <= 2) as i64)
}

/// A model name made of the characters adapter names use; anything else
/// (a renamed adapter, odd text) is dropped, not trimmed.
fn adapter_model(s: &str) -> Option<String> {
    let s = s.trim();
    let ok = |c: char| c.is_ascii_alphanumeric() || " ()-._/+#,&".contains(c);
    (!s.is_empty() && s.len() <= 80 && s.chars().all(ok)).then(|| s.to_string())
}

fn version_text(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty() && s.len() <= 32 && s.chars().all(|c| c.is_ascii_digit() || c == '.')).then(|| s.to_string())
}

/// The sessions played over Wi-Fi, oldest first. `policy` gives a game's
/// policy now (None: the game was removed, counted as standard). `adapter`
/// is the Wi-Fi adapter's model and driver version as Windows reports them.
pub fn wifi_log(reports: &[Report], policy: impl Fn(i64) -> Option<Policy>, hold_setting: bool, adapter: Option<(String, Option<String>)>) -> WifiLog {
    let mut on_wifi: Vec<&Report> = reports.iter().filter(|r| r.stats.wifi_searches.is_some()).collect();
    on_wifi.sort_by_key(|r| r.created_at);
    let mut games: Vec<i64> = Vec::new();
    let sessions = on_wifi
        .iter()
        .map(|r| {
            let n = games.iter().position(|&g| g == r.item_id).unwrap_or_else(|| {
                games.push(r.item_id);
                games.len() - 1
            });
            let s = &r.stats;
            WifiSession {
                day: day(r.created_at),
                game: format!("game {}", n + 1),
                policy: if policy(r.item_id) == Some(Policy::Strict) { "strict" } else { "standard" },
                summary: summarize(r),
                wifi_signal: s.wifi_signal,
                wifi_retry: s.wifi_retry,
                wifi_searches: s.wifi_searches,
                hold_s: s.wifi_hold_s,
                scan_shadow: s.wifi_scan_shadow,
                net_rtt_ms: s.net_rtt_ms,
                net_pause_ms: s.net_pause_ms,
                net_resends: s.net_resends,
            }
        })
        .collect();
    let windows = reports
        .iter()
        .max_by_key(|r| r.created_at)
        .and_then(|r| r.fingerprint.as_ref())
        .map(|f| f.windows.clone())
        .filter(|w| !w.is_empty() && w.len() <= 20 && w.chars().all(|c| c.is_ascii_digit() || c == '.'));
    let model = adapter.as_ref().and_then(|(m, _)| adapter_model(m));
    // A driver version alone says nothing useful.
    let driver = model.as_ref().and(adapter.as_ref()).and_then(|(_, d)| d.as_deref()).and_then(version_text);
    WifiLog { format: "fx-wifi-log", version: WIFI_LOG_VERSION, fx: env!("CARGO_PKG_VERSION"), windows, hold_setting, adapter: model, driver, sessions }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::perfcheck::{Finding, Shares, Stats};

    /// Adding a field to SessionSummary must be a deliberate edit here too.
    const ALLOWED: [&str; 23] = [
        "schema", "verdict", "confidence", "partial", "sessionMin", "measuredMin", "shareGpu", "shareCpu",
        "shareCapped", "avgGpu", "avgCpu", "avgThread", "avgFps", "low1Fps", "stuttersPerMin", "gpuLimitedShare",
        "droppedShare", "presentMode", "pacingMs", "avgPerfLimit", "avgDpc", "avgHardFaults", "fxCpu",
    ];

    fn report(secret: &str, verdict: &str, mode: &str) -> Report {
        Report {
            id: 42,
            item_id: 7,
            game: secret.into(),
            created_at: 1_700_000_000,
            partial: false,
            session_s: 1799,
            measured_s: 1500,
            verdict: verdict.into(),
            confidence: "high".into(),
            headline: secret.into(),
            summary: secret.into(),
            tips: vec![secret.into()],
            shares: Shares { gpu: 0.7, cpu: 0.2, capped: 0.1, ..Default::default() },
            stats: Stats {
                cpu_name: secret.into(),
                gpu_name: Some(secret.into()),
                avg_gpu: Some(90.0),
                frames: Some(frames::FrameStats { avg_fps: 120.0, low1_fps: 80.0, ..Default::default() }),
                presentation: Some(frames::Presentation { present_mode: Some(mode.into()), ..Default::default() }),
                // Wi-Fi readings stay local.
                wifi_signal: Some(-61.0),
                wifi_retry: Some(7.5),
                wifi_searches: Some(4321),
                // So do the game's network readings.
                net_rtt_ms: Some(87.25),
                net_pause_ms: Some(65432),
                net_resends: Some(9876),
                wifi_scan_shadow: Some(crate::modules::perfcheck::ScanShadow { seconds: 76543, stall_seconds: 6547, scans: 3217, scans_in_stall: 2909 }),
                ..Default::default()
            },
            findings: vec![Finding { id: secret.into(), important: true, title: secret.into(), detail: secret.into(), steps: vec![], link: Some(secret.into()) }],
            notes: vec![secret.into()],
            timeline: vec![],
            frame_timing: "ok".into(),
            // The Windows build stays local.
            fingerprint: Some(crate::modules::proof::Fingerprint { windows: "26200.7171".into(), ..Default::default() }),
            black_box: None,
            frames_v: 2,
            auto: false,
            // Addon names are free text from the player's PC: must not reach the summary.
            addons: Some(crate::wow_addon::AddonStats {
                loads: 1,
                profiler_on: true,
                addons: vec![crate::wow_addon::AddonTime { name: secret.into(), avg_ms: 1.0, ..Default::default() }],
                loaded: vec![secret.into()],
                ..Default::default()
            }),
            // Game settings stay local too.
            places: vec![crate::wow_addon::Place { from: 0, to: 10, kind: crate::wow_addon::PlaceKind::Raid }],
            game_settings: Some([("graphicsviewdistance".to_string(), "1".to_string())].into()),
            warm_up: Some(secret.into()),
            drift: None,
            // So does the list of apps that ran beside the game.
            apps: Some(vec!["Discord".into()]),
        }
    }

    #[test]
    fn only_allowlisted_keys_and_no_free_text() {
        let secret = r"C:\Users\someone\Games\SecretGame\game.exe";
        let json = serde_json::to_value(summarize(&report(secret, "gpu", "Hardware: Independent Flip"))).unwrap();
        let keys: Vec<&str> = json.as_object().unwrap().keys().map(|k| k.as_str()).collect();
        for k in &keys {
            assert!(ALLOWED.contains(k), "key {k} is not on the allowlist");
        }
        assert_eq!(keys.len(), ALLOWED.len());
        let text = json.to_string();
        for bad in ["someone", "SecretGame", "Users", "1700000000", "\"42\"", ":42,", "-61", "7.5", "4321", "87.25", "65432", "9876", "76543", "6547", "3217", "2909", "26200", "Discord"] {
            assert!(!text.contains(bad), "{bad} leaked: {text}");
        }
        assert_eq!(json["sessionMin"], 30);
        assert_eq!(json["presentMode"], "Hardware: Independent Flip");
    }

    #[test]
    fn strings_outside_closed_lists_are_dropped() {
        let s = summarize(&report("x", "C:\\leak", "C:\\leak"));
        assert_eq!(s.verdict, "unknown");
        assert_eq!(s.present_mode, None);
    }

    #[test]
    fn wifi_log_keeps_numbers_and_drops_names() {
        let secret = r"C:\Users\someone\Games\SecretGame\game.exe";
        let mut a = report(secret, "gpu", "Hardware: Independent Flip");
        a.stats.wifi_hold_s = Some(1234);
        let mut wired = report(secret, "gpu", "x");
        wired.stats.wifi_searches = None;
        let mut b = report("OtherGame", "cpu", "x");
        (b.item_id, b.created_at) = (8, 1_600_000_000);
        let adapter = Some(("Intel(R) Wi-Fi 6E AX211 160MHz".to_string(), Some("23.60.0.10".to_string())));
        let log = wifi_log(&[a, wired, b], |id| (id == 7).then_some(Policy::Strict), true, adapter);
        assert_eq!(log.sessions.len(), 2, "the wired session is left out");
        let json = serde_json::to_value(&log).unwrap();
        let text = json.to_string();
        for bad in ["someone", "SecretGame", "OtherGame", "Users", "1700000000", "1600000000", "\"42\"", ":42,", ":7,", ":8,", "Discord", "graphicsviewdistance"] {
            assert!(!text.contains(bad), "{bad} leaked: {text}");
        }
        // Oldest first, named by order of appearance, with each game's policy.
        let s = &json["sessions"];
        assert_eq!((s[0]["day"].as_str(), s[0]["game"].as_str(), s[0]["policy"].as_str()), (Some("2020-09-13"), Some("game 1"), Some("standard")));
        assert_eq!((s[1]["day"].as_str(), s[1]["game"].as_str(), s[1]["policy"].as_str()), (Some("2023-11-14"), Some("game 2"), Some("strict")));
        assert_eq!(s[1]["holdS"], 1234);
        assert_eq!(s[1]["wifiSearches"], 4321);
        assert_eq!(s[1]["scanShadow"]["scansInStall"], 2909);
        assert_eq!(json["windows"], "26200.7171");
        assert_eq!(json["holdSetting"], true);
        assert_eq!(json["adapter"], "Intel(R) Wi-Fi 6E AX211 160MHz");
        assert_eq!(json["driver"], "23.60.0.10");
        let top = ["format", "version", "fx", "windows", "holdSetting", "adapter", "driver", "sessions"];
        for k in json.as_object().unwrap().keys() {
            assert!(top.contains(&k.as_str()), "key {k} is not on the allowlist");
        }
        // Session keys: the upload summary's plus a fixed Wi-Fi set.
        let wifi_keys = ["day", "game", "policy", "wifiSignal", "wifiRetry", "wifiSearches", "holdS", "scanShadow", "netRttMs", "netPauseMs", "netResends"];
        for k in s[1].as_object().unwrap().keys() {
            assert!(ALLOWED.contains(&k.as_str()) || wifi_keys.contains(&k.as_str()), "key {k} is not on the allowlist");
        }
    }

    #[test]
    fn wifi_log_windows_build_must_look_like_one() {
        let mut r = report("x", "gpu", "x");
        r.fingerprint = Some(crate::modules::proof::Fingerprint { windows: r"C:\leak".into(), ..Default::default() });
        assert_eq!(wifi_log(&[r], |_| None, false, None).windows, None);
    }

    #[test]
    fn wifi_log_adapter_text_must_look_like_a_model_name() {
        let log = |m: &str, d: &str| {
            let l = wifi_log(&[report("x", "gpu", "x")], |_| None, false, Some((m.to_string(), Some(d.to_string()))));
            (l.adapter, l.driver)
        };
        assert_eq!(
            log(" Realtek RTL8852BE WiFi 6 802.11ax PCIe Adapter ", "6001.15.155.0"),
            (Some("Realtek RTL8852BE WiFi 6 802.11ax PCIe Adapter".into()), Some("6001.15.155.0".into()))
        );
        // A path, an e-mail, a non-ASCII rename or a long text is dropped whole.
        let long = "A".repeat(81);
        for bad in [r"C:\Users\someone", "someone@example.com", "Wi-Fi de José", long.as_str()] {
            assert_eq!(log(bad, "1.0"), (None, None), "{bad}: no model, and no driver without one");
        }
        assert_eq!(log("Intel Wi-Fi", "1.0 beta").1, None);
        assert_eq!(wifi_log(&[report("x", "gpu", "x")], |_| None, false, Some(("Intel Wi-Fi".into(), None))).driver, None);
    }

    #[test]
    fn days_are_utc_calendar_dates() {
        assert_eq!(day(0), "1970-01-01");
        assert_eq!(day(951_782_400), "2000-02-29");
        assert_eq!(day(1_798_761_599), "2026-12-31");
    }
}
