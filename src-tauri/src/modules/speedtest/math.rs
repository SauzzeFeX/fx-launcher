//! The speed test's sums, kept free of the network so they can be tested
//! with made-up samples. A phase is a list of `Point`s: the running byte
//! total read about every 100 ms, on `Instant` time since the phase began.

use serde::{Deserialize, Serialize};

/// One reading of a phase's running byte total.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// Seconds since the phase began.
    pub t: f64,
    pub bytes: u64,
}

/// When a phase may stop and which part of it counts.
#[derive(Debug, Clone, Copy)]
pub struct Rule {
    /// Seconds left out at the start while the connections speed up.
    pub warmup: f64,
    /// Counted seconds needed before the phase may stop early.
    pub min_counted: f64,
    /// Hard stop, seconds since the phase began.
    pub max: f64,
    /// Length of one window, seconds.
    pub window: f64,
    /// Windows that must agree.
    pub windows: usize,
    /// How closely they must agree (0.05: the fastest within 5% of the slowest, relative to their mean).
    pub agree: f64,
}

/// The plan's numbers: 2 s warm-up, then three 1 s windows within 5% after
/// at least 5 counted seconds (so 7 s at the earliest), 12 s at the most.
pub const RULE: Rule = Rule { warmup: 2.0, min_counted: 5.0, max: 12.0, window: 1.0, windows: 3, agree: 0.05 };

/// Why a phase ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ended {
    /// Three windows agreed.
    Stable,
    /// The 12 s limit.
    Time,
    /// The mode's data cap ran out first: the result reads "at least".
    Cap,
}

/// Bytes at time `t`, read between the two nearest points.
pub fn bytes_at(points: &[Point], t: f64) -> f64 {
    let Some(first) = points.first() else { return 0.0 };
    if t <= first.t {
        // Before the first reading: from zero at the phase start.
        return if first.t > 0.0 { first.bytes as f64 * (t.max(0.0) / first.t) } else { first.bytes as f64 };
    }
    let i = points.partition_point(|p| p.t <= t);
    if i >= points.len() {
        return points[points.len() - 1].bytes as f64;
    }
    let (a, b) = (points[i - 1], points[i]);
    let span = b.t - a.t;
    if span <= 0.0 {
        return b.bytes as f64;
    }
    a.bytes as f64 + (b.bytes as f64 - a.bytes as f64) * (t - a.t) / span
}

/// Megabits a second between `a` and `b` seconds.
pub fn mbps(points: &[Point], a: f64, b: f64) -> f64 {
    if b <= a {
        return 0.0;
    }
    (bytes_at(points, b) - bytes_at(points, a)).max(0.0) * 8.0 / 1e6 / (b - a)
}

/// The last `rule.windows` windows ending at `h`, oldest first.
fn last_windows(points: &[Point], h: f64, rule: &Rule) -> Vec<f64> {
    (0..rule.windows).rev().map(|i| mbps(points, h - (i + 1) as f64 * rule.window, h - i as f64 * rule.window)).collect()
}

/// The rate when the last windows up to `h` agree and enough has been
/// counted, else None.
pub fn stable(points: &[Point], h: f64, rule: &Rule) -> Option<f64> {
    if h + 1e-9 < rule.warmup + rule.min_counted {
        return None;
    }
    let w = last_windows(points, h, rule);
    let (lo, hi) = w.iter().fold((f64::MAX, 0.0f64), |(lo, hi), &v| (lo.min(v), hi.max(v)));
    let mean = w.iter().sum::<f64>() / w.len() as f64;
    (mean > 0.0 && (hi - lo) <= rule.agree * mean).then_some(mean)
}

/// A finished phase's numbers, before the connection and interface details.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub mbps: f64,
    /// The span the result comes from, seconds since the phase began.
    pub from: f64,
    pub to: f64,
    /// The 1 s windows inside that span differ from the result by at most this share.
    pub spread: f64,
    pub at_least: bool,
    /// 100 ms samples inside the span, Mbps: 10th, 50th and 90th percentile.
    pub p10: f64,
    pub p50: f64,
    pub p90: f64,
}

