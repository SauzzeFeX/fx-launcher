//! The second test server: M-Lab's ndt7 test. One connection each way over
//! a WebSocket, about 10 seconds each, and M-Lab's server ends each part.
//! During the download the server sends its own TCP readings (round trip
//! now, and the lowest seen) as text messages: those stand in for ping, so
//! no extra requests go out.
//!
//! M-Lab publishes every test's IP address, date and time (CC0, kept
//! indefinitely). FX runs it only after the user agreed to that, and only
//! when they press Start. Nothing extra is sent. The addresses the locate
//! service hands out carry access tokens: they're never logged or stored.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::error::ProtocolError;
use tokio_tungstenite::tungstenite::handshake::{client::generate_key, derive_accept_key};
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Bytes, Error as WsError, Message};
use tokio_tungstenite::WebSocketStream;

use super::run::{noise, Dir, Refusal, Req, Stop, BROKE, NO_NET};
use super::server::site_code;
use super::ServerKind;

pub const LOCATE: &str = "https://locate.measurementlab.net/v2/nearest/ndt/ndt7";
const PROTOCOL: &str = "net.measurementlab.ndt.v7";
/// M-Lab asks for a meaningful, versioned User-Agent.
pub const UA: &str = concat!("FXLauncher/", env!("CARGO_PKG_VERSION"), " fx-ndt7/1");
/// As ndt7-client-go: 7 s for the WebSocket handshake.
const HANDSHAKE: Duration = Duration::from_secs(7);
/// The client sends for this long; M-Lab's server stops the upload soon after.
const UP_FOR: Duration = Duration::from_secs(10);
/// Upload messages start at 8 KB and double while they're at most 1/16 of
/// what's been sent, up to 1 MB (ndt7's rule, and ndt7-client-go's top size).
const MIN_MSG: usize = 1 << 13;
const MAX_MSG: usize = 1 << 20;
/// The server may send messages up to 16 MB (2^24 bytes).
const MAX_IN: usize = 1 << 24;

pub const BUSY: &str = "M-Lab has no free test server right now. Nothing was saved. Try again later, or use Cloudflare.";
pub const NO_SERVER: &str = "FX couldn't get a test server from M-Lab. Nothing was saved. Try again in a few minutes.";
pub const DOWN: &str = "M-Lab's nearby test servers didn't answer. Nothing was saved. Try again in a few minutes.";

/// Where to ask for M-Lab's nearest servers.
pub struct Locate {
    pub url: String,
    /// Allows `ws://` test addresses. Only for tests against 127.0.0.1.
    pub plain: bool,
}

impl Locate {
    pub fn mlab() -> Locate {
        Locate { url: LOCATE.into(), plain: false }
    }
}

#[derive(Deserialize)]
struct Reply {
    // M-Lab's docs spell it both ways.
    #[serde(default, alias = "result")]
    results: Vec<Found>,
}

#[derive(Deserialize)]
struct Found {
    #[serde(default)]
    machine: String,
    #[serde(default)]
    urls: HashMap<String, String>,
}

/// One server the locate service offered. Debug shows the site only: the
/// addresses carry access tokens.
pub struct Target {
    pub site: Option<String>,
    pub host: String,
    pub port: u16,
    pub down: String,
    pub up: String,
}

impl std::fmt::Debug for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Target").field("site", &self.site).finish_non_exhaustive()
    }
}

/// `wss://` to `https://` for reqwest, query (the token) kept whole.
fn http_url(ws: &str, plain: bool) -> Option<String> {
    if let Some(rest) = ws.strip_prefix("wss://") {
        return Some(format!("https://{rest}"));
    }
    ws.strip_prefix("ws://").filter(|_| plain).map(|rest| format!("http://{rest}"))
}

/// The site code in a machine name: `mlab1-lga05.mlab-oti.measurement-lab.org` is LGA.
pub fn site_of(machine: &str) -> Option<String> {
    let first = machine.split('.').next()?;
    first.split('-').find_map(|p| {
        let b = p.as_bytes();
        (b.len() == 5 && b[..3].iter().all(u8::is_ascii_lowercase) && b[3..].iter().all(u8::is_ascii_digit)).then(|| site_code(&p[..3].to_ascii_uppercase()))?
    })
}

