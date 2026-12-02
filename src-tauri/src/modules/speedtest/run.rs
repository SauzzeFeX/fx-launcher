//! The speed test itself, against M-Lab: ask M-Lab's locate service for
//! the nearest servers, then one download and one upload over ndt7 (see
//! `ndt7`), each about 10 s. The server's own round-trip readings stand in
//! for ping under load. Every byte is counted as it arrives or leaves.
//!
//! (Cloudflare was the other server until 2026-12-02; it turned FX's test
//! away with 403, so it was taken out. Results saved from it still read.)
//!
//! Nothing here touches the app's state: the caller passes in what to
//! report to and when to stop, so the whole run can be tested against a
//! local stand-in server.

use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use tokio::task::JoinSet;
use tokio::time::{interval, timeout, MissedTickBehavior};

use super::math::{self, Ended, PingStats, Point, Rule, RULE};
use super::ndt7;
use super::{Live, Mode, Phase, SpeedResult, Throughput, SERVER_NAME};
use crate::netinfo::{LinkInfo, LinkKind};

/// Why a run ended early. Each has its own words for the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// The Stop button.
    User,
    /// A bottleneck check or a game started; the text says which.
    Halt(&'static str),
    /// The server answered 403 or 429. Never retried.
    Refused(Refusal),
    Failed(&'static str),
}

/// Which request a refusal came back on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Req {
    /// The request for a test server.
    Locate,
    Download,
    Upload,
}

/// What the server said when it refused, kept so the cause can be told
/// apart: 429 is "too many requests", 403 is "not allowed".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal {
    pub status: u16,
    pub on: Req,
    /// The server's Retry-After, in seconds, when it sent one.
    pub retry_after_s: Option<u64>,
}

/// The server turned FX away: never retried.
fn refused(status: u16) -> bool {
    status == 403 || status == 429
}

impl Refusal {
    pub fn of(status: reqwest::StatusCode, headers: &reqwest::header::HeaderMap, on: Req) -> Option<Refusal> {
        refused(status.as_u16()).then(|| Refusal {
            status: status.as_u16(),
            on,
            retry_after_s: headers.get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()?.trim().parse().ok()),
        })
    }

    /// `kept`: what the run does with what it measured before the refusal.
    fn words(self, kept: &str) -> String {
        let what = match (self.status, self.on) {
            (429, _) => "said FX asked too often",
            (_, Req::Locate) => "turned FX away",
            (_, Req::Download) => "turned a download away",
            (_, Req::Upload) => "turned an upload away",
        };
        let wait = match self.retry_after_s {
            Some(s) if s >= 120 => format!("It asked FX to wait {} minutes before trying again.", s.div_ceil(60)),
            Some(s) => format!("It asked FX to wait {s} seconds before trying again."),
            None => "Try again later.".into(),
        };
        let who = match self.on {
            Req::Locate => SERVER_NAME.to_string(),
            _ => format!("{SERVER_NAME}'s test server"),
        };
        format!("{who} {what} (code {}), so the test stopped{kept} {wait}", self.status)
    }
}

impl Stop {
    pub fn text(self) -> String {
        match self {
            Stop::User => "Stopped. Nothing was saved.".into(),
            Stop::Halt(why) | Stop::Failed(why) => why.into(),
            Stop::Refused(r) => r.words(". Nothing was saved."),
        }
    }
}

pub const NO_NET: &str = "FX couldn't reach the test server. Check your internet connection and try again.";
pub const BROKE: &str = "The connection to the test server broke during the test. Nothing was saved. Try again in a minute.";
pub const STALLED: &str = "The test stalled: no data moved for 5 seconds. Nothing was saved. Check your connection and try again.";

/// Sizes and timing for one run.
#[derive(Debug, Clone, Copy)]
pub struct Plan {
    pub rule: Rule,
    /// Data caps in bytes for the download and the upload. `UNCAPPED`: only
    /// time ends the part.
    pub down1: u64,
    pub up: u64,
}

/// Standard's parts end when M-Lab's server ends them, after about 10 s.
pub const UNCAPPED: u64 = u64::MAX;

impl Plan {
    pub fn of(mode: Mode) -> Plan {
        match mode {
            Mode::Standard => Plan { rule: RULE, down1: UNCAPPED, up: UNCAPPED },
            // About 145 MB at most.
            Mode::Light => Plan { rule: RULE, down1: 100_000_000, up: 45_000_000 },
        }
    }

