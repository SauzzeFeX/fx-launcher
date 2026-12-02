//! Cloudflare's test server, behind a small trait for HTTP test servers.
//! (M-Lab, the other server, speaks ndt7 over a WebSocket: see `ndt7`.)
//! Cloudflare's replies carry the visitor's IP
//! address and location in their headers; FX reads only the two it needs
//! (`server-timing` and `colo`, the site code) and never looks at the rest.

use reqwest::header::HeaderMap;

use super::ServerKind;

pub trait Server: Send + Sync {
    fn kind(&self) -> ServerKind;
    /// The host name, for the DNS lookup and connect time.
    fn host(&self) -> &str;
    fn port(&self) -> u16;
    /// A download of `bytes` bytes.
    fn down_url(&self, bytes: u64) -> String;
    /// Where uploads go.
    fn up_url(&self) -> String;
    /// A request for nothing, for ping.
    fn ping_url(&self) -> String {
        self.down_url(0)
    }
    /// The largest request the server accepts.
    fn max_request(&self) -> u64;
    /// Milliseconds the server says it spent on the request.
    fn server_ms(&self, headers: &HeaderMap) -> f64;
    /// The server's site code, a three-letter airport code.
    fn site(&self, headers: &HeaderMap) -> Option<String>;
    /// Which connection answered, to tell when a "warm" connection was
    /// quietly replaced by a new one.
    fn connection_id(&self, headers: &HeaderMap) -> Option<String>;
}

pub struct Cloudflare {
    base: String,
    host: String,
    port: u16,
}

impl Cloudflare {
    pub fn new() -> Self {
        Self::at("https://speed.cloudflare.com", "speed.cloudflare.com", 443)
    }

    /// For tests against a local stand-in.
    pub fn at(base: &str, host: &str, port: u16) -> Self {
        Cloudflare { base: base.trim_end_matches('/').into(), host: host.into(), port }
    }
}

impl Server for Cloudflare {
    fn kind(&self) -> ServerKind {
        ServerKind::Cloudflare
    }
    fn host(&self) -> &str {
        &self.host
    }
    fn port(&self) -> u16 {
        self.port
    }
    fn down_url(&self, bytes: u64) -> String {
        format!("{}/__down?bytes={bytes}", self.base)
    }
    fn up_url(&self) -> String {
        format!("{}/__up", self.base)
    }
    /// 100,000,000 bytes is refused (seen 2026-12-01); stay well under.
    fn max_request(&self) -> u64 {
        50_000_000
    }
    fn server_ms(&self, headers: &HeaderMap) -> f64 {
        server_ms(headers.get_all("server-timing").iter().filter_map(|v| v.to_str().ok()))
    }
    fn site(&self, headers: &HeaderMap) -> Option<String> {
        ["colo", "cf-meta-colo"].iter().find_map(|h| headers.get(*h)?.to_str().ok().and_then(site_code))
    }
    fn connection_id(&self, headers: &HeaderMap) -> Option<String> {
        headers.get_all("server-timing").iter().filter_map(|v| v.to_str().ok()).find_map(connection_id)
    }
}

/// The sum of every `dur=` in the Server-Timing headers. Cloudflare sends
/// `cfSpeedEdge;dur=4, cfSpeedWorker;dur=21` and a `cfL4` entry without a
/// duration; the edge and the worker run one after the other, so both are
/// taken off (checked against warm requests on 2026-12-01: what's left is
/// steady, either one alone isn't).
pub fn server_ms<'a>(values: impl Iterator<Item = &'a str>) -> f64 {
    values
        .flat_map(|v| v.split(','))
        .filter_map(|metric| metric.split(';').find_map(|p| p.trim().strip_prefix("dur=")).and_then(|d| d.trim_matches('"').parse::<f64>().ok()))
        .filter(|d| d.is_finite() && *d >= 0.0)
        .sum()
}

/// Three capital letters, or nothing.
pub fn site_code(v: &str) -> Option<String> {
    let v = v.trim();
    (v.len() == 3 && v.bytes().all(|b| b.is_ascii_uppercase())).then(|| v.to_string())
}

/// `cid=` from the `cfL4` entry: an id for the TCP connection, nothing more.
fn connection_id(v: &str) -> Option<String> {
    let desc = v.split(',').find(|m| m.trim_start().starts_with("cfL4"))?;
    desc.split(['?', '&', '"']).find_map(|p| p.strip_prefix("cid=")).filter(|c| !c.is_empty() && c.len() <= 64).map(str::to_string)
}

/// The server turned FX away: never retried.
pub fn refused(status: u16) -> bool {
    status == 403 || status == 429
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_time_adds_up_every_duration() {
        let a = "cfSpeedEdge;dur=4, cfSpeedWorker;dur=21";
        let b = "cfL4;desc=\"?proto=TCP&rtt=4475&min_rtt=4113&sent=4&cid=dee36e4b29e8c237&ts=44&x=0\"";
        assert_eq!(server_ms([a, b].into_iter()), 25.0);
        assert_eq!(server_ms(["cfRequestDuration;dur=12.5"].into_iter()), 12.5);
        assert_eq!(server_ms(["x;dur=abc, y;dur=-3"].into_iter()), 0.0);
        assert_eq!(server_ms(std::iter::empty()), 0.0);
    }

    #[test]
    fn site_codes_and_connection_ids() {
        assert_eq!(site_code("TST"), Some("TST".into()));
        assert_eq!(site_code(" iad"), None);
        assert_eq!(site_code("LONDON"), None);
        let l4 = "cfL4;desc=\"?proto=TCP&rtt=4475&cid=dee36e4b29e8c237&ts=44&x=0\"";
        assert_eq!(connection_id(l4), Some("dee36e4b29e8c237".into()));
        assert_eq!(connection_id("cfSpeedEdge;dur=4"), None);
    }

    #[test]
    fn only_403_and_429_are_refusals() {
        assert!(refused(403) && refused(429));
        assert!(!refused(200) && !refused(500) && !refused(404));
    }

    #[test]
    fn cloudflare_addresses() {
        let c = Cloudflare::new();
        assert_eq!(c.down_url(1000), "https://speed.cloudflare.com/__down?bytes=1000");
        assert_eq!(c.ping_url(), "https://speed.cloudflare.com/__down?bytes=0");
        assert_eq!(c.up_url(), "https://speed.cloudflare.com/__up");
        let mut h = HeaderMap::new();
        h.append("server-timing", "cfSpeedEdge;dur=3, cfSpeedWorker;dur=24".parse().unwrap());
        h.append("server-timing", "cfL4;desc=\"?cid=abc&x=0\"".parse().unwrap());
        h.insert("colo", "TST".parse().unwrap());
        assert_eq!(c.server_ms(&h), 27.0);
        assert_eq!(c.site(&h), Some("TST".into()));
        assert_eq!(c.connection_id(&h), Some("abc".into()));
    }
}
