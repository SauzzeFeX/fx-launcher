//! Game server status.
//!
//! Reads public status sources for games in the library and shows them on
//! the Servers tab and as a small dot on library cards. Every source here
//! was checked against one live answer before it was added:
//!
//! * Atlassian Statuspage summaries (Epic Games, Discord).
//! * Riot's status feed for League of Legends and VALORANT (undocumented,
//!   shown as "unofficial").
//! * EVE Online's public server API.
//! * Valve's relay list, pinged from this PC (CS2 and Dota 2 only).
//! * World of Warcraft realms through Blizzard's API, with the user's own key.
//!
//! Nothing runs until the user turns checks on. Anything that can't be read
//! is "unknown", never "working".

mod bnet;
pub mod cmds;
mod dpapi;
mod eve;
mod mapping;
mod poll;
mod riot;
mod statuspage;
mod valve;

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Serialize};

pub use poll::spawn;

use crate::db::Db;

// ---------------------------------------------------------------- types --

/// How a service is doing. `Unknown` is never shown as working.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Ok,
    /// Something is posted but nothing is broken (planned work, small notes).
    Notice,
    Maintenance,
    Degraded,
    Outage,
    Unknown,
}

impl Level {
    /// Severity for comparing two known states; `None` for Unknown.
    pub fn bucket(self) -> Option<u8> {
        match self {
            Level::Ok | Level::Notice => Some(0),
            Level::Maintenance => Some(1),
            Level::Degraded => Some(2),
            Level::Outage => Some(3),
            Level::Unknown => None,
        }
    }

    fn rank(self) -> u8 {
        match self {
            Level::Ok => 0,
            Level::Notice => 1,
            Level::Maintenance => 2,
            Level::Degraded => 3,
            Level::Outage => 4,
            Level::Unknown => 0,
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Level::Ok => "working",
            Level::Notice => "working, with a notice",
            Level::Maintenance => "under maintenance",
            Level::Degraded => "having problems",
            Level::Outage => "down",
            Level::Unknown => "unknown",
        }
    }
}

/// The worst known level; Unknown only when nothing is known.
pub fn worst(levels: impl IntoIterator<Item = Level>) -> Level {
    levels.into_iter().filter(|l| *l != Level::Unknown).max_by_key(|l| l.rank()).unwrap_or(Level::Unknown)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub name: String,
    pub level: Level,
}

/// One thing with a status: a game's servers, a realm, a relay network.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Row {
    pub key: String,
    pub title: String,
    pub level: Level,
    /// One plain sentence.
    pub summary: String,
    pub parts: Vec<Part>,
    /// Posted messages (incident and maintenance titles).
    pub notes: Vec<String>,
    /// Who says so.
    pub source: String,
    /// The source is not an official, documented status service.
    pub unofficial: bool,
    /// Measured from this PC rather than reported by the game's company.
    pub from_pc: bool,
    /// Public page to read more.
    pub link: Option<String>,
    /// When this state was read (unix seconds); None = never.
    pub checked_at: Option<i64>,
    /// Why the latest check failed. The row keeps the last-known state.
    pub error: Option<String>,
}

impl Default for Row {
    fn default() -> Self {
        Row {
            key: String::new(),
            title: String::new(),
            level: Level::Unknown,
            summary: String::new(),
            parts: Vec::new(),
            notes: Vec::new(),
            source: String::new(),
            unofficial: false,
            from_pc: false,
            link: None,
            checked_at: None,
            error: None,
        }
    }
}

/// Plain sentence for a level and the parts that aren't fine.
pub fn summary_for(level: Level, parts: &[Part]) -> String {
    let bad: Vec<&str> = parts.iter().filter(|p| p.level.bucket().is_some_and(|b| b > 0)).map(|p| p.name.as_str()).collect();
    let list = if bad.is_empty() { String::new() } else { format!(": {}", bad.join(", ")) };
    match level {
        Level::Ok | Level::Notice => "All working.".into(),
        Level::Maintenance => format!("Maintenance{list}."),
        Level::Degraded => format!("Some problems{list}."),
        Level::Outage => format!("Down{list}."),
        Level::Unknown => "Status unknown.".into(),
    }
}

// ------------------------------------------------------------- fetching --

/// Why a fetch failed. Never carries the request or the server's words, so
/// nothing secret can reach a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchErr {
    Offline,
    Unauthorized,
    /// 403 or 429: asked to slow down or refused.
    Refused { retry_after: Option<u64> },
    NotFound,
    Server,
    /// Anything else, including an answer FX couldn't read.
    Bad,
}

impl FetchErr {
    pub fn text(self, who: &str) -> String {
        match self {
            FetchErr::Offline => format!("Couldn't reach {who}. Check your internet connection."),
            FetchErr::Unauthorized => format!("{who} didn't accept the request."),
            FetchErr::Refused { .. } => format!("{who} asked FX to slow down. FX waits before asking again."),
            FetchErr::NotFound => format!("{who} no longer answers at this address."),
            FetchErr::Server => format!("{who} is having problems answering."),
            FetchErr::Bad => format!("{who} sent an answer FX couldn't read."),
        }
    }
}

pub const MAX_BODY: usize = 4 << 20;

pub fn http() -> Option<reqwest::Client> {
    reqwest::Client::builder().timeout(std::time::Duration::from_secs(10)).user_agent("FXLauncher").build().ok()
}