    /// The most a run can use; most lines use less, since a phase stops once
    /// its speed settles. None when only time bounds it.
    pub fn bytes(&self) -> Option<u64> {
        let parts = [self.down1, self.up];
        (!parts.contains(&UNCAPPED)).then(|| parts.iter().sum())
    }
}

/// What a run needs from its caller.
pub struct Cx {
    /// Where to ask for a test server.
    pub locate: ndt7::Locate,
    pub plan: Plan,
    /// Set by the Stop button.
    pub stop: Arc<AtomicBool>,
    /// Why the run must stop now (a bottleneck check or a game started), checked about 5 times a second.
    pub halt: Box<dyn Fn() -> Option<&'static str> + Send + Sync>,
    /// Called about 10 times a second while data moves.
    pub report: Box<dyn Fn(&Live) + Send + Sync>,
    /// The adapter the test runs over, read before it starts. None in tests.
    pub link: Option<LinkInfo>,
    /// The first DNS server Windows uses, for the lookup time. None in tests.
    pub dns_server: Option<IpAddr>,
}

/// The server's latest round trips shown while the download runs, at most this many.
const LOADED_MAX: usize = 20;
/// No new bytes for this long fails the run.
const STALL_S: f64 = 5.0;

/// Runs the test until it finishes, the Stop button is pressed, or a
/// bottleneck check or a game starts. Stopping drops every connection at once.
pub async fn run(cx: &Cx, id: u64, mode: Mode) -> Result<SpeedResult, Stop> {
    let watch = async {
        let mut tick = interval(Duration::from_millis(100));
        for n in 0u64.. {
            tick.tick().await;
            if cx.stop.load(Relaxed) {
                return Stop::User;
            }
            if n % 2 == 0 {
                if let Some(why) = (cx.halt)() {
                    return Stop::Halt(why);
                }
            }
        }
        unreachable!()
    };
    tokio::select! {
        r = steps(cx, id, mode) => r,
        s = watch => Err(s),
    }
}

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// What the steps measured, before the parts every run shares.
struct Parts {
    site: Option<String>,
    dns_ms: Option<f64>,
    connect_ms: Option<f64>,
    min_rtt_ms: Option<f64>,
    lag_down: Option<f64>,
    down1: Throughput,
    up: Option<Throughput>,
    cut_short: Option<String>,
}

async fn steps(cx: &Cx, id: u64, mode: Mode) -> Result<SpeedResult, Stop> {
    let started = Instant::now();
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    let hour = super::link::local_time().3;
    let kind = cx.link.as_ref().map_or(LinkKind::Other, |l| l.kind);
    let mut live = Live::new(id, mode, cx.plan, Some(kind));
    (cx.report)(&live);

    let p = mlab_steps(cx, &mut live).await?;
    let sqm_hint = p.lag_down.is_some_and(|l| l >= math::SQM_FROM_MS);
    Ok(SpeedResult {
        v: 1,
        mode,
        at,
        hour,
        link: kind,
        link_mbps: cx.link.as_ref().and_then(|l| l.down_mbps),
        wifi_signal: cx.link.as_ref().and_then(|l| l.wifi_signal),
        server: SERVER_NAME.into(),
        site: p.site,
        dns_ms: p.dns_ms,
        connect_ms: p.connect_ms,
        idle: None,
        min_rtt_ms: p.min_rtt_ms,
        lag_down: p.lag_down,
        lag_up: None,
        sqm_hint,
        bytes_total: live.bytes_used,
        seconds_total: r1(started.elapsed().as_secs_f64()),
        down1: p.down1,
        down6: None,
        up: p.up,
        cut_short: p.cut_short,
    })
}

/// Looks the server up and times a plain TCP connect, before any request:
/// (connect ms, DNS ms).
async fn timings(cx: &Cx, host: &str, port: u16) -> Result<(Option<f64>, Option<f64>), Stop> {
    let addrs: Vec<SocketAddr> = match timeout(Duration::from_secs(5), tokio::net::lookup_host((host, port))).await {
        Ok(Ok(a)) => a.collect(),
        _ => return Err(Stop::Failed(NO_NET)),
    };
    let addr = addrs.iter().find(|a| a.is_ipv4()).or(addrs.first()).copied().ok_or(Stop::Failed(NO_NET))?;
    let connect_ms = connect_time(addr).await;
    let dns_ms = match cx.dns_server {
        Some(s) => crate::netinfo::dns_ms(s, host).await,
        None => None,
    };
    Ok((connect_ms, dns_ms))
}

