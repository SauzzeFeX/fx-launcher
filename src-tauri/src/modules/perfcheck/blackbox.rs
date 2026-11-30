//! Stutter black box: what the PC was doing in the seconds with the worst
//! stutters, next to what was usual for the session. Built only from the
//! per-second samples FX already records. It describes; it doesn't claim a
//! cause, and the verdict doesn't use it.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::{frames, Sample};

/// At most this many stutter moments per report.
pub const MAX_MOMENTS: usize = 5;
/// Moments closer than this (seconds) count as one; the worst one is kept.
const MIN_GAP_S: f32 = 5.0;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Readings {
    pub gpu: Option<f32>,
    pub cpu: Option<f32>,
    pub thread: Option<f32>,
    pub disk: Option<f32>,
    pub hard_faults: Option<f32>,
    pub dpc: Option<f32>,
    pub perf_limit: Option<f32>,
    pub ram: Option<f32>,
    /// dBm.
    pub wifi_signal: Option<f32>,
    /// Share of Wi-Fi frames resent or lost, 0-100.
    pub wifi_retry: Option<f32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Moment {
    /// Seconds since the game started.
    pub t: u32,
    pub stutters: u32,
    /// Slowest frame in that second, ms.
    pub worst_ms: f32,
    pub at: Readings,
    /// The busiest background program in that second and its % of the whole PC.
    /// Stays on this PC: never part of the opt-in summary.
    pub top_program: Option<String>,
    pub top_program_cpu: Option<f32>,
    /// A Wi-Fi background scan ran around then. None when not on Wi-Fi.
    pub wifi_scan: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct BlackBox {
    /// Medians over the counted gameplay seconds.
    pub usual: Readings,
    pub moments: Vec<Moment>,
}

fn readings(s: &Sample) -> Readings {
    Readings {
        gpu: s.gpu,
        cpu: s.cpu,
        thread: s.thread,
        disk: s.disk,
        hard_faults: s.hard_faults,
        dpc: s.dpc,
        perf_limit: s.perf_limit,
        ram: s.ram,
        wifi_signal: s.wifi.and_then(|w| w.rssi).map(|v| v as f32),
        wifi_retry: s.wifi.and_then(|w| w.retry),
    }
}

/// Whether a Wi-Fi scan ran around sample `i`: one finished from a second
/// before to four after (a scan takes a few seconds and reports at its end).
/// None when that second wasn't on Wi-Fi.
pub fn scan_near(samples: &[Sample], i: usize) -> Option<bool> {
    let t = samples.get(i)?.t;
    samples[i].wifi?;
    let window = samples[i.saturating_sub(3)..(i + 8).min(samples.len())].iter();
    Some(window.filter(|s| (t - 1.0..=t + 4.0).contains(&s.t)).any(|s| s.wifi.is_some_and(|w| w.scans > 0)))
}

pub(super) fn median(mut v: Vec<f32>) -> Option<f32> {
    if v.is_empty() {
        return None;
    }
    v.sort_unstable_by(f32::total_cmp);
    Some(v[v.len() / 2])
}

/// `stutters` is per sample (same indexes as `samples`); only `counted`
/// samples are considered. None when no counted second had a stutter.
pub fn black_box(samples: &[Sample], counted: &HashSet<usize>, stutters: &[u32]) -> Option<BlackBox> {
    let worst = |s: &Sample| s.frames.iter().max().map(|&w| w as f32 / frames::UNIT);
    let mut cands: Vec<(usize, f32)> = (0..samples.len())
        .filter(|i| counted.contains(i) && stutters.get(*i).copied().unwrap_or(0) > 0)
        .filter_map(|i| Some((i, worst(&samples[i])?)))
        .collect();
    if cands.is_empty() {
        return None;
    }
    cands.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut picked: Vec<(usize, f32)> = Vec::new();
    for (i, w) in cands {
        if picked.len() == MAX_MOMENTS {
            break;
        }
        if picked.iter().all(|(j, _)| (samples[*j].t - samples[i].t).abs() >= MIN_GAP_S) {
            picked.push((i, w));
        }
    }
    picked.sort_by(|a, b| samples[a.0].t.total_cmp(&samples[b.0].t));

    let used: Vec<&Sample> = (0..samples.len()).filter(|i| counted.contains(i)).map(|i| &samples[i]).collect();
    let med = |f: fn(&Sample) -> Option<f32>| median(used.iter().filter_map(|s| f(s)).collect());
    let usual = Readings {
        gpu: med(|s| s.gpu),
        cpu: med(|s| s.cpu),
        thread: med(|s| s.thread),
        disk: med(|s| s.disk),
        hard_faults: med(|s| s.hard_faults),
        dpc: med(|s| s.dpc),
        perf_limit: med(|s| s.perf_limit),
        ram: med(|s| s.ram),
        wifi_signal: med(|s| s.wifi.and_then(|w| w.rssi).map(|v| v as f32)),
        wifi_retry: med(|s| s.wifi.and_then(|w| w.retry)),
    };
    let moments = picked
        .into_iter()
        .map(|(i, w)| {
            let s = &samples[i];
            Moment {
                t: s.t.max(0.0) as u32,
                stutters: stutters[i],
                worst_ms: (w * 10.0).round() / 10.0,
                at: readings(s),
                top_program: s.top_bg.as_ref().map(|(n, _)| n.clone()),
                top_program_cpu: s.top_bg.as_ref().map(|(_, c)| *c),
                wifi_scan: scan_near(samples, i),
            }
        })
        .collect();
    Some(BlackBox { usual, moments })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn smp(t: f32, worst_ms: f32, disk: f32) -> Sample {
        Sample {
            t,
            disk: Some(disk),
            frames: vec![1000, (worst_ms * frames::UNIT) as u16],
            ..Default::default()
        }
    }

    #[test]
    fn picks_worst_spaced_moments_with_usual_values() {
        let mut samples: Vec<Sample> = (0..60).map(|t| smp(t as f32, 10.0, 2.0)).collect();
        let mut stutters = vec![0u32; 60];
        // Two stutters a second apart (one moment), and three more elsewhere.
        for (t, w, d) in [(10, 80.0, 95.0), (11, 60.0, 90.0), (20, 50.0, 3.0), (30, 120.0, 4.0), (40, 40.0, 2.0)] {
            samples[t] = smp(t as f32, w, d);
            stutters[t] = 1;
        }
        samples[30].top_bg = Some(("updater.exe".into(), 12.5));
        let counted: HashSet<usize> = (0..60).collect();
        let bb = black_box(&samples, &counted, &stutters).unwrap();
        let ts: Vec<u32> = bb.moments.iter().map(|m| m.t).collect();
        assert_eq!(ts, vec![10, 20, 30, 40], "t=11 merges into t=10, sorted by time");
        assert_eq!(bb.moments[0].worst_ms, 80.0);
        assert_eq!(bb.moments[0].at.disk, Some(95.0));
        assert_eq!(bb.moments[2].top_program.as_deref(), Some("updater.exe"));
        assert_eq!(bb.usual.disk, Some(2.0));
    }

    #[test]
    fn caps_moments_and_ignores_uncounted_seconds() {
        let samples: Vec<Sample> = (0..100).map(|t| smp(t as f32, 30.0 + t as f32, 1.0)).collect();
        let stutters = vec![1u32; 100];
        let counted: HashSet<usize> = (0..50).collect();
        let bb = black_box(&samples, &counted, &stutters).unwrap();
        assert_eq!(bb.moments.len(), MAX_MOMENTS);
        assert!(bb.moments.iter().all(|m| m.t < 50));
        assert!(black_box(&samples, &counted, &[0; 100]).is_none());
    }

    #[test]
    fn wifi_scans_near_a_stutter_only_on_wifi() {
        use crate::wifi::Second;
        let mut samples: Vec<Sample> = (0..30).map(|t| smp(t as f32, 10.0, 2.0)).collect();
        let mut stutters = vec![0u32; 30];
        for s in samples.iter_mut().take(20) {
            s.wifi = Some(Second { rssi: Some(-62), retry: Some(4.0), scans: 0 });
        }
        // Stutters at 5 and 15; a scan finishes 3 s after the first.
        for t in [5, 15] {
            samples[t] = Sample { wifi: Some(Second { rssi: Some(-75), retry: Some(30.0), scans: 0 }), ..smp(t as f32, 90.0, 2.0) };
            stutters[t] = 1;
        }
        samples[8].wifi = Some(Second { rssi: Some(-62), retry: None, scans: 1 });
        // Off Wi-Fi from 20 on.
        samples[25] = smp(25.0, 90.0, 2.0);
        stutters[25] = 1;
        let counted: HashSet<usize> = (0..30).collect();
        let bb = black_box(&samples, &counted, &stutters).unwrap();
        let scans: Vec<Option<bool>> = bb.moments.iter().map(|m| m.wifi_scan).collect();
        assert_eq!(scans, vec![Some(true), Some(false), None]);
        assert_eq!(bb.moments[0].at.wifi_signal, Some(-75.0));
        assert_eq!(bb.usual.wifi_signal, Some(-62.0));
        assert_eq!(bb.usual.wifi_retry, Some(4.0));
    }

    #[test]
    fn old_reports_without_it_still_load() {
        let bb: BlackBox = serde_json::from_str("{}").unwrap();
        assert!(bb.moments.is_empty());
    }
}