/// What a phase that ended at `end` for reason `how` measured.
pub fn summarize(points: &[Point], end: f64, how: Ended, rule: &Rule) -> Summary {
    let (from, to) = match how {
        Ended::Stable => (end - rule.windows as f64 * rule.window, end),
        // The cap can end a phase before the warm-up is over on a fast line:
        // then the second half of what there is counts.
        _ if end > rule.warmup + 0.5 => (rule.warmup, end),
        _ => (end / 2.0, end),
    };
    let rate = mbps(points, from, to);
    let mut windows = Vec::new();
    let mut a = from;
    while a + rule.window <= to + 1e-9 {
        windows.push(mbps(points, a, a + rule.window));
        a += rule.window;
    }
    let spread = if windows.len() >= 2 {
        let m = rate.max(1e-9);
        windows.iter().map(|w| (w - rate).abs()).fold(0.0, f64::max) / m
    } else {
        0.0
    };
    let mut s: Vec<f64> = samples(points, to).into_iter().enumerate().filter(|(i, _)| (*i as f64) * 0.1 + 1e-9 >= from).map(|(_, v)| v).collect();
    s.sort_by(f64::total_cmp);
    Summary { mbps: rate, from, to, spread, at_least: how == Ended::Cap, p10: pct(&s, 10.0), p50: pct(&s, 50.0), p90: pct(&s, 90.0) }
}

/// Mbps in each 100 ms step from the phase start up to `end`.
pub fn samples(points: &[Point], end: f64) -> Vec<f64> {
    let n = (end / 0.1 + 1e-6).floor() as usize;
    (0..n).map(|i| mbps(points, i as f64 * 0.1, (i + 1) as f64 * 0.1)).collect()
}

/// Mbps in each whole second from the phase start up to `end`.
pub fn per_second(points: &[Point], end: f64) -> Vec<f64> {
    let n = (end + 1e-6).floor() as usize;
    (0..n).map(|i| mbps(points, i as f64, (i + 1) as f64)).collect()
}

/// Percentile `p` (0-100) of sorted values, between the nearest ranks; 0 when empty.
pub fn pct(sorted: &[f64], p: f64) -> f64 {
    match sorted.len() {
        0 => 0.0,
        1 => sorted[0],
        n => {
            let r = (p / 100.0).clamp(0.0, 1.0) * (n - 1) as f64;
            let (i, f) = (r.floor() as usize, r - r.floor());
            if i + 1 >= n {
                sorted[n - 1]
            } else {
                sorted[i] + (sorted[i + 1] - sorted[i]) * f
            }
        }
    }
}

/// Ping times in milliseconds, summed up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PingStats {
    pub n: u32,
    pub min: f64,
    pub p50: f64,
    pub p90: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
    pub mean: f64,
    /// Average change from one ping to the next.
    pub jitter: f64,
}

impl PingStats {
    /// None without any pings. `ms` in the order they were taken.
    pub fn of(ms: &[f64]) -> Option<PingStats> {
        if ms.is_empty() {
            return None;
        }
        let mut s = ms.to_vec();
        s.sort_by(f64::total_cmp);
        let jitter = if ms.len() > 1 { ms.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / (ms.len() - 1) as f64 } else { 0.0 };
        Some(PingStats {
            n: ms.len() as u32,
            min: s[0],
            p50: pct(&s, 50.0),
            p90: pct(&s, 90.0),
            p95: pct(&s, 95.0),
            p99: pct(&s, 99.0),
            max: s[s.len() - 1],
            mean: ms.iter().sum::<f64>() / ms.len() as f64,
            jitter,
        })
    }
}

/// Time to first byte minus the time the server says it spent: the ping.
/// Never below zero (the server reports whole milliseconds).
pub fn ping_ms(ttfb_ms: f64, server_ms: f64) -> f64 {
    (ttfb_ms - server_ms).max(0.0)
}

/// The extra ping while the line is busy, ms, from the medians.
pub fn busy_lag(idle: &PingStats, loaded: &PingStats) -> f64 {
    (loaded.p50 - idle.p50).max(0.0)
}

/// Busy-line lag from which the SQM / Smart Queue hint shows (first guess:
/// about where calls and games start to feel it).
pub const SQM_FROM_MS: f64 = 50.0;

/// Interface bytes are wire bytes: TCP/IP and Ethernet headers add about
/// 4.5% to the data FX counts (1514-byte frames for 1448 bytes of data).
pub const WIRE_OVERHEAD: f64 = 1.045;