/// M-Lab: the nearest server that takes the download, then the upload to
/// the same server (its access tokens are for that server only).
async fn mlab_steps(cx: &Cx, live: &mut Live) -> Result<Parts, Stop> {
    let plan = cx.plan;
    let targets = ndt7::locate(&cx.locate).await?;
    live.progress = 3.0;
    (cx.report)(live);

    let lane = Arc::new(AtomicU64::new(0));
    let mut refusal = None;
    let mut opened = None;
    for t in targets {
        // Timed before the test starts, so the test's own data can't slow them.
        let Ok((connect_ms, dns_ms)) = timings(cx, &t.host, t.port).await else { continue };
        match ndt7::open(&t.down, lane.clone(), Dir::Down).await {
            Ok(ws) => {
                opened = Some((t, ws, connect_ms, dns_ms));
                break;
            }
            // Too many requests: M-Lab is limiting this connection, so no other server is asked.
            Err(Stop::Refused(r)) if r.status == 429 => return Err(Stop::Refused(r)),
            Err(Stop::Refused(r)) => refusal = Some(r),
            Err(_) => {}
        }
    }
    let Some((target, ws, connect_ms, dns_ms)) = opened else {
        return Err(refusal.map_or(Stop::Failed(ndt7::DOWN), Stop::Refused));
    };
    live.site = target.site.clone();

    let seen = Arc::new(ndt7::Readings::default());
    let work: Work = Box::pin(ndt7::download(ws, lane.clone(), plan.down1, seen.clone()));
    let down1 = transfer(cx, &Busy::Rtt(seen.clone()), live, Dir::Down, vec![(lane, work)], plan.down1, Phase::Down1, (10.0, 55.0)).await?;
    live.down1_mbps = Some(down1.mbps);
    let mut cut_short = None;
    let up = next_part(&mut cut_short, async {
        let lane = Arc::new(AtomicU64::new(0));
        let ws = ndt7::open(&target.up, lane.clone(), Dir::Up).await?;
        let work: Work = Box::pin(ndt7::upload(ws, lane.clone(), plan.up));
        transfer(cx, &Busy::Off, live, Dir::Up, vec![(lane, work)], plan.up, Phase::Up, (55.0, 100.0)).await
    })
    .await?;

    let min_rtt_ms = seen.min().map(r2);
    // The download's round trips over the lowest the server saw: the queue the test built.
    let lag_down = match (&down1.loaded, min_rtt_ms) {
        (Some(l), Some(m)) => Some(r1((l.p50 - m).max(0.0))),
        _ => None,
    };
    Ok(Parts { site: target.site, dns_ms, connect_ms, min_rtt_ms, lag_down, down1, up, cut_short })
}

/// Runs the upload after the download. A refusal there keeps the download
/// and notes why; any other stop still ends the run.
async fn next_part(cut_short: &mut Option<String>, part: impl Future<Output = Result<Throughput, Stop>>) -> Result<Option<Throughput>, Stop> {
    match part.await {
        Ok(t) => Ok(Some(t)),
        Err(Stop::Refused(r)) => {
            // For the dev log: the request, code, any Retry-After. Nothing about the user.
            eprintln!("speed test refused, kept what was measured: {r:?}");
            *cut_short = Some(r.words(" early. What was measured before that is kept."));
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

async fn connect_time(addr: SocketAddr) -> Option<f64> {
    let t0 = Instant::now();
    let _stream = timeout(Duration::from_secs(3), tokio::net::TcpStream::connect(addr)).await.ok()?.ok()?;
    Some(r1(ms(t0.elapsed())))
}

// ---------- transfers ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Down,
    Up,
}

/// One stream of a transfer, counting into its lane.
type Work = Pin<Box<dyn Future<Output = Result<(), Stop>> + Send>>;

/// Ping while data moves: the server's round-trip readings (the download),
/// or none (the upload).
enum Busy {
    Rtt(Arc<ndt7::Readings>),
    Off,
}

/// 1 MB of noise, made once. Uploads send slices of it: nothing on the
/// way can shrink it, and nothing is copied per message.
pub fn noise() -> &'static [u8] {
    static NOISE: OnceLock<Vec<u8>> = OnceLock::new();
    NOISE.get_or_init(|| {
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        (0..1 << 20)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 24) as u8
            })
            .collect()
    })
}

