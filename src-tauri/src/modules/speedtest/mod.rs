//! PC Health > Network: the internet speed test. `run` does the measuring,
//! `math` the sums, `server` knows Cloudflare's addresses and headers,
//! `ndt7` speaks M-Lab's test (the other server), `link` reads Windows'
//! counters, and `cmds` holds the Tauri commands.
//!
//! A stored result keeps the numbers, the link kind (cable, Wi-Fi, VPN or
//! other), the Wi-Fi signal and the server's site code. Never the IP
//! address, provider, network name or city.

pub mod cmds;
pub mod link;
pub mod math;
pub mod ndt7;
pub mod run;
pub mod server;

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::netinfo::LinkKind;
use math::{Ended, Past, Pattern, PingStats};
use run::Plan;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    /// About 2 GB at most.
    Standard,
    /// About 150 MB at most, for metered or slow lines.
    Light,
}

/// Which test server a run uses. The user picks; the pick is remembered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ServerKind {
    #[default]
    Cloudflare,
    /// M-Lab's ndt7 test: one connection each way, about 10 s each. M-Lab
    /// publishes each test's IP address and time, so it needs the user's consent.
    Mlab,
}

impl ServerKind {
    pub fn name(self) -> &'static str {
        match self {
            ServerKind::Cloudflare => "Cloudflare",
            ServerKind::Mlab => "M-Lab",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    /// Looking up the server, timing a connect.
    Prepare,
    Ping,
    /// Download on 1 connection.
    Down1,
    /// Download on 6 connections (Cloudflare only).
    Down6,
    /// Upload on 4 connections (Cloudflare) or 1 (M-Lab).
    Up,
}

/// A running test, sent about 10 times a second.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Live {
    pub id: u64,
    pub mode: Mode,
    pub server: ServerKind,
    pub phase: Phase,
    /// The whole run, 0 to 100.
    pub progress: f64,
    /// Seconds into this phase.
    pub phase_s: f64,
    /// All connections together over the last second, Mbps.
    pub mbps: f64,
    /// Each connection over the last second, Mbps.
    pub lanes: Vec<f64>,
    /// This phase's 100 ms samples so far, Mbps.
    pub samples: Vec<f64>,
    /// The first this many seconds of a phase aren't counted.
    pub warmup_s: f64,
    /// Idle pings so far, ms, of `ping_count` (0 on M-Lab, which has no ping phase).
    pub idle_pings: Vec<f64>,
    pub ping_count: u32,
    /// Idle ping (median) once known, ms.
    pub idle_ms: Option<f64>,
    /// Pings while this phase's data moves, ms. On M-Lab, the server's own round-trip readings.
    pub loaded_pings: Vec<f64>,
    pub bytes_used: u64,
    /// The most this run can use; None when only time bounds it (M-Lab Standard).
    pub bytes_planned: Option<u64>,
    pub link: Option<LinkKind>,
    /// The server's site code, a three-letter airport code, once known.
    pub site: Option<String>,
    /// Phases already finished.
    pub down1_mbps: Option<f64>,
    pub down6_mbps: Option<f64>,
}

impl Live {
    pub fn new(id: u64, mode: Mode, server: ServerKind, plan: Plan, link: Option<LinkKind>) -> Live {
        Live {
            id,
            mode,
            server,
            phase: Phase::Prepare,
            progress: 0.0,
            phase_s: 0.0,
            mbps: 0.0,
            lanes: Vec::new(),
            samples: Vec::new(),
            warmup_s: plan.rule.warmup,
            idle_pings: Vec::new(),
            ping_count: plan.pings as u32,
            idle_ms: None,
            loaded_pings: Vec::new(),
            bytes_used: 0,
            bytes_planned: plan.bytes(),
            link,
            site: None,
            down1_mbps: None,
            down6_mbps: None,
        }
    }
}