pub fn targets(body: &str, plain: bool) -> Vec<Target> {
    let Ok(reply) = serde_json::from_str::<Reply>(body) else { return Vec::new() };
    reply
        .results
        .into_iter()
        .filter_map(|f| {
            let down = http_url(f.urls.get("wss:///ndt/v7/download")?, plain)?;
            let up = http_url(f.urls.get("wss:///ndt/v7/upload")?, plain)?;
            let u = reqwest::Url::parse(&down).ok()?;
            Some(Target { site: site_of(&f.machine), host: u.host_str()?.to_string(), port: u.port_or_known_default()?, down, up })
        })
        .collect()
}

/// Asks M-Lab for its nearest servers, best first.
pub async fn locate(l: &Locate) -> Result<Vec<Target>, Stop> {
    let c = reqwest::Client::builder()
        .user_agent(UA)
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| Stop::Failed(NO_NET))?;
    let resp = c.get(&l.url).send().await.map_err(|e| Stop::Failed(if e.is_connect() || e.is_timeout() { NO_NET } else { NO_SERVER }))?;
    // 403 or 429 (M-Lab's daily limit): a refusal, never retried.
    if let Some(r) = Refusal::of(resp.status(), resp.headers(), Req::Locate, ServerKind::Mlab) {
        return Err(Stop::Refused(r));
    }
    match resp.status().as_u16() {
        200 => {}
        // No free server right now.
        204 => return Err(Stop::Failed(BUSY)),
        _ => return Err(Stop::Failed(NO_SERVER)),
    }
    let body = resp.text().await.map_err(|_| Stop::Failed(NO_SERVER))?;
    let found = targets(&body, l.plain);
    if found.is_empty() {
        Err(Stop::Failed(NO_SERVER))
    } else {
        Ok(found)
    }
}

/// The WebSocket's connection, counting bytes read (download) or written
/// (upload) as they pass, so the count moves while a big message arrives.
pub struct Counted {
    io: reqwest::Upgraded,
    lane: Arc<AtomicU64>,
    dir: Dir,
}

impl AsyncRead for Counted {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let r = Pin::new(&mut self.io).poll_read(cx, buf);
        if self.dir == Dir::Down {
            self.lane.fetch_add((buf.filled().len() - before) as u64, Relaxed);
        }
        r
    }
}

impl AsyncWrite for Counted {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, data: &[u8]) -> Poll<std::io::Result<usize>> {
        let r = Pin::new(&mut self.io).poll_write(cx, data);
        if let (Poll::Ready(Ok(n)), Dir::Up) = (&r, self.dir) {
            self.lane.fetch_add(*n as u64, Relaxed);
        }
        r
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

pub type Ws = WebSocketStream<Counted>;

fn fail<E>(_: E) -> Stop {
    Stop::Failed(DOWN)
}

/// Opens the test's WebSocket. A 403 or 429 is a refusal; anything else
/// that goes wrong is `DOWN`.
pub async fn open(url: &str, lane: Arc<AtomicU64>, dir: Dir) -> Result<Ws, Stop> {
    let c = reqwest::Client::builder()
        .user_agent(UA)
        .http1_only()
        .tcp_nodelay(true)
        .connect_timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| Stop::Failed(NO_NET))?;
    let key = generate_key();
    let send = c
        .get(url)
        .header(reqwest::header::CONNECTION, "Upgrade")
        .header(reqwest::header::UPGRADE, "websocket")
        .header(reqwest::header::SEC_WEBSOCKET_VERSION, "13")
        .header(reqwest::header::SEC_WEBSOCKET_KEY, &key)
        .header(reqwest::header::SEC_WEBSOCKET_PROTOCOL, PROTOCOL)
        .send();
    let resp = timeout(HANDSHAKE, send).await.map_err(fail)?.map_err(fail)?;
    let on = if dir == Dir::Down { Req::Download } else { Req::Upload };
    if let Some(r) = Refusal::of(resp.status(), resp.headers(), on, ServerKind::Mlab) {
        return Err(Stop::Refused(r));
    }
    let h = resp.headers();
    let header = |n: reqwest::header::HeaderName| h.get(n).and_then(|v| v.to_str().ok()).map(str::trim).unwrap_or("").to_string();
    let accepted = header(reqwest::header::SEC_WEBSOCKET_ACCEPT) == derive_accept_key(key.as_bytes());
    if resp.status() != reqwest::StatusCode::SWITCHING_PROTOCOLS || !accepted || header(reqwest::header::SEC_WEBSOCKET_PROTOCOL) != PROTOCOL {
        return Err(Stop::Failed(DOWN));
    }
    let io = timeout(HANDSHAKE, resp.upgrade()).await.map_err(fail)?.map_err(fail)?;
    let config = WebSocketConfig::default().max_message_size(Some(MAX_IN)).max_frame_size(Some(MAX_IN));
    Ok(WebSocketStream::from_raw_socket(Counted { io, lane, dir }, Role::Client, Some(config)).await)
}