#[allow(clippy::too_many_arguments)]
async fn transfer(
    cx: &Cx,
    busy: &Busy,
    live: &mut Live,
    dir: Dir,
    work: Vec<(Arc<AtomicU64>, Work)>,
    cap: u64,
    phase: Phase,
    span: (f64, f64),
) -> Result<Throughput, Stop> {
    let rule = cx.plan.rule;
    let conns = work.len();
    let base = live.bytes_used;
    live.phase = phase;
    live.phase_s = 0.0;
    live.mbps = 0.0;
    live.lanes = vec![0.0; conns];
    live.samples.clear();
    live.loaded_pings.clear();
    live.progress = span.0;
    (cx.report)(live);

    let index = cx.link.as_ref().map(|l| l.index);
    let if_start = index.and_then(super::link::octets);
    let t0 = Instant::now();
    let mut set = JoinSet::new();
    let mut lanes = Vec::with_capacity(conns);
    for (lane, w) in work {
        lanes.push(lane);
        set.spawn(w);
    }
    // The busy-line pings so far: the server's latest readings.
    let pings_now = || match busy {
        Busy::Rtt(r) => {
            let all = r.since(t0);
            all[all.len().saturating_sub(LOADED_MAX)..].to_vec()
        }
        Busy::Off => Vec::new(),
    };

    let mut points = vec![Point { t: 0.0, bytes: 0 }];
    let mut lane_points = vec![vec![Point { t: 0.0, bytes: 0 }]; conns];
    let mut tick = interval(Duration::from_millis(100));
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    tick.tick().await;
    let mut moved = (0.0f64, 0u64);
    let (how, end, if_end) = loop {
        tick.tick().await;
        // Streams that ended first, so their last bytes are in this reading.
        let mut failed = None;
        while let Some(r) = set.try_join_next() {
            if let Err(e) = r.map_err(|_| Stop::Failed(BROKE)).and_then(|r| r) {
                failed = Some(e);
                break;
            }
        }
        let t = t0.elapsed().as_secs_f64();
        let per: Vec<u64> = lanes.iter().map(|l| l.load(Relaxed)).collect();
        let total: u64 = per.iter().sum();
        live.bytes_used = base + total;
        if let Some(stop) = failed {
            return Err(stop);
        }
        points.push(Point { t, bytes: total });
        for (lp, b) in lane_points.iter_mut().zip(&per) {
            lp.push(Point { t, bytes: *b });
        }
        if total > moved.1 {
            moved = (t, total);
        } else if t - moved.0 > STALL_S {
            return Err(Stop::Failed(STALLED));
        }
        let how = if math::stable(&points, t, &rule).is_some() {
            Some(Ended::Stable)
        } else if t >= rule.max {
            Some(Ended::Time)
        } else if set.is_empty() {
            // Every stream ended: when M-Lab's server ends the part (after
            // about 10 s), or at the cap.
            if total < cap && t < rule.warmup + rule.min_counted {
                return Err(Stop::Failed(BROKE));
            }
            Some(if total >= cap { Ended::Cap } else { Ended::Time })
        } else {
            None
        };
        if let Some(how) = how {
            break (how, t, index.and_then(super::link::octets));
        }
        let a = (t - 1.0).max(0.0);
        live.phase_s = r1(t);
        live.mbps = r1(math::mbps(&points, a, t));
        live.lanes = lane_points.iter().map(|lp| r1(math::mbps(lp, a, t))).collect();
        live.samples = math::samples(&points, t).into_iter().map(r1).collect();
        live.loaded_pings = pings_now();
        live.progress = r1(span.0 + (span.1 - span.0) * (t / rule.max).max(total as f64 / cap.max(1) as f64).min(1.0));
        (cx.report)(live);
    };
    set.abort_all();
    let pings = match busy {
        // The server's readings after the warm-up: the line's queue once it's full.
        Busy::Rtt(r) => r.since(t0 + Duration::from_secs_f64(rule.warmup)),
        Busy::Off => Vec::new(),
    };

    let s = math::summarize(&points, end, how, &rule);
    let total = points.last().map_or(0, |p| p.bytes);
    let if_bytes = match (if_start, if_end) {
        (Some(a), Some(b)) => Some(match dir {
            Dir::Down => b.0.saturating_sub(a.0),
            Dir::Up => b.1.saturating_sub(a.1),
        }),
        _ => None,
    };
    live.bytes_used = base + total;
    live.loaded_pings = pings.clone();
    Ok(Throughput {
        conns: conns as u32,
        mbps: r1(s.mbps),
        per_conn: lane_points.iter().map(|lp| r1(math::mbps(lp, s.from, s.to))).collect(),
        bytes: total,
        seconds: r2(end),
        from_s: r2(s.from),
        to_s: r2(s.to),
        warmup_s: rule.warmup,
        steady: how == Ended::Stable || s.spread <= rule.agree,
        spread_pct: r1(s.spread * 100.0),
        ended: how,
        at_least: s.at_least,
        p10: r1(s.p10),
        p50: r1(s.p50),
        p90: r1(s.p90),
        per_second: math::per_second(&points, end).into_iter().map(r1).collect(),
        samples: math::samples(&points, end).into_iter().map(r1).collect(),
        if_bytes,
        other_mbps: if_bytes.map(|b| r1(math::other_mbps(b, total, end, s.mbps))),
        loaded: PingStats::of(&pings),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::Mutex;
    use tokio::time::sleep;

    const QUICK: Rule = Rule { warmup: 0.2, min_counted: 0.4, max: 1.5, window: 0.2, windows: 3, agree: 0.05 };

    fn rt() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap()
    }

    fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        m.lock().unwrap_or_else(|p| p.into_inner())
    }

    #[test]
    fn only_403_and_429_are_refusals() {
        assert!(refused(403) && refused(429));
        assert!(!refused(200) && !refused(204) && !refused(500) && !refused(404));
    }

    #[test]
    fn refusals_say_what_was_turned_away_and_how_long_to_wait() {
        let r = |status, on, retry_after_s| Stop::Refused(Refusal { status, on, retry_after_s }).text();
        assert_eq!(
            r(403, Req::Download, Some(600)),
            "M-Lab's test server turned a download away (code 403), so the test stopped. Nothing was saved. It asked FX to wait 10 minutes before trying again."
        );
        assert_eq!(r(429, Req::Locate, Some(30)), "M-Lab said FX asked too often (code 429), so the test stopped. Nothing was saved. It asked FX to wait 30 seconds before trying again.");
        assert_eq!(r(403, Req::Locate, None), "M-Lab turned FX away (code 403), so the test stopped. Nothing was saved. Try again later.");
    }

    #[test]
    fn plans() {
        assert_eq!(Plan::of(Mode::Light).bytes(), Some(145_000_000));
        assert_eq!(Plan::of(Mode::Standard).bytes(), None);
    }

    /// M-Lab stand-ins on 127.0.0.1: a locate service and an ndt7 server
    /// (plain ws://). Nothing here reaches M-Lab.
    mod mlab {
        use super::*;
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
        use tokio_tungstenite::tungstenite::{http, Bytes, Message};

        const PROTO: &str = "net.measurementlab.ndt.v7";

        #[derive(Default)]
        struct Seen {
            /// The client answered the server's ping.
            pong: AtomicBool,
            /// Upload bytes the server got, message payloads only.
            received: AtomicU64,
            /// The upload connection ended and the server read all of it.
            up_done: AtomicBool,
            /// Path and query of each test request that reached the server.
            asked: Mutex<Vec<String>>,
            /// The User-Agent of every request, locate's included.
            agents: Mutex<Vec<String>>,
        }

        struct Stand {
            locate: String,
            seen: Arc<Seen>,
        }

        /// `tokens`: the servers locate offers, best first; "no" is turned
        /// away with 403, "slow" with 429, "upno" only for the upload, and
        /// "long" downloads for 30 s instead of 1. `status`: locate's answer. `close_up`: the server
        /// ends the upload after 1.2 s, as M-Lab's does after 10 s.
        fn stand(tokens: &'static [&'static str], status: &'static str, close_up: bool) -> Stand {
            let seen = Arc::new(Seen::default());
            let (tx, rx) = std::sync::mpsc::channel();
            let s = seen.clone();
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
                rt.block_on(async move {
                    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                    tx.send(l.local_addr().unwrap().port()).unwrap();
                    while let Ok((conn, _)) = l.accept().await {
                        tokio::spawn(test_server(conn, s.clone(), close_up));
                    }
                });
            });
            let ws = rx.recv().unwrap();
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            let s = seen.clone();
            std::thread::spawn(move || {
                for conn in l.incoming().flatten() {
                    let _ = locate(conn, ws, tokens, status, &s);
                }
            });
            Stand { locate: format!("http://127.0.0.1:{port}/v2/nearest/ndt/ndt7"), seen }
        }

        fn locate(conn: std::net::TcpStream, ws: u16, tokens: &[&str], status: &str, seen: &Seen) -> std::io::Result<()> {
            let mut w = conn.try_clone()?;
            let mut r = BufReader::new(conn);
            loop {
                let mut h = String::new();
                if r.read_line(&mut h)? == 0 || h.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = h.split_once(':') {
                    if name.eq_ignore_ascii_case("user-agent") {
                        lock(&seen.agents).push(value.trim().to_string());
                    }
                }
            }
            let found: Vec<String> = tokens
                .iter()
                .map(|t| {
                    format!(
                        r#"{{"machine":"mlab1-tst01.mlab-oti.example.org","location":{{"city":"Testville"}},"urls":{{"wss:///ndt/v7/download":"ws://127.0.0.1:{ws}/ndt/v7/download?access_token={t}","wss:///ndt/v7/upload":"ws://127.0.0.1:{ws}/ndt/v7/upload?access_token={t}"}}}}"#
                    )
                })
                .collect();
            let body = if status.starts_with("200") { format!(r#"{{"results":[{}]}}"#, found.join(",")) } else { String::new() };
            w.write_all(format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).as_bytes())
        }

        /// A measurement as M-Lab's server sends them, address and all.
        fn measurement(rtt_us: u64) -> Message {
            Message::Text(format!(r#"{{"ConnectionInfo":{{"Client":"192.0.2.1:5000"}},"TCPInfo":{{"RTT":{rtt_us},"MinRTT":9000}}}}"#).into())
        }

        async fn test_server(conn: tokio::net::TcpStream, seen: Arc<Seen>, close_up: bool) {
            let mut path = String::new();
            let check = |req: &Request, mut resp: Response| -> Result<Response, ErrorResponse> {
                path = req.uri().to_string();
                let h = |n: &str| req.headers().get(n).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                lock(&seen.agents).push(h("user-agent"));
                lock(&seen.asked).push(path.clone());
                if h("sec-websocket-protocol") != PROTO || path.ends_with("access_token=no") {
                    let mut e = ErrorResponse::new(None);
                    *e.status_mut() = http::StatusCode::FORBIDDEN;
                    return Err(e);
                }
                if path.starts_with("/ndt/v7/upload") && path.ends_with("access_token=upno") {
                    let mut e = ErrorResponse::new(None);
                    *e.status_mut() = http::StatusCode::FORBIDDEN;
                    return Err(e);
                }
                if path.ends_with("access_token=slow") {
                    let mut e = ErrorResponse::new(None);
                    *e.status_mut() = http::StatusCode::TOO_MANY_REQUESTS;
                    return Err(e);
                }
                resp.headers_mut().insert("sec-websocket-protocol", http::HeaderValue::from_static(PROTO));
                Ok(resp)
            };
            // The connect-time probe connects and leaves: no handshake.
            let Ok(ws) = tokio_tungstenite::accept_hdr_async(conn, check).await else { return };
            let (mut tx, mut rx) = ws.split();
            let s = seen.clone();
            let reader = tokio::spawn(async move {
                while let Some(Ok(m)) = rx.next().await {
                    match m {
                        Message::Pong(_) => s.pong.store(true, Relaxed),
                        Message::Binary(b) => {
                            s.received.fetch_add(b.len() as u64, Relaxed);
                        }
                        Message::Close(_) => break,
                        _ => {}
                    }
                }
            });
            if path.starts_with("/ndt/v7/download") {
                let _ = tx.send(Message::Ping(Bytes::from_static(b"fx"))).await;
                let _ = tx.send(measurement(30_000)).await;
                // The largest message ndt7 allows.
                let _ = tx.send(Message::Binary(vec![1u8; 1 << 24].into())).await;
                let secs = if path.ends_with("access_token=long") { 30 } else { 1 };
                let t0 = Instant::now();
                let mut i = 0u64;
                while t0.elapsed() < Duration::from_secs(secs) {
                    if tx.send(Message::Binary(vec![2u8; 256 * 1024].into())).await.is_err() {
                        return;
                    }
                    if i % 4 == 0 {
                        let _ = tx.send(measurement(20_000 + i * 100)).await;
                    }
                    i += 1;
                    sleep(Duration::from_millis(10)).await;
                }
                let _ = tx.send(Message::Close(None)).await;
                let _ = timeout(Duration::from_secs(2), reader).await;
            } else {
                if close_up {
                    sleep(Duration::from_millis(1200)).await;
                    let _ = tx.send(Message::Close(None)).await;
                }
                let _ = timeout(Duration::from_secs(5), reader).await;
                seen.up_done.store(true, Relaxed);
            }
        }

        fn cx(s: &Stand, plan: Plan) -> Cx {
            Cx {
                locate: ndt7::Locate { url: s.locate.clone(), plain: true },
                plan,
                stop: Arc::new(AtomicBool::new(false)),
                halt: Box::new(|| None),
                report: Box::new(|_| {}),
                link: None,
                dns_server: None,
            }
        }

        const WHOLE: Plan = Plan { rule: QUICK, down1: UNCAPPED, up: UNCAPPED };
        /// Never settles, so only Stop or a halt ends it.
        const ENDLESS: Plan = Plan { rule: Rule { max: 30.0, agree: -1.0, ..QUICK }, down1: UNCAPPED, up: UNCAPPED };

        #[test]
        fn a_whole_mlab_run() {
            let s = stand(&["no", "ok"], "200 OK", true);
            let r = rt().block_on(run(&cx(&s, WHOLE), 1, Mode::Standard)).unwrap();
            assert_eq!((r.server.as_str(), r.site.as_deref()), ("M-Lab", Some("TST")));
            assert!(r.down1.bytes >= 1 << 24, "the 16 MB message came through");
            assert_eq!(r.down1.conns, 1);
            assert!(s.seen.pong.load(Relaxed), "the server's ping was answered");
            assert!(r.idle.is_none() && r.down6.is_none() && r.lag_up.is_none(), "only Cloudflare's results had these");
            assert_eq!(r.min_rtt_ms, Some(9.0));
            assert!(r.down1.loaded.is_some(), "the server's readings stand in for busy-line pings");
            assert!(r.lag_down.is_some_and(|l| l > 0.0));
            let up = r.up.as_ref().expect("the upload ran");
            assert!(up.bytes > 0 && s.seen.received.load(Relaxed) > 0);
            assert_eq!(r.cut_short, None);
            assert!(r.connect_ms.is_some());
            // The refused server was asked once and left; the upload went to the server that took the download.
            assert_eq!(
                *lock(&s.seen.asked),
                ["/ndt/v7/download?access_token=no", "/ndt/v7/download?access_token=ok", "/ndt/v7/upload?access_token=ok"]
            );
            let agents = lock(&s.seen.agents);
            assert_eq!(agents.len(), 4, "locate and three test requests");
            assert!(agents.iter().all(|a| a.starts_with("FXLauncher/") && a.ends_with(" fx-ndt7/1")), "{agents:?}");
        }

        #[test]
        fn mlab_caps_end_the_parts() {
            let s = stand(&["ok"], "200 OK", false);
            let plan = Plan { rule: QUICK, down1: 20_000_000, up: 4_000_000 };
            let r = rt().block_on(run(&cx(&s, plan), 1, Mode::Light)).unwrap();
            assert_eq!(r.down1.ended, Ended::Cap);
            assert!(r.down1.at_least && r.down1.bytes >= 20_000_000);
            let up = r.up.expect("the upload ran");
            assert_eq!(up.ended, Ended::Cap);
            assert!(up.bytes >= 4_000_000);
            let t0 = Instant::now();
            while !s.seen.up_done.load(Relaxed) && t0.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(20));
            }
            let got = s.seen.received.load(Relaxed);
            assert!(got <= up.bytes && up.bytes - got <= up.bytes / 100, "counted {} vs received {got}: only framing apart", up.bytes);
        }

        #[test]
        fn mlab_too_many_requests_asks_no_other_server() {
            let s = stand(&["slow", "ok"], "200 OK", false);
            let stop = rt().block_on(run(&cx(&s, WHOLE), 1, Mode::Standard)).unwrap_err();
            assert_eq!(stop, Stop::Refused(Refusal { status: 429, on: Req::Download, retry_after_s: None }));
            assert_eq!(lock(&s.seen.asked).len(), 1);
        }

        #[test]
        fn mlab_locate_limit_is_a_refusal() {
            let s = stand(&["ok"], "429 Too Many Requests", false);
            let stop = rt().block_on(run(&cx(&s, WHOLE), 1, Mode::Standard)).unwrap_err();
            assert_eq!(stop, Stop::Refused(Refusal { status: 429, on: Req::Locate, retry_after_s: None }));
            assert!(stop.text().starts_with("M-Lab said FX asked too often (code 429), so the test stopped."), "{}", stop.text());
            assert!(lock(&s.seen.asked).is_empty());
        }

        #[test]
        fn mlab_busy_says_so() {
            let s = stand(&["ok"], "204 No Content", false);
            let r = rt().block_on(run(&cx(&s, WHOLE), 1, Mode::Standard));
            assert_eq!(r.unwrap_err(), Stop::Failed(ndt7::BUSY));
            assert!(lock(&s.seen.asked).is_empty(), "no test started");
        }

        #[test]
        fn mlab_refusals_name_mlab_and_are_never_retried() {
            let s = stand(&["no", "no"], "200 OK", false);
            let stop = rt().block_on(run(&cx(&s, WHOLE), 1, Mode::Standard)).unwrap_err();
            assert_eq!(stop, Stop::Refused(Refusal { status: 403, on: Req::Download, retry_after_s: None }));
            assert!(stop.text().starts_with("M-Lab's test server turned a download away (code 403)"), "{}", stop.text());
            assert_eq!(lock(&s.seen.asked).len(), 2, "each server asked once");
        }

        #[test]
        fn mlab_locate_error_says_so() {
            let s = stand(&["ok"], "503 Service Unavailable", false);
            let r = rt().block_on(run(&cx(&s, WHOLE), 1, Mode::Standard));
            assert_eq!(r.unwrap_err(), Stop::Failed(ndt7::NO_SERVER));
        }

        #[test]
        fn an_upload_refusal_keeps_the_download() {
            let s = stand(&["upno"], "200 OK", false);
            let r = rt().block_on(run(&cx(&s, WHOLE), 1, Mode::Standard)).unwrap();
            assert!(r.down1.bytes > 0 && r.up.is_none());
            assert_eq!(
                r.cut_short.as_deref(),
                Some("M-Lab's test server turned an upload away (code 403), so the test stopped early. What was measured before that is kept. Try again later.")
            );
        }

        #[test]
        fn stop_ends_the_run_at_once() {
            let s = stand(&["long"], "200 OK", false);
            let c = cx(&s, ENDLESS);
            let stop = c.stop.clone();
            let t0 = Instant::now();
            let r = rt().block_on(async {
                tokio::spawn(async move {
                    sleep(Duration::from_millis(600)).await;
                    stop.store(true, Relaxed);
                });
                run(&c, 1, Mode::Standard).await
            });
            assert_eq!(r.unwrap_err(), Stop::User);
            assert!(t0.elapsed() < Duration::from_millis(1500), "stopped within a tick");
        }

        #[test]
        fn a_game_starting_halts_the_run() {
            let s = stand(&["long"], "200 OK", false);
            let mut c = cx(&s, ENDLESS);
            let t0 = Instant::now();
            c.halt = Box::new(move || (t0.elapsed() > Duration::from_millis(500)).then_some("a game started"));
            let r = rt().block_on(run(&c, 1, Mode::Standard));
            assert_eq!(r.unwrap_err(), Stop::Halt("a game started"));
        }
    }
}