/// One phase's result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Throughput {
    pub conns: u32,
    /// The result: the mean over the counted span, Mbps.
    pub mbps: f64,
    /// Each connection over the counted span, Mbps.
    pub per_conn: Vec<f64>,
    /// Bytes counted over the whole phase, warm-up included.
    pub bytes: u64,
    /// How long the phase ran.
    pub seconds: f64,
    /// The span the result comes from, seconds into the phase.
    pub from_s: f64,
    pub to_s: f64,
    pub warmup_s: f64,
    /// The 1 s windows agreed within 5%. Otherwise the result reads "varied ±spread_pct%".
    pub steady: bool,
    pub spread_pct: f64,
    pub ended: Ended,
    /// The mode's data cap ended the phase: the result reads "at least".
    pub at_least: bool,
    /// 100 ms samples inside the counted span, Mbps.
    pub p10: f64,
    pub p50: f64,
    pub p90: f64,
    pub per_second: Vec<f64>,
    /// Every 100 ms sample, warm-up included, Mbps.
    pub samples: Vec<f64>,
    /// What the adapter moved in this direction over the phase, all programs together.
    pub if_bytes: Option<u64>,
    /// Other programs' traffic during the phase, Mbps (0 when it's within the guess for headers).
    pub other_mbps: Option<f64>,
    /// Ping while this phase's data moved.
    pub loaded: Option<PingStats>,
}

/// A finished test, as stored and exported (version 1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeedResult {
    pub v: u32,
    pub mode: Mode,
    /// Unix seconds.
    pub at: u64,
    /// Local hour, 0-23.
    pub hour: u8,
    pub link: LinkKind,
    /// The adapter's link speed, Mbps.
    pub link_mbps: Option<f64>,
    /// dBm, on Wi-Fi.
    pub wifi_signal: Option<i32>,
    /// "Cloudflare" or "M-Lab"
    pub server: String,
    pub site: Option<String>,
    /// One DNS question to the first DNS server Windows uses, ms.
    pub dns_ms: Option<f64>,
    /// A plain TCP connect to the test server, ms.
    pub connect_ms: Option<f64>,
    /// Idle pings; None on M-Lab, which has no ping phase.
    pub idle: Option<PingStats>,
    /// The lowest round trip M-Lab's server saw during the download, ms. None on Cloudflare.
    #[serde(default)]
    pub min_rtt_ms: Option<f64>,
    /// Extra ping while downloading (Cloudflare: 6 connections) / uploading, ms
    /// (medians). On M-Lab, the download's round trips over its lowest; no upload lag.
    pub lag_down: Option<f64>,
    pub lag_up: Option<f64>,
    /// The busy-line lag is high enough that a router's SQM / Smart Queue setting would help.
    pub sqm_hint: bool,
    pub down1: Throughput,
    /// None when the server refused this part, or an earlier one.
    pub down6: Option<Throughput>,
    pub up: Option<Throughput>,
    pub bytes_total: u64,
    pub seconds_total: f64,
    /// Why the run ended before every part was measured; None for a whole run.
    #[serde(default)]
    pub cut_short: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Status {
    Idle,
    Running(Box<Live>),
    /// `run_id` is None when saving failed; the result still shows.
    Done { id: u64, run_id: Option<i64>, result: Box<SpeedResult> },
    /// Stopped, refused or failed; nothing was saved. `why` is ready to show.
    /// `refused_by`: the server that turned the test away, so the page can offer the other one.
    Stopped { id: u64, why: String, refused_by: Option<ServerKind> },
}

/// Seconds between the end of one test and the start of the next.
pub const COOLDOWN: Duration = Duration::from_secs(60);

struct Inner {
    next: u64,
    status: Status,
    stop: Option<Arc<AtomicBool>>,
    /// Per server (Cloudflare, M-Lab): when its last test ended and how long
    /// to wait after it. A run on one server doesn't clear the other's wait.
    ended: [Option<(Instant, Duration)>; 2],
}

static STATE: Mutex<Inner> = Mutex::new(Inner { next: 1, status: Status::Idle, stop: None, ended: [None, None] });

fn slot(server: ServerKind) -> usize {
    match server {
        ServerKind::Cloudflare => 0,
        ServerKind::Mlab => 1,
    }
}