/// Other traffic through the adapter during a phase, Mbps: what the adapter
/// moved beyond FX's own bytes and their headers. Below 3% of the test's
/// rate (or 1 Mbps) it's within the guess of the header share, so it reads 0.
pub fn other_mbps(if_bytes: u64, counted: u64, seconds: f64, test_mbps: f64) -> f64 {
    if seconds <= 0.0 {
        return 0.0;
    }
    let extra = (if_bytes as f64 - counted as f64 * WIRE_OVERHEAD).max(0.0) * 8.0 / 1e6 / seconds;
    if extra < (test_mbps * 0.03).max(1.0) {
        0.0
    } else {
        extra
    }
}

/// Splits what's left of a phase's data cap into request sizes: a fair part
/// for each of `conns` connections, never more than `max_chunk` (the server
/// refuses large requests), never less than 64 KB unless that's all that's
/// left. 0 when the cap is used up.
pub fn next_chunk(left: u64, conns: u64, max_chunk: u64) -> u64 {
    const MIN: u64 = 64 * 1024;
    if left == 0 {
        return 0;
    }
    let fair = left.div_ceil(2 * conns.max(1));
    fair.clamp(MIN.min(left), max_chunk.max(1)).min(left)
}

// ---------- history ----------

/// The parts of a stored run that History's patterns look at.
#[derive(Debug, Clone, PartialEq)]
pub struct Past {
    pub link: String,
    /// Local hour, 0-23.
    pub hour: Option<u8>,
    /// Download on 6 connections, Mbps.
    pub down: Option<f64>,
    /// Busy-line lag while downloading, ms.
    pub lag: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pattern {
    /// "evening" | "wifi"
    pub kind: String,
    pub text: String,
}

fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

/// Patterns in the stored runs (newest first), worded for History. Each needs
/// at least two runs on each side; only the runs themselves are used.
pub fn patterns(runs: &[Past]) -> Vec<Pattern> {
    let mut out = Vec::new();
    // Evenings against daytime, on the link kind with the most runs (cable first on a tie).
    let kinds = ["cable", "wifi"];
    let kind = kinds.iter().max_by_key(|k| (runs.iter().filter(|r| r.link == **k).count(), k == &&"cable")).copied();
    if let Some(kind) = kind {
        let pick = |range: std::ops::RangeInclusive<u8>| -> Vec<f64> {
            runs.iter().filter(|r| r.link == kind && r.hour.is_some_and(|h| range.contains(&h))).filter_map(|r| r.down).collect()
        };
        let (eve, day) = (pick(18..=23), pick(6..=17));
        if eve.len() >= 2 && day.len() >= 2 {
            let (e, d) = (mean(&eve).unwrap_or(0.0), mean(&day).unwrap_or(0.0));
            if d > 0.0 && e <= d * 0.85 {
                let slower = ((1.0 - e / d) * 100.0 / 5.0).round() * 5.0;
                out.push(Pattern {
                    kind: "evening".into(),
                    text: format!("Evenings run about {slower:.0}% slower on this line ({e:.0} vs {d:.0} Mbps in the daytime)."),
                });
            }
        }
    }
    // Wi-Fi against cable: the newest five of each.
    let take = |k: &str, f: fn(&Past) -> Option<f64>| -> Vec<f64> { runs.iter().filter(|r| r.link == k).filter_map(f).take(5).collect() };
    let (wd, cd) = (take("wifi", |r| r.down), take("cable", |r| r.down));
    if wd.len() >= 2 && cd.len() >= 2 {
        let (w, c) = (mean(&wd).unwrap_or(0.0), mean(&cd).unwrap_or(0.0));
        if c > 0.0 {
            let share = w / c;
            let speed = if share >= 0.9 { "about the same speed as cable".to_string() } else { format!("about {:.0}% of cable speed", (share * 20.0).round() * 5.0) };
            let (wl, cl) = (mean(&take("wifi", |r| r.lag)), mean(&take("cable", |r| r.lag)));
            let lag = match (wl, cl) {
                (Some(w), Some(c)) if c >= 5.0 && w >= c * 1.5 => format!(", with {:.1}× the busy-line lag", w / c),
                _ => String::new(),
            };
            out.push(Pattern { kind: "wifi".into(), text: format!("Wi-Fi gets {speed} here{lag}.") });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A phase at `rate` Mbps from the start, read every 100 ms for `secs`.
    fn flat(rate: f64, secs: f64) -> Vec<Point> {
        let per = rate * 1e6 / 8.0 * 0.1;
        (1..=(secs * 10.0).round() as usize).map(|i| Point { t: i as f64 * 0.1, bytes: (per * i as f64) as u64 }).collect()
    }

    /// Ramps up over the first 2 s, then follows `f(t)` Mbps.
    fn shaped(secs: f64, f: impl Fn(f64) -> f64) -> Vec<Point> {
        let mut total = 0.0;
        (1..=(secs * 10.0).round() as usize)
            .map(|i| {
                let t = i as f64 * 0.1;
                // The rate over the 100 ms step ending at `t`, taken at its middle.
                let r = if t <= 2.0 { f(t - 0.05) * t / 2.0 } else { f(t - 0.05) };
                total += r * 1e6 / 8.0 * 0.1;
                Point { t, bytes: total as u64 }
            })
            .collect()
    }

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn rates_come_from_the_byte_totals() {
        let p = flat(800.0, 3.0);
        assert!(close(mbps(&p, 1.0, 2.0), 800.0, 0.5));
        assert!(close(mbps(&p, 0.0, 0.05), 800.0, 1.0), "before the first reading it ramps from zero");
        assert_eq!(mbps(&p, 2.0, 2.0), 0.0);
        assert!(close(mbps(&p, 2.5, 10.0), 800.0 * 0.5 / 7.5, 1.0), "nothing after the last reading");
    }

    #[test]
    fn a_steady_line_stops_once_the_warm_up_and_five_counted_seconds_are_in() {
        let p = shaped(12.0, |_| 500.0);
        assert_eq!(stable(&p, 6.9, &RULE), None, "too early");
        let r = stable(&p, 7.0, &RULE).expect("steady");
        assert!(close(r, 500.0, 1.0));
        let s = summarize(&p, 7.0, Ended::Stable, &RULE);
        assert!(close(s.mbps, 500.0, 1.0) && s.from == 4.0 && s.to == 7.0 && !s.at_least);
        assert!(s.spread < 0.01);
        assert!(close(s.p50, 500.0, 1.0));
    }

    #[test]
    fn windows_that_disagree_by_more_than_five_percent_dont_stop_it() {
        // 450, 500, 550 a second: 20% apart.
        let p = shaped(12.0, |t| if t > 6.0 { 550.0 } else if t > 5.0 { 500.0 } else { 450.0 });
        assert_eq!(stable(&p, 7.0, &RULE), None);
        // 4% apart is fine.
        let p = shaped(12.0, |t| if (5.0..6.0).contains(&t) { 510.0 } else { 490.0 });
        assert!(stable(&p, 7.0, &RULE).is_some());
    }

    #[test]
    fn the_hard_stop_counts_everything_after_the_warm_up_and_says_how_much_it_varied() {
        let p = shaped(12.0, |t| if (t as u32).is_multiple_of(2) { 400.0 } else { 600.0 });
        let s = summarize(&p, 12.0, Ended::Time, &RULE);
        assert_eq!((s.from, s.to), (2.0, 12.0));
        assert!(close(s.mbps, 500.0, 2.0), "{}", s.mbps);
        assert!(close(s.spread, 0.2, 0.01), "±20%: {}", s.spread);
        assert!(s.p10 < 420.0 && s.p90 > 580.0);
    }

    #[test]
    fn the_cap_reads_at_least_even_before_the_warm_up_is_over() {
        // A fast line on Light: the cap runs out at 1.2 s.
        let p = flat(900.0, 1.2);
        let s = summarize(&p, 1.2, Ended::Cap, &RULE);
        assert!(s.at_least);
        assert_eq!((s.from, s.to), (0.6, 1.2));
        assert!(close(s.mbps, 900.0, 2.0));
        // Past the warm-up, the counted part starts at 2 s.
        let s = summarize(&flat(300.0, 4.0), 4.0, Ended::Cap, &RULE);
        assert!(s.at_least && s.from == 2.0);
    }

    #[test]
    fn samples_and_seconds() {
        let p = flat(100.0, 2.0);
        let s = samples(&p, 2.0);
        assert_eq!(s.len(), 20);
        assert!(s.iter().all(|v| close(*v, 100.0, 0.5)));
        assert_eq!(per_second(&p, 2.05).len(), 2);
    }

    #[test]
    fn percentiles_and_ping_stats() {
        assert_eq!(pct(&[], 50.0), 0.0);
        assert_eq!(pct(&[7.0], 99.0), 7.0);
        let v: Vec<f64> = (1..=11).map(|i| i as f64).collect();
        assert_eq!(pct(&v, 50.0), 6.0);
        assert!(close(pct(&v, 95.0), 10.5, 1e-9));
        let s = PingStats::of(&[10.0, 12.0, 11.0, 15.0]).unwrap();
        assert_eq!((s.n, s.min, s.max), (4, 10.0, 15.0));
        assert!(close(s.jitter, (2.0 + 1.0 + 4.0) / 3.0, 1e-9));
        assert!(close(s.p50, 11.5, 1e-9));
        assert_eq!(PingStats::of(&[]), None);
        assert!((ping_ms(32.6, 25.0) - 7.6).abs() < 1e-9);
        assert_eq!(ping_ms(3.0, 4.0), 0.0);
        let idle = PingStats::of(&[11.0]).unwrap();
        assert_eq!(busy_lag(&idle, &PingStats::of(&[91.0]).unwrap()), 80.0);
        assert_eq!(busy_lag(&idle, &PingStats::of(&[9.0]).unwrap()), 0.0);
    }

    #[test]
    fn other_traffic_needs_to_stand_out_from_the_header_share() {
        // 900 Mbps for 5 s, interface 4.5% over: nothing else.
        let counted = 562_500_000u64;
        assert_eq!(other_mbps((counted as f64 * 1.045) as u64, counted, 5.0, 900.0), 0.0);
        // 60 Mbps more than that: shown.
        let extra = 60.0 * 1e6 / 8.0 * 5.0;
        assert!(close(other_mbps((counted as f64 * 1.045 + extra) as u64, counted, 5.0, 900.0), 60.0, 0.1));
        assert_eq!(other_mbps(10, 100, 5.0, 10.0), 0.0, "counters can lag behind");
        assert_eq!(other_mbps(10, 0, 0.0, 10.0), 0.0);
    }

    #[test]
    fn chunks_share_the_cap_and_stay_under_the_server_limit() {
        const MB: u64 = 1_000_000;
        assert_eq!(next_chunk(0, 6, 50 * MB), 0);
        assert_eq!(next_chunk(1_200 * MB, 6, 50 * MB), 50 * MB);
        assert_eq!(next_chunk(70 * MB, 6, 50 * MB), 70 * MB / 12 + 1);
        assert_eq!(next_chunk(100_000, 6, 50 * MB), 65_536, "64 KB at the least");
        assert_eq!(next_chunk(1_000, 6, 50 * MB), 1_000, "the last bit");
        // Taking chunks until the cap is gone never goes over it.
        let mut left = 150 * MB;
        let mut taken = 0;
        while let n @ 1.. = next_chunk(left, 4, 50 * MB) {
            left -= n;
            taken += n;
        }
        assert_eq!(taken, 150 * MB);
    }

    fn past(link: &str, hour: u8, down: f64, lag: f64) -> Past {
        Past { link: link.into(), hour: Some(hour), down: Some(down), lag: Some(lag) }
    }

    #[test]
    fn evening_slowdown_and_wifi_against_cable() {
        let runs = vec![
            past("cable", 9, 917.0, 80.0),
            past("cable", 21, 640.0, 96.0),
            past("wifi", 18, 286.0, 140.0),
            past("cable", 8, 921.0, 78.0),
            past("wifi", 22, 241.0, 152.0),
            past("cable", 20, 650.0, 90.0),
        ];
        let p = patterns(&runs);
        assert_eq!(p.len(), 2, "{p:?}");
        assert_eq!(p[0].kind, "evening");
        assert_eq!(p[0].text, "Evenings run about 30% slower on this line (645 vs 919 Mbps in the daytime).");
        assert_eq!(p[1].kind, "wifi");
        assert_eq!(p[1].text, "Wi-Fi gets about 35% of cable speed here, with 1.7× the busy-line lag.");
    }

    #[test]
    fn no_pattern_from_too_few_runs_or_no_difference() {
        assert!(patterns(&[]).is_empty());
        assert!(patterns(&[past("cable", 21, 600.0, 10.0), past("cable", 9, 900.0, 10.0)]).is_empty());
        let same = vec![past("cable", 21, 900.0, 10.0), past("cable", 22, 905.0, 10.0), past("cable", 9, 910.0, 10.0), past("cable", 10, 900.0, 10.0)];
        assert!(patterns(&same).is_empty());
        let wifi = vec![past("wifi", 9, 880.0, 12.0), past("wifi", 9, 890.0, 12.0), past("cable", 9, 900.0, 10.0), past("cable", 9, 910.0, 10.0)];
        assert_eq!(patterns(&wifi)[0].text, "Wi-Fi gets about the same speed as cable here.");
    }
}
