//! Stutter black box: what the PC was doing in the seconds with the worst
//! stutters, next to what was usual for the session. Built only from the
//! per-second samples FX already records. It describes; it doesn't claim a
//! cause, and the verdict doesn't use it. Each moment lists what stood out
//! (`signs`): a reading both high and well above usual, as a fixed label.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::{frames, wait_at, Sample, Wait};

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
    /// Round-trip time of the game's connections, ms.
    pub net_rtt: Option<f32>,
    /// Longest wait for the game's incoming data that ended in that second, ms.
    pub net_pause: Option<f32>,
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
    /// What stood out in that second (see `signs`). May be a coincidence.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub signs: Vec<String>,
    /// What that second's slowest frame was waiting on, when PresentMon said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slow_frame: Option<frames::FrameKind>,
    /// The stutter happened during a wait for game data this long (ms). Only
    /// when such waits were rare this session. Seen together; not a cause.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait_ms: Option<u32>,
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
        net_rtt: s.net.and_then(|n| n.rtt_ms).map(|v| v as f32),
        net_pause: s.net.and_then(|n| n.gap_ms).map(|v| v as f32),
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

// A sign needs a reading that is high on its own and well above the
// session's usual, so a PC that always runs that way isn't flagged at
// every stutter. Kept strict: a missed sign costs less than a wrong one.
const THREAD_MAXED: f32 = 95.0;
const DISK_BUSY: f32 = 60.0;
/// Page reads a second, PC-wide (\Memory\Page Reads/sec): games that stream
/// assets run in the hundreds, so only a lot well above usual counts.
const PAGE_READS: f32 = 1500.0;
const VRAM_FULL: f32 = 95.0;
const SHARED_SPILL_MB: f32 = 256.0;
const SPEED_LIMITED: f32 = 15.0;
const DPC_HIGH: f32 = 2.0;
const BG_BUSY: f32 = 15.0;
const RAM_FULL: f32 = 92.0;
const WIFI_RESENT: f32 = 20.0;
/// Share of seconds near a Wi-Fi search (the window `scan_near` uses) above
/// which searches are routine on this PC: a stutter would land near one by
/// chance about this often (if stutters fall evenly), so one near a stutter
/// isn't a sign. Needs `SCANS_MIN_S` seconds on Wi-Fi to say.
const SCANS_ROUTINE: f32 = 0.15;
const SCANS_MIN_S: usize = 60;

/// The session's usual values, including ones the report doesn't show.
struct Usual {
    shown: Readings,
    shared_vram: Option<f32>,
    /// The busiest other program's CPU share (0 when none was busy).
    bg: Option<f32>,
    /// Wi-Fi searches happen often enough to be routine.
    scans_routine: bool,
}