/// The server's TCP readings during the download.
#[derive(Default)]
pub struct Readings {
    /// Round trips with the time they came in, ms.
    rtt: Mutex<Vec<(Instant, f64)>>,
    /// The lowest round trip the server saw, ms.
    min: Mutex<Option<f64>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

#[derive(Deserialize)]
struct Measurement {
    #[serde(rename = "TCPInfo")]
    tcp: Option<TcpInfo>,
}

/// Microseconds. Only these two are read; the rest of the message (the
/// connection's addresses among it) is never looked at.
#[derive(Deserialize)]
struct TcpInfo {
    #[serde(rename = "RTT")]
    rtt: Option<u64>,
    #[serde(rename = "MinRTT")]
    min_rtt: Option<u64>,
}

/// (round trip, lowest round trip) in ms from one measurement message.
pub fn reading(text: &str) -> (Option<f64>, Option<f64>) {
    let ms = |us: Option<u64>| us.filter(|&v| v > 0).map(|v| v as f64 / 1000.0);
    match serde_json::from_str::<Measurement>(text) {
        Ok(Measurement { tcp: Some(t) }) => (ms(t.rtt), ms(t.min_rtt)),
        _ => (None, None),
    }
}

impl Readings {
    fn note(&self, text: &str) {
        let (rtt, min) = reading(text);
        if let Some(r) = rtt {
            lock(&self.rtt).push((Instant::now(), r));
        }
        if let Some(m) = min {
            let mut cur = lock(&self.min);
            *cur = Some(cur.map_or(m, |c: f64| c.min(m)));
        }
    }

    /// Round trips that came in at or after `from`.
    pub fn since(&self, from: Instant) -> Vec<f64> {
        lock(&self.rtt).iter().filter(|(at, _)| *at >= from).map(|(_, r)| *r).collect()
    }

