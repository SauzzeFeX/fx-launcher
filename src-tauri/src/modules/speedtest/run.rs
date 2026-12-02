//! The speed test itself. One run: look up and connect to the server, 20
//! pings on one warm connection, download on 1 connection, then on 6, then
//! upload on 4. While data moves, the same warm connection pings every
//! 250 ms (ping under load). Each stream is its own TCP connection (no
//! HTTP/2 here), and every byte is counted as it arrives or leaves.
//!
//! Nothing here touches the app's state: the caller passes in what to
//! report to and when to stop, so the whole run can be tested against a
//! local stand-in server.

use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{interval, sleep, timeout, MissedTickBehavior};

use super::math::{self, Ended, PingStats, Point, Rule, RULE};
use super::server::{refused, Server};
use super::{Live, Mode, Phase, SpeedResult, Throughput};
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
    Ping,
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

impl Refusal {
    fn of(status: reqwest::StatusCode, headers: &reqwest::header::HeaderMap, on: Req) -> Option<Refusal> {
        refused(status.as_u16()).then(|| Refusal {
            status: status.as_u16(),
            on,
            retry_after_s: headers.get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()?.trim().parse().ok()),
        })
    }
}

impl Refusal {
    /// `kept`: what the run does with what it measured before the refusal.
    fn words(self, kept: &str) -> String {
        let what = match (self.status, self.on) {
            (429, _) => "said FX asked too often",
            (_, Req::Ping) => "turned a ping away",
            (_, Req::Download) => "turned a download away",
            (_, Req::Upload) => "turned an upload away",
        };
        let wait = match self.retry_after_s {
            Some(s) if s >= 120 => format!("It asked FX to wait {} minutes before trying again.", s.div_ceil(60)),
            Some(s) => format!("It asked FX to wait {s} seconds before trying again."),
            None => "Try again later.".into(),
        };
        format!("Cloudflare's test server {what} (code {}), so the test stopped{kept} {wait}", self.status)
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
pub const SERVER: &str = "The test server had a problem. Nothing was saved. Try again in a few minutes.";

/// Sizes and timing for one run.
#[derive(Debug, Clone, Copy)]
pub struct Plan {
    pub rule: Rule,
    /// Data caps in bytes: download on 1 connection, on 6, upload on 4.
    pub down1: u64,
    pub down6: u64,
    pub up: u64,
    pub pings: usize,
}

impl Plan {
    pub fn of(mode: Mode) -> Plan {
        match mode {
            // About what Cloudflare's own test asks for at most (about 1 GB down, 0.3 GB up).
            Mode::Standard => Plan { rule: RULE, down1: 250_000_000, down6: 700_000_000, up: 300_000_000, pings: 20 },
            Mode::Light => Plan { rule: RULE, down1: 30_000_000, down6: 70_000_000, up: 45_000_000, pings: 20 },
        }
    }

    /// The most a run can use; most lines use less, since a phase stops once its speed settles.
    pub fn bytes(&self) -> u64 {
        self.down1 + self.down6 + self.up
    }
}

/// What a run needs from its caller.
pub struct Cx {
    pub server: Arc<dyn Server>,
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

const UA: &str = "FXLauncher-speedtest";
const PING_TIMEOUT: Duration = Duration::from_secs(2);
/// Loaded pings wait longer: on a badly queued line the answer is the result.
/// One that runs out is kept at this value, a floor, not left out.
const LOADED_TIMEOUT: Duration = Duration::from_secs(3);
/// As Cloudflare's own test: a loaded ping every 400 ms, at most 20 per phase.
const PING_EVERY: Duration = Duration::from_millis(400);
const LOADED_MAX: usize = 20;
/// No new bytes for this long fails the run.
const STALL_S: f64 = 5.0;
/// Idle pings give up after this long.
const IDLE_MAX: Duration = Duration::from_secs(15);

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

fn client() -> Result<reqwest::Client, Stop> {
    reqwest::Client::builder()
        .user_agent(UA)
        .pool_max_idle_per_host(1)
        .connect_timeout(Duration::from_secs(5))
        .tcp_nodelay(true)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| Stop::Failed(NO_NET))
}

async fn steps(cx: &Cx, id: u64, mode: Mode) -> Result<SpeedResult, Stop> {
    let started = Instant::now();
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    let hour = super::link::local_time().3;
    let plan = cx.plan;
    let kind = cx.link.as_ref().map_or(LinkKind::Other, |l| l.kind);
    let mut live = Live::new(id, mode, plan, Some(kind));
    (cx.report)(&live);

    // Look the server up and time a plain TCP connect, before any HTTP request.
    let host = cx.server.host().to_string();
    let addrs: Vec<SocketAddr> = match timeout(Duration::from_secs(5), tokio::net::lookup_host((host.as_str(), cx.server.port()))).await {
        Ok(Ok(a)) => a.collect(),
        _ => return Err(Stop::Failed(NO_NET)),
    };
    let addr = addrs.iter().find(|a| a.is_ipv4()).or(addrs.first()).copied().ok_or(Stop::Failed(NO_NET))?;
    let connect_ms = connect_time(addr).await;
    let dns_ms = match cx.dns_server {
        Some(s) => crate::netinfo::dns_ms(s, &host).await,
        None => None,
    };

    live.phase = Phase::Ping;
    live.progress = 3.0;
    (cx.report)(&live);
    let pinger = Arc::new(Pinger::new(cx.server.clone())?);
    let idle = idle_pings(cx, &pinger, &mut live).await?;
    let idle = PingStats::of(&idle).ok_or(Stop::Failed(NO_NET))?;
    live.idle_ms = Some(r1(idle.p50));

    let down1 = transfer(cx, &pinger, &mut live, Dir::Down, 1, plan.down1, Phase::Down1, (10.0, 35.0)).await?;
    live.down1_mbps = Some(down1.mbps);
    // A refusal after the first download keeps what was measured; later parts are skipped.
    let mut cut_short = None;
    let down6 = next_part(&pinger, &mut cut_short, transfer(cx, &pinger, &mut live, Dir::Down, 6, plan.down6, Phase::Down6, (35.0, 65.0))).await?;
    live.down6_mbps = down6.as_ref().map(|t| t.mbps);
    let up = next_part(&pinger, &mut cut_short, transfer(cx, &pinger, &mut live, Dir::Up, 4, plan.up, Phase::Up, (65.0, 100.0))).await?;

    let lag = |t: Option<&Throughput>| t?.loaded.as_ref().map(|l| r1(math::busy_lag(&idle, l)));
    // Without the 6-connection download, the busy-line lag comes from the 1-connection one.
    let (lag_down, lag_up) = (lag(down6.as_ref().or(Some(&down1))), lag(up.as_ref()));
    let sqm_hint = [lag_down, lag_up].into_iter().flatten().any(|l| l >= math::SQM_FROM_MS);
    Ok(SpeedResult {
        v: 1,
        mode,
        at,
        hour,
        link: kind,
        link_mbps: cx.link.as_ref().and_then(|l| l.down_mbps),
        wifi_signal: cx.link.as_ref().and_then(|l| l.wifi_signal),
        server: cx.server.name().into(),
        site: pinger.site(),
        dns_ms,
        connect_ms,
        idle,
        lag_down,
        lag_up,
        sqm_hint,
        bytes_total: live.bytes_used,
        seconds_total: r1(started.elapsed().as_secs_f64()),
        down1,
        down6,
        up,
        cut_short,
    })
}

/// Runs a part after the first download, unless the server already refused:
/// then it and every later part are skipped (never started, so no request goes
/// out) and the reason is noted. Any other stop still ends the run.
async fn next_part(
    pinger: &Pinger,
    cut_short: &mut Option<String>,
    part: impl std::future::Future<Output = Result<Throughput, Stop>>,
) -> Result<Option<Throughput>, Stop> {
    let note = |r: Refusal, cut_short: &mut Option<String>| {
        // For the dev log: which request, which code, any Retry-After. Nothing about the user.
        eprintln!("speed test refused, kept what was measured: {r:?}");
        *cut_short = Some(r.words(" early. What was measured before that is kept."));
    };
    if cut_short.is_none() {
        // A refusal the last ping of the part before caught, after that part's result was in.
        if let Some(r) = pinger.refusal() {
            note(r, cut_short);
        }
    }
    if cut_short.is_some() {
        return Ok(None);
    }
    match part.await {
        Ok(t) => Ok(Some(t)),
        Err(Stop::Refused(r)) => {
            note(r, cut_short);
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

// ---------- ping ----------

/// Pings over one kept-alive connection: a tiny request, time to first
/// byte, minus the time the server says it spent. A ping that had to open a
/// new connection (the first, or after a timeout, or when the server
/// quietly replaced it) is left out.
struct Pinger {
    client: reqwest::Client,
    server: Arc<dyn Server>,
    url: String,
    /// The last answer's connection id; None while there's no warm connection.
    last: Mutex<Option<Option<String>>>,
    site: Mutex<Option<String>>,
    /// The server answered with an error (not a refusal) at least once.
    server_err: AtomicBool,
    /// The first refusal a ping got, kept so no later part starts after it.
    refusal: Mutex<Option<Refusal>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Pinger {
    fn new(server: Arc<dyn Server>) -> Result<Pinger, Stop> {
        Ok(Pinger { client: client()?, url: server.ping_url(), server, last: Mutex::new(None), site: Mutex::new(None), server_err: AtomicBool::new(false), refusal: Mutex::new(None) })
    }

    fn site(&self) -> Option<String> {
        lock(&self.site).clone()
    }

    fn refusal(&self) -> Option<Refusal> {
        *lock(&self.refusal)
    }

    /// One ping in ms; None when it timed out, failed, or opened a new connection.
    async fn once(&self, limit: Duration) -> Result<Option<f64>, Stop> {
        let t0 = Instant::now();
        let resp = match timeout(limit, self.client.get(&self.url).send()).await {
            Ok(Ok(r)) => r,
            _ => {
                *lock(&self.last) = None;
                return Ok(None);
            }
        };
        let ttfb = ms(t0.elapsed());
        let status = resp.status();
        if let Some(r) = Refusal::of(status, resp.headers(), Req::Ping) {
            lock(&self.refusal).get_or_insert(r);
            return Err(Stop::Refused(r));
        }
        if !status.is_success() {
            self.server_err.store(true, Relaxed);
        }
        let (server_ms, cid, site) = {
            let h = resp.headers();
            (self.server.server_ms(h), self.server.connection_id(h), self.server.site(h))
        };
        if site.is_some() {
            *lock(&self.site) = site;
        }
        let ok = status.is_success() && matches!(timeout(PING_TIMEOUT, resp.bytes()).await, Ok(Ok(_)));
        let mut last = lock(&self.last);
        if !ok {
            *last = None;
            return Ok(None);
        }
        let same = match (&*last, &cid) {
            (None, _) => false,
            (Some(Some(a)), Some(b)) => a == b,
            _ => true,
        };
        *last = Some(cid);
        Ok(same.then(|| r2(math::ping_ms(ttfb, server_ms))))
    }
}

async fn idle_pings(cx: &Cx, p: &Pinger, live: &mut Live) -> Result<Vec<f64>, Stop> {
    let t0 = Instant::now();
    // Opens the connection and learns the server's site; never counted.
    p.once(PING_TIMEOUT).await?;
    live.site = p.site();
    let want = cx.plan.pings;
    let mut out = Vec::with_capacity(want);
    let mut tries = 0;
    while out.len() < want && tries < want + 10 && t0.elapsed() < IDLE_MAX {
        tries += 1;
        if let Some(ms) = p.once(PING_TIMEOUT).await? {
            out.push(ms);
        }
        live.idle_pings = out.clone();
        live.phase_s = r1(t0.elapsed().as_secs_f64());
        live.progress = r1(3.0 + 7.0 * out.len() as f64 / want.max(1) as f64);
        (cx.report)(live);
        sleep(Duration::from_millis(30)).await;
    }
    if out.len() < (want / 4).max(1) {
        return Err(Stop::Failed(if p.server_err.load(Relaxed) { SERVER } else { NO_NET }));
    }
    Ok(out)
}

/// Pings every 400 ms on the warm connection while a transfer runs, at most 20.
struct Loaded {
    stop: Arc<AtomicBool>,
    refused: Arc<Mutex<Option<Stop>>>,
    out: Arc<Mutex<Vec<f64>>>,
    task: Option<JoinHandle<()>>,
}

impl Loaded {
    fn start(p: Arc<Pinger>) -> Loaded {
        let stop = Arc::new(AtomicBool::new(false));
        let refused = Arc::new(Mutex::new(None));
        let out = Arc::new(Mutex::new(Vec::new()));
        let (s, r, o) = (stop.clone(), refused.clone(), out.clone());
        let task = tokio::spawn(async move {
            while !s.load(Relaxed) && lock(&o).len() < LOADED_MAX {
                let began = Instant::now();
                match p.once(LOADED_TIMEOUT).await {
                    Ok(Some(ms)) => lock(&o).push(ms),
                    Ok(None) if began.elapsed() >= LOADED_TIMEOUT => lock(&o).push(ms(LOADED_TIMEOUT)),
                    Ok(None) => {}
                    Err(e) => {
                        *lock(&r) = Some(e);
                        return;
                    }
                }
                // Wait out the rest of the 400 ms, a little at a time so the phase's end isn't held up.
                while !s.load(Relaxed) && began.elapsed() < PING_EVERY {
                    sleep((PING_EVERY.saturating_sub(began.elapsed())).min(Duration::from_millis(50))).await;
                }
            }
        });
        Loaded { stop, refused, out, task: Some(task) }
    }

    fn pings(&self) -> Vec<f64> {
        lock(&self.out).clone()
    }

    fn refused(&self) -> Option<Stop> {
        *lock(&self.refused)
    }

    /// Lets a ping in flight finish, so the connection stays warm for the next phase.
    async fn finish(mut self) -> Vec<f64> {
        self.stop.store(true, Relaxed);
        if let Some(task) = self.task.take() {
            let abort = task.abort_handle();
            if timeout(LOADED_TIMEOUT + Duration::from_millis(500), task).await.is_err() {
                abort.abort();
            }
        }
        self.pings()
    }
}

impl Drop for Loaded {
    fn drop(&mut self) {
        if let Some(t) = &self.task {
            t.abort();
        }
    }
}

// ---------- transfers ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dir {
    Down,
    Up,
}

/// Takes the next request's size from what's left of the phase's cap.
fn take(left: &AtomicU64, conns: u64, max: u64) -> u64 {
    let mut cur = left.load(Relaxed);
    loop {
        let n = math::next_chunk(cur, conns, max);
        if n == 0 {
            return 0;
        }
        match left.compare_exchange_weak(cur, cur - n, Relaxed, Relaxed) {
            Ok(_) => return n,
            Err(v) => cur = v,
        }
    }
}

fn check(resp: &reqwest::Response, on: Req) -> Result<(), Stop> {
    let status = resp.status();
    if let Some(r) = Refusal::of(status, resp.headers(), on) {
        Err(Stop::Refused(r))
    } else if !status.is_success() {
        Err(Stop::Failed(SERVER))
    } else {
        Ok(())
    }
}

/// One download stream: requests in a row on its own connection, every
/// chunk counted as it arrives and dropped.
async fn down(c: reqwest::Client, s: Arc<dyn Server>, lane: Arc<AtomicU64>, left: Arc<AtomicU64>, conns: u64) -> Result<(), Stop> {
    loop {
        let n = take(&left, conns, s.max_request());
        if n == 0 {
            return Ok(());
        }
        let mut resp = c.get(s.down_url(n)).send().await.map_err(|_| Stop::Failed(BROKE))?;
        check(&resp, Req::Download)?;
        while let Some(chunk) = resp.chunk().await.map_err(|_| Stop::Failed(BROKE))? {
            lane.fetch_add(chunk.len() as u64, Relaxed);
        }
    }
}

/// 64 KB of noise, made once. Uploads send slices of it: nothing on the
/// way can shrink it, and nothing is copied per request.
fn noise() -> &'static [u8] {
    static NOISE: OnceLock<Vec<u8>> = OnceLock::new();
    NOISE.get_or_init(|| {
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        (0..64 * 1024)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 24) as u8
            })
            .collect()
    })
}

/// An upload body of `left` bytes, sent as it's asked for (chunked, no
/// length up front), counting each piece.
///
/// The count is bytes handed to the socket, not bytes the server has
/// received: at the start it runs ahead while Windows' send buffer fills.
/// The 2 s warm-up that's left out of the result covers that, and the hand
/// check against the adapter's own byte count (within about 5%) proves it.
struct Counted {
    left: u64,
    lane: Arc<AtomicU64>,
}

impl futures_core::Stream for Counted {
    type Item = Result<&'static [u8], std::io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if self.left == 0 {
            return Poll::Ready(None);
        }
        let n = self.left.min(noise().len() as u64);
        self.left -= n;
        self.lane.fetch_add(n, Relaxed);
        Poll::Ready(Some(Ok(&noise()[..n as usize])))
    }
}