/// What stood out in sample `s` against `u`. `real_vram`: the game's card
/// has its own memory (built-in chips read as full all the time).
fn signs(s: &Sample, u: &Usual, real_vram: bool, wifi_scan: Option<bool>) -> Vec<String> {
    // High on its own, and at least `by` above usual.
    let up = |at: Option<f32>, usual: Option<f32>, min: f32, by: f32| at.is_some_and(|a| a >= min && a >= usual.unwrap_or(0.0) + by);
    // High on its own, and at least `k` times usual.
    let times = |at: Option<f32>, usual: Option<f32>, min: f32, k: f32| at.is_some_and(|a| a >= min && a >= usual.unwrap_or(0.0) * k);
    let w = &u.shown;
    let checks = [
        (up(s.thread, w.thread, THREAD_MAXED, 10.0), "Game thread maxed out"),
        (up(s.disk, w.disk, DISK_BUSY, 30.0) || times(s.hard_faults, w.hard_faults, PAGE_READS, 5.0), "Loading from disk"),
        (
            real_vram && s.vram.is_some_and(|v| v >= VRAM_FULL) && up(s.shared_vram, u.shared_vram, SHARED_SPILL_MB, SHARED_SPILL_MB),
            "Video memory full",
        ),
        (up(s.perf_limit, w.perf_limit, SPEED_LIMITED, 10.0), "Processor held below full speed"),
        (times(s.dpc, w.dpc, DPC_HIGH, 3.0), "Drivers busy (DPC)"),
        (up(s.top_bg.as_ref().map(|(_, c)| *c), u.bg, BG_BUSY, 10.0), "Another program busy"),
        (up(s.ram, w.ram, RAM_FULL, 3.0), "RAM nearly full"),
        (wifi_scan == Some(true) && !u.scans_routine, "Wi-Fi searching for networks"),
        (up(s.wifi.and_then(|x| x.retry), w.wifi_retry, WIFI_RESENT, 15.0), "Wi-Fi resending data"),
    ];
    checks.into_iter().filter(|(hit, _)| *hit).map(|(_, l)| l.to_string()).collect()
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
/// `real_vram`: the game's graphics card has its own memory.
/// `waits`: the session's rare waits for game data (empty when routine).
pub fn black_box(samples: &[Sample], counted: &HashSet<usize>, stutters: &[u32], real_vram: bool, waits: &[Wait]) -> Option<BlackBox> {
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
        net_rtt: med(|s| s.net.and_then(|n| n.rtt_ms).map(|v| v as f32)),
        net_pause: med(|s| s.net.and_then(|n| n.gap_ms).map(|v| v as f32)),
    };
    let near: Vec<bool> = (0..samples.len()).filter(|i| counted.contains(i)).filter_map(|i| scan_near(samples, i)).collect();
    let all = Usual {
        shown: usual.clone(),
        shared_vram: med(|s| s.shared_vram),
        bg: med(|s| Some(s.top_bg.as_ref().map_or(0.0, |(_, c)| *c))),
        scans_routine: near.len() >= SCANS_MIN_S && near.iter().filter(|x| **x).count() as f32 / near.len() as f32 >= SCANS_ROUTINE,
    };
    let moments = picked
        .into_iter()
        .map(|(i, w)| {
            let s = &samples[i];
            let wifi_scan = scan_near(samples, i);
            Moment {
                t: s.t.max(0.0) as u32,
                stutters: stutters[i],
                worst_ms: (w * 10.0).round() / 10.0,
                at: readings(s),
                top_program: s.top_bg.as_ref().map(|(n, _)| n.clone()),
                top_program_cpu: s.top_bg.as_ref().map(|(_, c)| *c),
                wifi_scan,
                signs: signs(s, &all, real_vram, wifi_scan),
                slow_frame: s.pres.slowest.and_then(|(_, k)| k),
                wait_ms: wait_at(waits, s.t),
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
        let bb = black_box(&samples, &counted, &stutters, true, &[]).unwrap();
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
        let bb = black_box(&samples, &counted, &stutters, true, &[]).unwrap();
        assert_eq!(bb.moments.len(), MAX_MOMENTS);
        assert!(bb.moments.iter().all(|m| m.t < 50));
        assert!(black_box(&samples, &counted, &[0; 100], true, &[]).is_none());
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
        let bb = black_box(&samples, &counted, &stutters, true, &[]).unwrap();
        let scans: Vec<Option<bool>> = bb.moments.iter().map(|m| m.wifi_scan).collect();
        assert_eq!(scans, vec![Some(true), Some(false), None]);
        assert_eq!(bb.moments[0].at.wifi_signal, Some(-75.0));
        assert_eq!(bb.usual.wifi_signal, Some(-62.0));
        assert_eq!(bb.usual.wifi_retry, Some(4.0));
    }

    /// A quiet second: nothing stands out.
    fn calm(t: usize) -> Sample {
        Sample {
            thread: Some(70.0),
            hard_faults: Some(20.0),
            vram: Some(80.0),
            shared_vram: Some(300.0),
            perf_limit: Some(0.0),
            dpc: Some(0.3),
            ram: Some(60.0),
            ..smp(t as f32, 10.0, 5.0)
        }
    }

    type Change<'a> = &'a dyn Fn(&mut Sample);

    /// `calm` seconds, each changed by `every`, with stutters at the given
    /// seconds changed by their own function.
    fn session(n: usize, hitches: &[(usize, Change)], every: Change) -> (Vec<Sample>, Vec<u32>) {
        let mut samples: Vec<Sample> = (0..n).map(calm).collect();
        samples.iter_mut().for_each(every);
        let mut stutters = vec![0u32; n];
        for (t, f) in hitches {
            samples[*t].frames = vec![1000, 9000];
            f(&mut samples[*t]);
            stutters[*t] = 1;
        }
        (samples, stutters)
    }

    #[test]
    fn signs_need_a_reading_high_and_above_usual() {
        use crate::wifi::Second;
        let (samples, stutters) = session(
            100,
            &[
                (10, &|s| s.thread = Some(99.0)),
                (20, &|s| s.disk = Some(85.0)),
                (30, &|s| (s.vram, s.shared_vram) = (Some(98.0), Some(900.0))),
                (40, &|s| (s.perf_limit, s.dpc) = (Some(30.0), Some(2.5))),
                (50, &|s| (s.top_bg, s.ram) = (Some(("x.exe".into(), 20.0)), Some(95.0))),
                // Just under every threshold: nothing stands out.
                (60, &|s| {
                    (s.thread, s.disk, s.hard_faults, s.perf_limit, s.dpc, s.ram) = (Some(94.0), Some(59.0), Some(1499.0), Some(14.0), Some(1.9), Some(91.0));
                    s.top_bg = Some(("x.exe".into(), 14.0));
                }),
            ],
            &|_| {},
        );
        let counted: HashSet<usize> = (0..100).collect();
        assert_eq!(stutters.iter().sum::<u32>(), 6);
        let all = |real: bool| -> Vec<Vec<String>> {
            // Check each hitch on its own so the moment cap doesn't hide one.
            [10, 20, 30, 40, 50, 60]
                .iter()
                .map(|&t| {
                    let one: Vec<u32> = (0..100).map(|i| if i == t { 1 } else { 0 }).collect();
                    black_box(&samples, &counted, &one, real, &[]).unwrap().moments[0].signs.clone()
                })
                .collect()
        };
        let want: Vec<Vec<&str>> = vec![
            vec!["Game thread maxed out"],
            vec!["Loading from disk"],
            vec!["Video memory full"],
            vec!["Processor held below full speed", "Drivers busy (DPC)"],
            vec!["Another program busy", "RAM nearly full"],
            vec![],
        ];
        assert_eq!(all(true), want);
        // Built-in graphics: memory reads as full all the time, so no sign.
        assert!(all(false)[2].is_empty());

        // A PC whose game thread is always maxed: not a sign at a stutter.
        // Page reads 5x usual and over the floor are.
        let (samples, stutters) = session(60, &[(30, &|s| s.thread = Some(100.0)), (45, &|s| s.hard_faults = Some(2000.0))], &|s| s.thread = Some(98.0));
        let counted: HashSet<usize> = (0..60).collect();
        let bb = black_box(&samples, &counted, &stutters, true, &[]).unwrap();
        assert!(bb.moments[0].signs.is_empty());
        assert_eq!(bb.moments[1].signs, ["Loading from disk"]);

        // Wi-Fi: a scan nearby, and resends well above usual.
        let wifi = |retry: f32, scans: u32| Some(Second { rssi: Some(-60), retry: Some(retry), scans });
        let (samples, stutters) = session(120, &[(10, &|s| s.wifi = wifi(40.0, 1))], &|s| s.wifi = wifi(3.0, 0));
        let counted: HashSet<usize> = (0..120).collect();
        let bb = black_box(&samples, &counted, &stutters, true, &[]).unwrap();
        assert_eq!(bb.moments[0].signs, ["Wi-Fi searching for networks", "Wi-Fi resending data"]);

        // A search every 30 seconds: a fifth of all seconds are near one, so
        // it's routine here and not a sign.
        let (samples, stutters) = session(120, &[(45, &|_| {})], &|s| s.wifi = wifi(3.0, u32::from(s.t as usize % 30 == 15)));
        let bb = black_box(&samples, &counted, &stutters, true, &[]).unwrap();
        assert_eq!(bb.moments[0].wifi_scan, Some(true));
        assert!(bb.moments[0].signs.is_empty());
        // Too few seconds on Wi-Fi to call searches routine: still a sign.
        let (samples, stutters) = session(120, &[(45, &|_| {})], &|s| s.wifi = (s.t >= 80.0).then_some(()).and(wifi(3.0, u32::from(s.t as usize == 45 || s.t as usize == 100))));
        let bb = black_box(&samples, &counted, &stutters, true, &[]).unwrap();
        assert!(bb.moments[0].signs.is_empty(), "the stutter second has no Wi-Fi reading");
        let (samples, stutters) = session(120, &[(100, &|_| {})], &|s| s.wifi = (s.t >= 80.0).then_some(()).and(wifi(3.0, u32::from(s.t as usize == 100))));
        let bb = black_box(&samples, &counted, &stutters, true, &[]).unwrap();
        assert_eq!(bb.moments[0].signs, ["Wi-Fi searching for networks"]);
    }

    #[test]
    fn a_pc_that_always_runs_hot_gets_no_signs() {
        use crate::wifi::Second;
        // Each reading high all session, and a little higher at the stutter,
        // but not well above usual.
        let hot = |s: &mut Sample, more: f32| {
            (s.thread, s.disk, s.perf_limit, s.dpc, s.ram) = (Some(96.0 + more), Some(80.0 + more), Some(30.0 + more), Some(3.0 + more), Some(93.0 + more));
            (s.hard_faults, s.vram, s.shared_vram) = (Some(2000.0 + 100.0 * more), Some(97.0), Some(900.0 + 10.0 * more));
            s.top_bg = Some(("x.exe".into(), 20.0 + more));
            s.wifi = Some(Second { rssi: Some(-60), retry: Some(40.0 + more), scans: 0 });
        };
        let (samples, stutters) = session(40, &[(20, &|s| hot(s, 2.0))], &|s| hot(s, 0.0));
        let counted: HashSet<usize> = (0..40).collect();
        let bb = black_box(&samples, &counted, &stutters, true, &[]).unwrap();
        assert!(bb.moments[0].signs.is_empty(), "{:?}", bb.moments[0].signs);
    }

    #[test]
    fn old_reports_without_it_still_load() {
        let bb: BlackBox = serde_json::from_str("{}").unwrap();
        assert!(bb.moments.is_empty());
        // A moment saved before signs existed.
        let m: Moment = serde_json::from_str(r#"{"t":5,"stutters":1,"worstMs":40.0}"#).unwrap();
        assert!(m.signs.is_empty());
    }
}