    pub fn min(&self) -> Option<f64> {
        *lock(&self.min)
    }
}

/// M-Lab's server ends each part after about 10 s, and may drop the
/// connection as it does. A dropped connection after this long is that end.
const NEAR_END: Duration = Duration::from_secs(9);

/// The server closed, or the connection ended after it said it was done, or
/// dropped at the part's end (`since`: when the part started).
fn ended(e: &WsError, since: Instant) -> bool {
    matches!(e, WsError::ConnectionClosed | WsError::AlreadyClosed | WsError::Protocol(ProtocolError::ResetWithoutClosingHandshake))
        || (matches!(e, WsError::Io(_)) && since.elapsed() >= NEAR_END)
}

/// Reads until the server ends the download, or `cap` bytes came in.
/// Pings are answered as the messages are read.
pub async fn download(mut ws: Ws, lane: Arc<AtomicU64>, cap: u64, seen: Arc<Readings>) -> Result<(), Stop> {
    let t0 = Instant::now();
    while let Some(m) = ws.next().await {
        match m {
            Ok(Message::Text(t)) => seen.note(t.as_str()),
            Ok(Message::Close(_)) => break,
            Ok(_) => {}
            Err(e) if ended(&e, t0) => break,
            Err(_) => return Err(Stop::Failed(BROKE)),
        }
        if lane.load(Relaxed) >= cap {
            let _ = timeout(Duration::from_secs(1), ws.close(None)).await;
            break;
        }
    }
    Ok(())
}

/// Sends for 10 s, until `cap` bytes went out, or until the server ends
/// the upload. Reads at the same time, so pings are answered.
pub async fn upload(ws: Ws, lane: Arc<AtomicU64>, cap: u64) -> Result<(), Stop> {
    let (mut tx, mut rx) = ws.split();
    let t0 = Instant::now();
    let send = async {
        let mut size = MIN_MSG;
        while t0.elapsed() < UP_FOR && lane.load(Relaxed) < cap {
            match tx.send(Message::Binary(Bytes::from_static(&noise()[..size]))).await {
                Ok(()) => {}
                Err(e) if ended(&e, t0) => return Ok(()),
                Err(_) => return Err(Stop::Failed(BROKE)),
            }
            if size < MAX_MSG && size as u64 <= lane.load(Relaxed) / 16 {
                size *= 2;
            }
        }
        let _ = timeout(Duration::from_secs(1), tx.close()).await;
        Ok(())
    };
    let read = async {
        while let Some(m) = rx.next().await {
            match m {
                Ok(Message::Close(_)) => break,
                Ok(_) => {}
                Err(e) if ended(&e, t0) => break,
                Err(_) => return Err(Stop::Failed(BROKE)),
            }
        }
        Ok(())
    };
    tokio::select! {
        r = send => r,
        r = read => r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locate_answers_become_targets() {
        let body = r#"{"results":[
            {"machine":"mlab1-tst01.mlab-oti.example.org","location":{"city":"Testville"},
             "urls":{"wss:///ndt/v7/download":"wss://ndt-tst01.example.org/ndt/v7/download?access_token=abc.def",
                     "wss:///ndt/v7/upload":"wss://ndt-tst01.example.org/ndt/v7/upload?access_token=ghi",
                     "ws:///ndt/v7/download":"ws://ndt-tst01.example.org/ndt/v7/download?access_token=x"}},
            {"machine":"broken","urls":{}}
        ]}"#;
        let t = targets(body, false);
        assert_eq!(t.len(), 1, "a server without both test addresses is left out");
        assert_eq!(t[0].down, "https://ndt-tst01.example.org/ndt/v7/download?access_token=abc.def");
        assert_eq!(t[0].up, "https://ndt-tst01.example.org/ndt/v7/upload?access_token=ghi");
        assert_eq!((t[0].host.as_str(), t[0].port, t[0].site.as_deref()), ("ndt-tst01.example.org", 443, Some("TST")));
        assert!(!format!("{:?}", t[0]).contains("access_token"), "Debug never shows the tokens");
        // The other spelling of the key.
        assert_eq!(targets(&body.replace("\"results\"", "\"result\""), false).len(), 1);
        assert!(targets("not json", false).is_empty());
    }

    #[test]
    fn plain_websockets_only_in_tests() {
        let body = r#"{"results":[{"machine":"mlab1-tst01","urls":{
            "wss:///ndt/v7/download":"ws://127.0.0.1:9/ndt/v7/download?access_token=t",
            "wss:///ndt/v7/upload":"ws://127.0.0.1:9/ndt/v7/upload?access_token=t"}}]}"#;
        assert!(targets(body, false).is_empty());
        assert_eq!(targets(body, true)[0].down, "http://127.0.0.1:9/ndt/v7/download?access_token=t");
    }

    #[test]
    fn site_codes_from_machine_names() {
        assert_eq!(site_of("mlab1-lga05.mlab-oti.measurement-lab.org").as_deref(), Some("LGA"));
        assert_eq!(site_of("ndt-mlab3-ams08.mlab-oti.measurement-lab.org").as_deref(), Some("AMS"));
        assert_eq!(site_of("mlab1-lga5.example"), None);
        assert_eq!(site_of(""), None);
    }

    #[test]
    fn measurements_give_round_trips_in_ms() {
        let m = r#"{"ConnectionInfo":{"Client":"192.0.2.1:5000"},"TCPInfo":{"RTT":12500,"MinRTT":9000,"BytesReceived":1}}"#;
        assert_eq!(reading(m), (Some(12.5), Some(9.0)));
        assert_eq!(reading(r#"{"AppInfo":{"NumBytes":5}}"#), (None, None));
        assert_eq!(reading(r#"{"TCPInfo":{"RTT":0}}"#), (None, None));
        let r = Readings::default();
        r.note(r#"{"TCPInfo":{"RTT":20000,"MinRTT":8000}}"#);
        r.note(r#"{"TCPInfo":{"RTT":30000,"MinRTT":9000}}"#);
        assert_eq!((r.since(Instant::now() - Duration::from_secs(5)), r.min()), (vec![20.0, 30.0], Some(8.0)));
    }
}