fn state() -> std::sync::MutexGuard<'static, Inner> {
    STATE.lock().unwrap_or_else(|p| p.into_inner())
}

pub fn status() -> Status {
    state().status.clone()
}

/// Seconds until another test may start on `server`.
pub fn cooldown_left(server: ServerKind) -> u32 {
    match state().ended[slot(server)] {
        Some((e, wait)) => wait.saturating_sub(e.elapsed()).as_secs_f64().ceil() as u32,
        None => 0,
    }
}

/// Marks a new run as started; returns its id and its stop flag.
fn begin(mode: Mode, server: ServerKind, plan: Plan, link: Option<LinkKind>) -> (u64, Arc<AtomicBool>) {
    let mut s = state();
    let id = s.next;
    s.next += 1;
    let stop = Arc::new(AtomicBool::new(false));
    s.stop = Some(stop.clone());
    s.status = Status::Running(Box::new(Live::new(id, mode, server, plan, link)));
    (id, stop)
}

/// Progress from run `live.id`, ignored once that run has ended.
fn progress(live: &Live) {
    let mut s = state();
    if matches!(&s.status, Status::Running(l) if l.id == live.id) {
        s.status = Status::Running(Box::new(live.clone()));
    }
}

/// `wait`: at least COOLDOWN; longer when the server asked for it.
fn end(status: Status, server: ServerKind, wait: Duration) {
    let mut s = state();
    s.status = status;
    s.stop = None;
    s.ended[slot(server)] = Some((Instant::now(), wait.max(COOLDOWN)));
}