/// Sends a request and reads a capped body. Errors are reduced to a kind:
/// reqwest's own error text (which can include the URL) is never kept.
pub async fn fetch(req: reqwest::RequestBuilder) -> Result<Vec<u8>, FetchErr> {
    let resp = req.send().await.map_err(|_| FetchErr::Offline)?;
    let status = resp.status().as_u16();
    match status {
        200..=299 => {}
        401 => return Err(FetchErr::Unauthorized),
        403 | 429 => {
            let retry_after = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse().ok());
            return Err(FetchErr::Refused { retry_after });
        }
        404 => return Err(FetchErr::NotFound),
        500..=599 => return Err(FetchErr::Server),
        _ => return Err(FetchErr::Bad),
    }
    crate::artwork::read_capped(resp, MAX_BODY).await.map_err(|_| FetchErr::Bad)
}

/// A status source that is one public GET returning JSON.
pub trait Provider: Send + Sync {
    /// Stable id, also used for backing off.
    fn id(&self) -> String;
    /// Who the user is told this comes from.
    fn who(&self) -> &'static str;
    fn url(&self) -> String;
    /// Keys of the rows this source answers for (marked when it fails).
    fn keys(&self) -> Vec<String>;
    /// Rows from a body; None when the body isn't the expected shape.
    fn parse(&self, body: &[u8], now: i64) -> Option<Vec<Row>>;
}

pub async fn run_provider(client: &reqwest::Client, p: &dyn Provider, now: i64) -> Result<Vec<Row>, FetchErr> {
    let body = fetch(client.get(p.url())).await?;
    p.parse(&body, now).ok_or(FetchErr::Bad)
}

// ----------------------------------------------------------- time utils --

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Unix seconds from an RFC 3339 time ("2026-11-20T22:24:45.41+00:00").
pub fn parse_time(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b' ') {
        return None;
    }
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?, n(17..19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || se > 60 {
        return None;
    }
    // Days from civil date (Howard Hinnant's algorithm).
    let yy = if mo <= 2 { y - 1 } else { y };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let mut t = days * 86_400 + h * 3600 + mi * 60 + se;
    // Offset: Z, +hh:mm or -hh:mm after optional fractions.
    let rest = &s[19..];
    let rest = rest.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    if let Some(sign) = rest.chars().next().filter(|c| *c == '+' || *c == '-') {
        let oh: i64 = rest.get(1..3)?.parse().ok()?;
        let om: i64 = rest.get(4..6).and_then(|v| v.parse().ok()).unwrap_or(0);
        let off = oh * 3600 + om * 60;
        t -= if sign == '+' { off } else { -off };
    }
    Some(t)
}

// --------------------------------------------------------------- config --

const CONFIG_KEY: &str = "status:config";
const CACHE_KEY: &str = "status:cache";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    /// Background checks on. Off by default.
    pub enabled: bool,
    /// Region picked by the user, per Riot game ("lol" / "val").
    pub regions: HashMap<String, String>,
    /// Region for WoW realm lists ("us", "eu", "kr", "tw").
    pub wow_region: Option<String>,
    /// Starred realms.
    pub realms: Vec<RealmFav>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RealmFav {
    pub region: String,
    pub flavor: String,
    pub id: u64,
    pub name: String,
}

impl RealmFav {
    pub fn key(&self) -> String {
        realm_key(&self.region, &self.flavor, self.id)
    }
}

pub fn realm_key(region: &str, flavor: &str, id: u64) -> String {
    format!("realm:{region}:{flavor}:{id}")
}

pub fn load_config(db: &Db) -> Config {
    db.get_setting(CONFIG_KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save_config(db: &Db, cfg: &Config) {
    if let Ok(s) = serde_json::to_string(cfg) {
        let _ = db.set_setting(CONFIG_KEY, &s);
    }
}

// ---------------------------------------------------------------- cache --

/// Last-known rows by key, kept across restarts.
static CACHE: LazyLock<Mutex<Option<HashMap<String, Row>>>> = LazyLock::new(|| Mutex::new(None));

/// Runs `f` on the cache, loading it from the database the first time.
pub fn with_cache<T>(db: &Db, f: impl FnOnce(&mut HashMap<String, Row>) -> T) -> T {
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = guard.get_or_insert_with(|| db.get_setting(CACHE_KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default());
    f(cache)
}

pub fn save_cache(db: &Db) {
    let s = with_cache(db, |c| serde_json::to_string(c).ok());
    if let Some(s) = s {
        let _ = db.set_setting(CACHE_KEY, &s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_times() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("2026-12-01T00:00:00Z"), Some(1_796_083_200));
        assert_eq!(parse_time("2026-12-01T01:30:00.123+01:30"), Some(1_796_083_200));
        assert_eq!(parse_time("2026-12-01T00:00:00-01:00"), Some(1_796_083_200 + 3600));
        assert_eq!(parse_time("not a time"), None);
    }

    #[test]
    fn worst_ignores_unknown() {
        assert_eq!(worst([Level::Ok, Level::Unknown, Level::Degraded]), Level::Degraded);
        assert_eq!(worst([Level::Unknown]), Level::Unknown);
        assert_eq!(worst([]), Level::Unknown);
        assert_eq!(Level::Unknown.bucket(), None);
    }
}
