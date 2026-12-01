//! The shape a session summary would take if the user ever opts in to sharing
//! it. Nothing writes, exports or sends this yet: it exists so the privacy
//! boundary is fixed and tested before any sharing feature is built.
//!
//! Only numbers and values from closed lists. No game name, no paths, no
//! hardware names, no timestamps, no ids, no free text.
#![cfg_attr(not(test), allow(dead_code))]

use serde::Serialize;

use super::{frames, Report};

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
}