/// Presses Stop on the running test, if any.
pub fn stop() {
    if let Some(f) = &state().stop {
        f.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

// ---------- history ----------

pub const KIND: &str = "net";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: i64,
    pub result: SpeedResult,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    /// Newest first.
    pub runs: Vec<Run>,
    pub patterns: Vec<Pattern>,
    /// How many results FX keeps.
    pub keep: i64,
}

/// Stored runs, newest first. Rows FX can't read are left out.
pub fn runs(db: &crate::db::Db) -> anyhow::Result<Vec<Run>> {
    Ok(db
        .speed_runs(KIND)?
        .into_iter()
        .filter_map(|(id, _, _, data)| serde_json::from_str::<SpeedResult>(&data).ok().map(|result| Run { id, result }))
        .collect())
}

pub fn history(db: &crate::db::Db) -> anyhow::Result<History> {
    let runs = runs(db)?;
    // Patterns compare like with like: only runs on the newest run's server.
    // Cloudflare's main download is on 6 connections; M-Lab's is its only one.
    let newest = runs.first().map(|r| r.result.server.clone());
    let past: Vec<Past> = runs
        .iter()
        .filter(|r| Some(&r.result.server) == newest.as_ref())
        .map(|r| {
            let down = if r.result.server == ServerKind::Mlab.name() { Some(r.result.down1.mbps) } else { r.result.down6.as_ref().map(|t| t.mbps) };
            Past { link: r.result.link.as_str().into(), hour: Some(r.result.hour), down, lag: r.result.lag_down }
        })
        .collect();
    Ok(History { patterns: math::patterns(&past), runs, keep: crate::db::SPEED_KEEP })
}

pub fn save(db: &crate::db::Db, r: &SpeedResult) -> Option<i64> {
    let json = serde_json::to_string(r).ok()?;
    db.add_speed_run(KIND, r.at as i64, r.link.as_str(), &json).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    // The only test that touches the run state.
    #[test]
    fn each_server_keeps_its_own_wait() {
        end(Status::Idle, ServerKind::Mlab, Duration::from_secs(600));
        end(Status::Idle, ServerKind::Cloudflare, Duration::ZERO);
        assert!(cooldown_left(ServerKind::Mlab) > 590, "a Cloudflare run leaves M-Lab's wait, Retry-After and all, alone");
        let cf = cooldown_left(ServerKind::Cloudflare);
        assert!(cf > 50 && cf <= 60, "never shorter than the cool-down: {cf}");
    }

    fn throughput(mbps: f64) -> Throughput {
        Throughput {
            conns: 6,
            mbps,
            per_conn: vec![mbps / 6.0; 6],
            bytes: 1,
            seconds: 7.0,
            from_s: 4.0,
            to_s: 7.0,
            warmup_s: 2.0,
            steady: true,
            spread_pct: 2.0,
            ended: Ended::Stable,
            at_least: false,
            p10: mbps,
            p50: mbps,
            p90: mbps,
            per_second: vec![],
            samples: vec![],
            if_bytes: None,
            other_mbps: None,
            loaded: None,
        }
    }

    pub fn result(link: LinkKind, hour: u8, down: f64, lag: f64) -> SpeedResult {
        SpeedResult {
            v: 1,
            mode: Mode::Standard,
            at: 1_790_000_000,
            hour,
            link,
            link_mbps: Some(1000.0),
            wifi_signal: None,
            server: "Cloudflare".into(),
            site: Some("TST".into()),
            dns_ms: Some(9.0),
            connect_ms: Some(10.0),
            idle: PingStats::of(&[10.0, 11.0]),
            min_rtt_ms: None,
            lag_down: Some(lag),
            lag_up: None,
            sqm_hint: lag >= math::SQM_FROM_MS,
            down1: throughput(down / 3.0),
            down6: Some(throughput(down)),
            up: Some(throughput(40.0)),
            bytes_total: 3,
            seconds_total: 30.0,
            cut_short: None,
        }
    }

    #[test]
    fn history_reads_back_what_was_saved_and_finds_patterns() {
        let db = crate::db::Db::open_in_memory().unwrap();
        for (h, d) in [(10, 920.0), (11, 915.0), (20, 640.0), (21, 650.0)] {
            assert!(save(&db, &result(LinkKind::Cable, h, d, 5.0)).is_some());
        }
        db.add_speed_run(KIND, 1, "cable", "not json").unwrap();
        db.add_speed_run("pc", 1, "", "{}").unwrap();
        let h = history(&db).unwrap();
        assert_eq!(h.runs.len(), 4, "unreadable rows and other kinds are left out");
        assert_eq!(h.runs[0].result.hour, 21, "newest first");
        assert_eq!(h.patterns.len(), 1);
        assert_eq!(h.patterns[0].kind, "evening");
        let json = serde_json::to_string(&h.runs[0].result).unwrap();
        assert!(json.contains("\"lagDown\":5.0") && json.contains("\"link\":\"cable\""));
    }

    #[test]
    fn patterns_compare_runs_on_the_newest_runs_server() {
        let db = crate::db::Db::open_in_memory().unwrap();
        for (h, d) in [(10, 920.0), (11, 915.0), (20, 640.0), (21, 650.0)] {
            save(&db, &result(LinkKind::Cable, h, d, 5.0)).unwrap();
        }
        let mlab = |h: u8, d: f64| {
            let mut r = result(LinkKind::Cable, h, d, 5.0);
            r.server = ServerKind::Mlab.name().into();
            (r.idle, r.min_rtt_ms, r.down6) = (None, Some(9.0), None);
            r.down1 = throughput(d);
            r
        };
        save(&db, &mlab(10, 500.0)).unwrap();
        let h = history(&db).unwrap();
        assert_eq!(h.runs.len(), 5);
        assert_eq!(h.runs[0].result, mlab(10, 500.0), "an M-Lab run, without idle pings, reads back whole");
        assert!(h.patterns.is_empty(), "one M-Lab run isn't compared with Cloudflare's");
        for (h, d) in [(11, 510.0), (20, 300.0), (21, 310.0)] {
            save(&db, &mlab(h, d)).unwrap();
        }
        let h = history(&db).unwrap();
        assert_eq!(h.patterns.len(), 1);
        assert!(h.patterns[0].text.contains("(305 vs 505 Mbps"), "M-Lab runs only, by their one download: {}", h.patterns[0].text);
    }

    #[test]
    fn older_results_and_cut_short_ones_read_back() {
        let mut v = serde_json::to_value(result(LinkKind::Cable, 1, 900.0, 5.0)).unwrap();
        v.as_object_mut().unwrap().remove("cutShort");
        let old: SpeedResult = serde_json::from_value(v).unwrap();
        assert_eq!(old.cut_short, None, "saved before cutShort existed");
        let db = crate::db::Db::open_in_memory().unwrap();
        let mut cut = result(LinkKind::Cable, 1, 900.0, 5.0);
        (cut.down6, cut.up, cut.lag_down) = (None, None, None);
        cut.cut_short = Some("stopped early".into());
        save(&db, &cut).unwrap();
        let h = history(&db).unwrap();
        assert_eq!(h.runs[0].result, cut);
    }

    #[test]
    fn status_is_tagged_for_the_page() {
        let s = serde_json::to_value(Status::Stopped { id: 3, why: "x".into(), refused_by: Some(ServerKind::Cloudflare) }).unwrap();
        assert_eq!(s, serde_json::json!({"state": "stopped", "id": 3, "why": "x", "refusedBy": "cloudflare"}));
        let l = Live::new(4, Mode::Light, ServerKind::Cloudflare, Plan::of(Mode::Light, ServerKind::Cloudflare), Some(LinkKind::Wifi));
        let s = serde_json::to_value(Status::Running(Box::new(l))).unwrap();
        assert_eq!((&s["state"], &s["server"]), (&serde_json::json!("running"), &serde_json::json!("cloudflare")));
        assert_eq!(s["bytesPlanned"], 145_000_000);
        let l = Live::new(4, Mode::Standard, ServerKind::Mlab, Plan::of(Mode::Standard, ServerKind::Mlab), None);
        let s = serde_json::to_value(Status::Running(Box::new(l))).unwrap();
        assert_eq!((&s["server"], &s["bytesPlanned"], &s["pingCount"]), (&serde_json::json!("mlab"), &serde_json::Value::Null, &serde_json::json!(0)));
        let d = serde_json::to_value(Status::Done { id: 1, run_id: Some(9), result: Box::new(result(LinkKind::Cable, 1, 1.0, 1.0)) }).unwrap();
        assert_eq!((d["state"].as_str(), d["runId"].as_i64()), (Some("done"), Some(9)));
    }

    /// What's stored: numbers, the link kind, the Wi-Fi signal and the site.
    /// A new field has to be added here on purpose, so nothing about the
    /// address, provider or place slips into the saved results.
    #[test]
    fn a_stored_result_holds_only_these_fields() {
        fn keys(v: &serde_json::Value, out: &mut std::collections::BTreeSet<String>) {
            match v {
                serde_json::Value::Object(m) => m.iter().for_each(|(k, v)| {
                    out.insert(k.clone());
                    keys(v, out);
                }),
                serde_json::Value::Array(a) => a.iter().for_each(|v| keys(v, out)),
                _ => {}
            }
        }
        let mut r = result(LinkKind::Wifi, 1, 1.0, 1.0);
        r.down6.as_mut().unwrap().loaded = r.idle.clone();
        r.cut_short = Some("stopped early".into());
        r.min_rtt_ms = Some(9.0);
        let mut found = std::collections::BTreeSet::new();
        keys(&serde_json::to_value(&r).unwrap(), &mut found);
        let allowed = [
            // SpeedResult
            "v mode at hour link linkMbps wifiSignal server site dnsMs connectMs idle minRttMs lagDown lagUp sqmHint",
            "down1 down6 up bytesTotal secondsTotal cutShort",
            // Throughput
            "conns mbps perConn bytes seconds fromS toS warmupS steady spreadPct ended atLeast",
            "p10 p50 p90 perSecond samples ifBytes otherMbps loaded",
            // PingStats
            "n min p95 p99 max mean jitter",
        ];
        let allowed: std::collections::BTreeSet<String> = allowed.iter().flat_map(|l| l.split_whitespace()).map(String::from).collect();
        let extra: Vec<_> = found.difference(&allowed).collect();
        assert!(extra.is_empty(), "new stored fields {extra:?}: check they hold nothing about the user, then add them here");
    }
}