/// One upload stream: POSTs in a row on its own connection.
async fn up(c: reqwest::Client, s: Arc<dyn Server>, lane: Arc<AtomicU64>, left: Arc<AtomicU64>, conns: u64) -> Result<(), Stop> {
    loop {
        let n = take(&left, conns, s.max_request());
        if n == 0 {
            return Ok(());
        }
        let body = reqwest::Body::wrap_stream(Counted { left: n, lane: lane.clone() });
        let resp = c
            .post(s.up_url())
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .body(body)
            .send()
            .await
            .map_err(|_| Stop::Failed(BROKE))?;
        check(&resp, Req::Upload)?;
        resp.bytes().await.map_err(|_| Stop::Failed(BROKE))?;
    }
}

#[allow(clippy::too_many_arguments)]
async fn transfer(
    cx: &Cx,
    pinger: &Arc<Pinger>,
    live: &mut Live,
    dir: Dir,
    conns: usize,
    cap: u64,
    phase: Phase,
    span: (f64, f64),
) -> Result<Throughput, Stop> {
    let rule = cx.plan.rule;
    let base = live.bytes_used;
    live.phase = phase;
    live.phase_s = 0.0;
    live.mbps = 0.0;
    live.lanes = vec![0.0; conns];
    live.samples.clear();
    live.loaded_pings.clear();
    live.progress = span.0;
    (cx.report)(live);

    let lanes: Vec<Arc<AtomicU64>> = (0..conns).map(|_| Arc::new(AtomicU64::new(0))).collect();
    let left = Arc::new(AtomicU64::new(cap));
    let index = cx.link.as_ref().map(|l| l.index);
    let mut clients = Vec::with_capacity(conns);
    for _ in 0..conns {
        clients.push(client()?);
    }
    let if_start = index.and_then(super::link::octets);
    let loaded = Loaded::start(pinger.clone());
    let t0 = Instant::now();
    let mut set = JoinSet::new();
    for (c, lane) in clients.into_iter().zip(&lanes) {
        let (s, lane, left) = (cx.server.clone(), lane.clone(), left.clone());
        match dir {
            Dir::Down => set.spawn(down(c, s, lane, left, conns as u64)),
            Dir::Up => set.spawn(up(c, s, lane, left, conns as u64)),
        };
    }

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
        if let Some(stop) = failed.or_else(|| loaded.refused()) {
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
            Some(Ended::Cap)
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
        live.loaded_pings = loaded.pings();
        live.progress = r1(span.0 + (span.1 - span.0) * (t / rule.max).max(total as f64 / cap.max(1) as f64).min(1.0));
        (cx.report)(live);
    };
    set.abort_all();
    let pings = loaded.finish().await;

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
    use crate::modules::speedtest::server::Cloudflare;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    /// A stand-in for the test server on 127.0.0.1, plain HTTP/1.1 with
    /// keep-alive: `/__down?bytes=N` sends N bytes, `/__up` reads a chunked
    /// body. Counts requests and the upload bytes it actually received.
    struct Stand {
        port: u16,
        requests: Arc<AtomicU64>,
        received: Arc<AtomicU64>,
    }

    /// `fail`: a status line every request gets instead of the data.
    fn stand(fail: Option<&'static str>, slow: bool) -> Stand {
        stand_on(fail, None, slow)
    }

    /// `fail_up`: a status line uploads get, after their body is read.
    fn stand_on(fail: Option<&'static str>, fail_up: Option<&'static str>, slow: bool) -> Stand {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let (requests, received) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        let (rq, rc) = (requests.clone(), received.clone());
        std::thread::spawn(move || {
            for (cid, conn) in l.incoming().enumerate() {
                let Ok(conn) = conn else { continue };
                let (rq, rc) = (rq.clone(), rc.clone());
                std::thread::spawn(move || {
                    let _ = serve(conn, cid, fail, fail_up, slow, &rq, &rc);
                });
            }
        });
        Stand { port, requests, received }
    }

    fn serve(conn: std::net::TcpStream, cid: usize, fail: Option<&str>, fail_up: Option<&str>, slow: bool, rq: &AtomicU64, rc: &AtomicU64) -> std::io::Result<()> {
        let mut w = conn.try_clone()?;
        let mut r = BufReader::new(conn);
        loop {
            let mut line = String::new();
            if r.read_line(&mut line)? == 0 {
                return Ok(());
            }
            let target = line.split_whitespace().nth(1).unwrap_or("").to_string();
            let mut chunked = false;
            loop {
                let mut h = String::new();
                r.read_line(&mut h)?;
                if h.trim().is_empty() {
                    break;
                }
                chunked |= h.to_ascii_lowercase().starts_with("transfer-encoding: chunked");
            }
            rq.fetch_add(1, Relaxed);
            if let Some(f) = fail {
                w.write_all(format!("HTTP/1.1 {f}\r\ncontent-length: 0\r\n\r\n").as_bytes())?;
                continue;
            }
            if chunked {
                let mut buf = vec![0u8; 64 * 1024];
                loop {
                    let mut size = String::new();
                    r.read_line(&mut size)?;
                    let n = usize::from_str_radix(size.trim().split(';').next().unwrap_or("0"), 16).unwrap_or(0);
                    if n == 0 {
                        let mut end = String::new();
                        r.read_line(&mut end)?;
                        break;
                    }
                    let mut left = n;
                    while left > 0 {
                        let k = left.min(buf.len());
                        r.read_exact(&mut buf[..k])?;
                        left -= k;
                    }
                    rc.fetch_add(n as u64, Relaxed);
                    let mut crlf = [0u8; 2];
                    r.read_exact(&mut crlf)?;
                }
                if let Some(f) = fail_up {
                    w.write_all(format!("HTTP/1.1 {f}\r\ncontent-length: 0\r\n\r\n").as_bytes())?;
                    continue;
                }
            }
            let bytes: usize = target.split("bytes=").nth(1).and_then(|v| v.parse().ok()).unwrap_or(0);
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {bytes}\r\ncolo: TST\r\nserver-timing: cfSpeedEdge;dur=0, cfSpeedWorker;dur=0\r\nserver-timing: cfL4;desc=\"?proto=TCP&cid={cid}\"\r\n\r\n"
            );
            w.write_all(head.as_bytes())?;
            let block = [7u8; 16 * 1024];
            let mut left = bytes;
            while left > 0 {
                let k = left.min(block.len());
                w.write_all(&block[..k])?;
                left -= k;
                if slow {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
        }
    }

    const QUICK: Rule = Rule { warmup: 0.2, min_counted: 0.4, max: 1.5, window: 0.2, windows: 3, agree: 0.05 };

    fn cx(port: u16, plan: Plan) -> Cx {
        Cx {
            server: Arc::new(Cloudflare::at(&format!("http://127.0.0.1:{port}"), "127.0.0.1", port)),
            plan,
            stop: Arc::new(AtomicBool::new(false)),
            halt: Box::new(|| None),
            report: Box::new(|_| {}),
            link: None,
            dns_server: None,
        }
    }

    fn rt() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap()
    }

    #[test]
    fn a_whole_run_counts_every_byte() {
        let s = stand(None, false);
        let plan = Plan { rule: QUICK, down1: 3_000_000, down6: 6_000_000, up: 4_000_000, pings: 5 };
        let r = rt().block_on(run(&cx(s.port, plan), 1, Mode::Light)).unwrap();
        // A fast local server runs out of data before the speed settles: "at least".
        let (down6, up) = (r.down6.as_ref().unwrap(), r.up.as_ref().unwrap());
        assert_eq!((r.down1.bytes, down6.bytes, up.bytes), (3_000_000, 6_000_000, 4_000_000));
        assert_eq!(s.received.load(Relaxed), 4_000_000, "the stand-in got every upload byte, chunked");
        assert_eq!(down6.per_conn.len(), 6);
        assert_eq!(up.conns, 4);
        assert_eq!(r.site.as_deref(), Some("TST"));
        assert_eq!(r.idle.n, 5);
        assert_eq!(r.bytes_total, 13_000_000);
        assert!(down6.mbps > 0.0 && up.mbps > 0.0);
        assert!(r.connect_ms.is_some());
        assert_eq!(r.cut_short, None);
    }

    #[test]
    fn a_refusal_after_the_downloads_keeps_them() {
        let s = stand_on(None, Some("429 Too Many Requests\r\nretry-after: 30"), false);
        let plan = Plan { rule: QUICK, down1: 3_000_000, down6: 6_000_000, up: 4_000_000, pings: 5 };
        let r = rt().block_on(run(&cx(s.port, plan), 1, Mode::Light)).unwrap();
        assert_eq!((r.down1.bytes, r.down6.as_ref().map(|t| t.bytes)), (3_000_000, Some(6_000_000)));
        assert_eq!(r.up, None);
        assert_eq!(r.lag_up, None);
        assert!(r.bytes_total >= 9_000_000, "counts what moved, the refused upload included");
        assert_eq!(
            r.cut_short.as_deref(),
            Some("Cloudflare's test server said FX asked too often (code 429), so the test stopped early. What was measured before that is kept. It asked FX to wait 30 seconds before trying again.")
        );
    }

    #[test]
    fn a_refusal_a_ping_caught_skips_the_next_part() {
        // The last busy-line ping of a part can be refused after that part's result is in.
        let p = Pinger::new(Arc::new(Cloudflare::at("http://127.0.0.1:9", "127.0.0.1", 9))).unwrap();
        *lock(&p.refusal) = Some(Refusal { status: 403, on: Req::Ping, retry_after_s: None });
        let mut cut_short = None;
        let part = async { panic!("a refused run must not start another part") };
        let r = rt().block_on(next_part(&p, &mut cut_short, part)).unwrap();
        assert!(r.is_none());
        assert!(cut_short.unwrap().starts_with("Cloudflare's test server turned a ping away (code 403), so the test stopped early."));
    }

    #[test]
    fn a_refusal_ends_the_run_without_a_retry() {
        let s = stand(Some("429 Too Many Requests"), false);
        let plan = Plan { rule: QUICK, down1: 1_000_000, down6: 1_000_000, up: 1_000_000, pings: 5 };
        let r = rt().block_on(run(&cx(s.port, plan), 1, Mode::Light));
        let stop = r.unwrap_err();
        assert_eq!(stop, Stop::Refused(Refusal { status: 429, on: Req::Ping, retry_after_s: None }));
        assert_eq!(s.requests.load(Relaxed), 1);
        assert_eq!(
            stop.text(),
            "Cloudflare's test server said FX asked too often (code 429), so the test stopped. Nothing was saved. Try again later."
        );
        let r = Refusal { status: 403, on: Req::Download, retry_after_s: Some(600) };
        assert!(Stop::Refused(r).text().contains("turned a download away (code 403)") && Stop::Refused(r).text().ends_with("wait 10 minutes before trying again."));
    }

    #[test]
    fn a_server_error_says_so() {
        let s = stand(Some("503 Service Unavailable"), false);
        let plan = Plan { rule: QUICK, down1: 1_000_000, down6: 1_000_000, up: 1_000_000, pings: 2 };
        let r = rt().block_on(run(&cx(s.port, plan), 1, Mode::Light));
        assert_eq!(r.unwrap_err(), Stop::Failed(SERVER));
    }

    #[test]
    fn stop_ends_the_run_at_once() {
        let s = stand(None, true);
        let plan = Plan { rule: Rule { max: 30.0, ..QUICK }, down1: 10_000_000_000, down6: 1, up: 1, pings: 3 };
        let c = cx(s.port, plan);
        let stop = c.stop.clone();
        let t0 = Instant::now();
        let r = rt().block_on(async {
            tokio::spawn(async move {
                sleep(Duration::from_millis(600)).await;
                stop.store(true, Relaxed);
            });
            run(&c, 1, Mode::Light).await
        });
        assert_eq!(r.unwrap_err(), Stop::User);
        assert!(t0.elapsed() < Duration::from_millis(1500), "stopped within a tick");
    }

    #[test]
    fn a_game_starting_halts_the_run() {
        let s = stand(None, true);
        let plan = Plan { rule: Rule { max: 30.0, ..QUICK }, down1: 10_000_000_000, down6: 1, up: 1, pings: 3 };
        let mut c = cx(s.port, plan);
        let t0 = Instant::now();
        c.halt = Box::new(move || (t0.elapsed() > Duration::from_millis(500)).then_some("a game started"));
        let r = rt().block_on(run(&c, 1, Mode::Light));
        assert_eq!(r.unwrap_err(), Stop::Halt("a game started"));
    }

    #[test]
    fn requests_never_exceed_the_cap() {
        let left = AtomicU64::new(10_000_000);
        let mut sizes = Vec::new();
        loop {
            let n = take(&left, 4, 1_000_000);
            if n == 0 {
                break;
            }
            sizes.push(n);
        }
        assert_eq!(sizes.iter().sum::<u64>(), 10_000_000);
        assert!(sizes.iter().all(|&n| n <= 1_000_000));
    }

    /// A real Light run against Cloudflare (about 150 MB). Never run by the
    /// test suite: `cargo test --no-default-features -- --ignored live_light_run --nocapture`.
    #[test]
    #[ignore]
    fn live_light_run() {
        let conn = crate::netinfo::connection();
        let c = Cx {
            server: Arc::new(super::super::server::Cloudflare::new()),
            plan: Plan::of(Mode::Light),
            stop: Arc::new(AtomicBool::new(false)),
            halt: Box::new(|| None),
            report: Box::new(|_| {}),
            dns_server: conn.dns.first().and_then(|d| d.address.parse().ok()),
            link: conn.link,
        };
        let r = rt().block_on(run(&c, 1, Mode::Light)).unwrap();
        println!("cut short: {:?}", r.cut_short);
        for (name, t) in [("down1", Some(&r.down1)), ("down6", r.down6.as_ref()), ("up", r.up.as_ref())] {
            let Some(t) = t else { continue };
            println!(
                "{name}: {} Mbps, {} bytes counted, adapter {:?} bytes, other {:?} Mbps, {:?}, {}s",
                t.mbps, t.bytes, t.if_bytes, t.other_mbps, t.ended, t.seconds
            );
        }
        println!("idle p50 {} ms, lag down {:?} up {:?}, dns {:?} ms, connect {:?} ms", r.idle.p50, r.lag_down, r.lag_up, r.dns_ms, r.connect_ms);
    }
}
