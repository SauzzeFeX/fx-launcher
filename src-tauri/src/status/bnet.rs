//! World of Warcraft realm status through Blizzard's Game Data API, with
//! the user's own API key (client credentials).
//!
//! The key: the Client ID is stored as is; the secret is sealed with DPAPI
//! for the current Windows user. The secret never leaves this module except
//! as the Basic-auth header to Blizzard's token server. No type here that
//! holds it derives Debug or Serialize, and errors carry only a kind.
//!
//! The realm search answer isn't documented field by field: every field is
//! optional and anything odd is "unknown", never "up". Unverified until one
//! live answer with a real key has been seen.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;

use super::{dpapi, FetchErr, Level, RealmFav, Row};
use crate::db::Db;

const ID_KEY: &str = "status:bnet:id";
const SECRET_KEY: &str = "status:bnet:secret";

/// (id, label).
pub const REGIONS: &[(&str, &str)] = &[("us", "the Americas"), ("eu", "Europe"), ("kr", "Korea"), ("tw", "Taiwan")];

/// (product code, namespace prefix, label). Codes are Battle.net's, as read
/// from `.flavor.info`.
pub const FLAVORS: &[(&str, &str, &str)] = &[
    ("wow", "dynamic", "Retail"),
    ("wow_classic", "dynamic-classic", "Classic"),
    ("wow_anniversary", "dynamic-classicann", "Classic Anniversary"),
    ("wow_classic_era", "dynamic-classic1x", "Classic Era"),
];

pub fn region_label(r: &str) -> Option<&'static str> {
    REGIONS.iter().find(|(id, _)| *id == r).map(|(_, l)| *l)
}

pub fn flavor_label(f: &str) -> Option<&'static str> {
    FLAVORS.iter().find(|(c, _, _)| *c == f).map(|(_, _, l)| *l)
}

fn namespace(flavor: &str, region: &str) -> Option<String> {
    region_label(region)?;
    FLAVORS.iter().find(|(c, _, _)| *c == flavor).map(|(_, ns, _)| format!("{ns}-{region}"))
}

fn locale(region: &str) -> &'static str {
    match region {
        "eu" => "en_GB",
        "kr" => "ko_KR",
        "tw" => "zh_TW",
        _ => "en_US",
    }
}

// ------------------------------------------------------------------ key --

/// The client secret. Deliberately no Debug, Display, Clone or Serialize.
pub struct Secret(String);

impl Secret {
    pub fn new(s: String) -> Secret {
        Secret(s)
    }
    fn expose(&self) -> &str {
        &self.0
    }
    pub fn plausible(&self) -> bool {
        plausible(&self.0)
    }
}

/// Drops spaces, line breaks and quotes a paste can bring along.
pub fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | '`' | '\u{201C}' | '\u{201D}' | '\u{2018}' | '\u{2019}')).collect()
}

/// Looks like a client ID or secret (letters, digits, - and _).
pub fn plausible(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn client_id(db: &Db) -> Option<String> {
    db.get_setting(ID_KEY).ok().flatten().filter(|s| !s.is_empty())
}

pub fn has_key(db: &Db) -> bool {
    client_id(db).is_some() && db.get_setting(SECRET_KEY).ok().flatten().is_some()
}

pub fn load(db: &Db) -> Option<(String, Secret)> {
    let id = client_id(db)?;
    let sealed = dpapi::from_hex(&db.get_setting(SECRET_KEY).ok().flatten()?)?;
    let plain = String::from_utf8(dpapi::unprotect(&sealed)?).ok()?;
    Some((id, Secret(plain)))
}

pub fn store(db: &Db, id: &str, secret: &Secret) -> Result<(), String> {
    let sealed = dpapi::protect(secret.expose().as_bytes()).ok_or("Windows couldn't protect the secret, so it wasn't saved. Try again.")?;
    db.set_setting(SECRET_KEY, &dpapi::to_hex(&sealed)).map_err(|_| "Couldn't save the key. Try again.".to_string())?;
    db.set_setting(ID_KEY, id).map_err(|_| "Couldn't save the key. Try again.".to_string())?;
    forget_token();
    Ok(())
}

pub fn remove(db: &Db) {
    let _ = db.delete_setting(SECRET_KEY);
    let _ = db.delete_setting(ID_KEY);
    forget_token();
    LISTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

// ---------------------------------------------------------------- token --

struct Token {
    value: String,
    until: Instant,
    id: String,
}

static TOKEN: LazyLock<Mutex<Option<Token>>> = LazyLock::new(|| Mutex::new(None));

fn forget_token() {
    *TOKEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: String,
    #[serde(default)]
    expires_in: Option<u64>,
}

async fn new_token(client: &reqwest::Client, id: &str, secret: &Secret) -> Result<(String, u64), FetchErr> {
    let req = client
        .post("https://oauth.battle.net/token")
        .basic_auth(id, Some(secret.expose()))
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body("grant_type=client_credentials");
    let body = super::fetch(req).await?;
    let t: TokenAnswer = serde_json::from_slice(&body).map_err(|_| FetchErr::Bad)?;
    if t.access_token.is_empty() {
        return Err(FetchErr::Bad);
    }
    Ok((t.access_token, t.expires_in.unwrap_or(3600)))
}

async fn token(client: &reqwest::Client, id: &str, secret: &Secret) -> Result<String, FetchErr> {
    {
        let t = TOKEN.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(t) = t.as_ref().filter(|t| t.id == id && t.until > Instant::now()) {
            return Ok(t.value.clone());
        }
    }
    let (value, secs) = new_token(client, id, secret).await?;
    // Renew a few minutes early.
    let until = Instant::now() + Duration::from_secs(secs.saturating_sub(300).max(60));
    *TOKEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(Token { value: value.clone(), until, id: id.into() });
    Ok(value)
}

// --------------------------------------------------------------- realms --

#[derive(Debug, Clone, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Realm {
    /// Connected-realm id.
    pub id: u64,
    pub name: String,
    pub level: Level,
    /// "Up", "Down" or "Unknown".
    pub status: String,
    pub population: Option<String>,
    pub queue: Option<bool>,
}

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    results: Option<Vec<Hit>>,
}

#[derive(Deserialize)]
struct Hit {
    #[serde(default)]
    data: Option<Data>,
}

#[derive(Deserialize)]
struct Data {
    #[serde(default)]
    id: Option<u64>,
    #[serde(default)]
    status: Option<Typed>,
    #[serde(default)]
    population: Option<Typed>,
    #[serde(default)]
    has_queue: Option<bool>,
    #[serde(default)]
    realms: Option<Vec<RealmData>>,
}

#[derive(Deserialize)]
struct Typed {
    #[serde(rename = "type", default)]
    kind: Option<String>,
    #[serde(default)]
    name: Option<Name>,
}

/// A plain string (one locale asked for) or a map of locales.
#[derive(Deserialize)]
#[serde(untagged)]
enum Name {
    Plain(String),
    Map(HashMap<String, Option<String>>),
}

impl Name {
    fn get(&self, loc: &str) -> Option<String> {
        match self {
            Name::Plain(s) => Some(s.clone()),
            Name::Map(m) => m.get(loc).or_else(|| m.get("en_US")).cloned().flatten().or_else(|| m.values().flatten().next().cloned()),
        }
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    }
}

#[derive(Deserialize)]
struct RealmData {
    #[serde(default)]
    name: Option<Name>,
    #[serde(default)]
    slug: Option<String>,
}

fn title_case(s: &str) -> String {
    let lower = s.replace('_', " ").to_lowercase();
    let mut c = lower.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// Connected realms from a search answer, sorted by name. None when the
/// answer has no result list at all.
pub fn parse_realms(body: &[u8], loc: &str) -> Option<Vec<Realm>> {
    let s: Search = serde_json::from_slice(body).ok()?;
    let mut out: Vec<Realm> = s
        .results?
        .into_iter()
        .filter_map(|h| {
            let d = h.data?;
            let id = d.id?;
            let mut names: Vec<String> =
                d.realms.unwrap_or_default().iter().filter_map(|r| r.name.as_ref().and_then(|n| n.get(loc)).or_else(|| r.slug.clone())).collect();
            names.sort();
            names.dedup();
            let name = if names.is_empty() { format!("Connected realm {id}") } else { names.join(", ") };
            let kind = d.status.as_ref().and_then(|t| t.kind.as_deref()).map(str::to_ascii_uppercase);
            let (level, status) = match kind.as_deref() {
                Some("UP") => (Level::Ok, "Up"),
                Some("DOWN") => (Level::Outage, "Down"),
                _ => (Level::Unknown, "Unknown"),
            };
            let population = d.population.and_then(|p| p.name.and_then(|n| n.get(loc)).or_else(|| p.kind.map(|k| title_case(&k))));
            Some(Realm { id, name, level, status: status.into(), population, queue: d.has_queue })
        })
        .collect();
    out.sort_by_key(|r| r.name.to_lowercase());
    Some(out)
}

async fn search(client: &reqwest::Client, token: &str, region: &str, flavor: &str) -> Result<Vec<Realm>, FetchErr> {
    let ns = namespace(flavor, region).ok_or(FetchErr::Bad)?;
    let loc = locale(region);
    let req = client
        .get(format!("https://{region}.api.blizzard.com/data/wow/search/connected-realm"))
        .query(&[("namespace", ns.as_str()), ("locale", loc), ("_pageSize", "1000"), ("orderby", "id")])
        .bearer_auth(token);
    let body = super::fetch(req).await?;
    parse_realms(&body, loc).ok_or(FetchErr::Bad)
}

pub enum Fail {
    NoKey,
    Fetch(FetchErr),
}

/// Recent lists, so flipping between regions doesn't ask again.
type List = (Instant, i64, Vec<Realm>);
static LISTS: LazyLock<Mutex<HashMap<(String, String), List>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
const LIST_FRESH: Duration = Duration::from_secs(5 * 60);

pub fn cached_list(region: &str, flavor: &str) -> Option<(i64, Vec<Realm>)> {
    let lists = LISTS.lock().unwrap_or_else(|e| e.into_inner());
    lists.get(&(region.to_string(), flavor.to_string())).filter(|(at, _, _)| at.elapsed() < LIST_FRESH).map(|(_, t, r)| (*t, r.clone()))
}

/// The realm list with the stored key. A rejected token is renewed once.
pub async fn realms(client: &reqwest::Client, db: &Db, region: &str, flavor: &str) -> Result<(i64, Vec<Realm>), Fail> {
    if let Some(hit) = cached_list(region, flavor) {
        return Ok(hit);
    }
    let (id, secret) = load(db).ok_or(Fail::NoKey)?;
    let t = token(client, &id, &secret).await.map_err(Fail::Fetch)?;
    let list = match search(client, &t, region, flavor).await {
        Err(FetchErr::Unauthorized) => {
            forget_token();
            let t = token(client, &id, &secret).await.map_err(Fail::Fetch)?;
            search(client, &t, region, flavor).await
        }
        other => other,
    }
    .map_err(Fail::Fetch)?;
    let at = super::now();
    LISTS.lock().unwrap_or_else(|e| e.into_inner()).insert((region.into(), flavor.into()), (Instant::now(), at, list.clone()));
    Ok((at, list))
}

/// Test key: a fresh token and one retail realm list. Ok(count) or a
/// plain sentence saying what went wrong and what to do.
pub async fn test(client: &reqwest::Client, id: &str, secret: &Secret, region: &str) -> Result<usize, String> {
    let label = region_label(region).ok_or("Pick a region first.")?;
    let (t, _) = new_token(client, id, secret).await.map_err(|e| match e {
        // A malformed request is also how a wrong key can come back.
        FetchErr::Unauthorized | FetchErr::NotFound | FetchErr::Bad => {
            "Blizzard didn't accept this Client ID and secret. Copy both again from the portal, or make a new secret there.".to_string()
        }
        other => sentence(other, label),
    })?;
    let list = search(client, &t, region, "wow").await.map_err(|e| sentence(e, label))?;
    if list.is_empty() {
        return Err(format!("The key works, but {label} returned no realms. Try another region."));
    }
    Ok(list.len())
}

/// One sentence per failure, for Test key and the realm list.
pub fn sentence(e: FetchErr, region: &str) -> String {
    match e {
        FetchErr::Offline => "Couldn't reach Blizzard. Check your internet connection, then try again.".into(),
        FetchErr::Unauthorized => "Blizzard didn't accept this Client ID and secret. Copy both again from the portal, or make a new secret there.".into(),
        FetchErr::Refused { .. } => "Blizzard said no, or is limiting requests right now. Wait a few minutes, then try again.".into(),
        FetchErr::Server => "Blizzard's service is having problems. Try again later.".into(),
        FetchErr::NotFound => format!("Blizzard has no realm list for this game in {region}. Try another region."),
        FetchErr::Bad => "Blizzard sent an answer FX couldn't read. Try again later.".into(),
    }
}

pub fn realm_title(f: &RealmFav) -> String {
    format!("{} ({}, {})", f.name, f.region.to_uppercase(), flavor_label(&f.flavor).unwrap_or(&f.flavor))
}

/// Rows for starred realms from one list.
pub fn realm_rows(favs: &[&RealmFav], list: &[Realm]) -> Vec<Row> {
    favs.iter()
        .map(|f| {
            let base = Row {
                key: f.key(),
                title: realm_title(f),
                source: "Blizzard's realm list (your key)".into(),
                ..Row::default()
            };
            match list.iter().find(|r| r.id == f.id) {
                Some(r) => {
                    let mut notes = Vec::new();
                    if let Some(p) = &r.population {
                        notes.push(format!("Population: {p}"));
                    }
                    if r.queue == Some(true) {
                        notes.push("Login queue".into());
                    }
                    let summary = match r.level {
                        Level::Ok => "Realm is up.",
                        Level::Outage => "Realm is down.",
                        _ => "Blizzard didn't say whether this realm is up.",
                    };
                    Row { level: r.level, summary: summary.into(), notes, ..base }
                }
                None => Row { summary: "This realm isn't in Blizzard's list any more.".into(), ..base },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Invented answer in the documented search shape: names as a plain
    // string, as a locale map, and missing; one realm with no status.
    const ANSWER: &str = r#"{"page":1,"pageSize":4,"maxPageSize":1000,"pageCount":1,"results":[
        {"key":{"href":"https://example.invalid/1"},"data":{"id":11,"has_queue":false,
            "status":{"type":"UP","name":"Up"},"population":{"type":"HIGH","name":"High"},
            "realms":[{"id":1,"name":"Silverbrook","slug":"silverbrook"},{"id":2,"name":"Amberfall","slug":"amberfall"}]}},
        {"key":{"href":"https://example.invalid/2"},"data":{"id":22,"has_queue":true,
            "status":{"type":"DOWN","name":{"en_US":"Down","de_DE":"Offline"}},"population":{"type":"FULL"},
            "realms":[{"id":3,"name":{"en_US":"Mistvale","de_DE":"Nebeltal"},"slug":"mistvale"}]}},
        {"data":{"id":33,"realms":[{"id":4,"slug":"quietmoor"}]}},
        {"data":{"realms":[]}}
    ]}"#;

    #[test]
    fn parses_search_answer() {
        let r = parse_realms(ANSWER.as_bytes(), "en_US").unwrap();
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].name, "Amberfall, Silverbrook");
        assert_eq!((r[0].level, r[0].population.as_deref()), (Level::Ok, Some("High")));
        assert_eq!(r[1].name, "Mistvale");
        assert_eq!((r[1].level, r[1].queue), (Level::Outage, Some(true)));
        assert_eq!(r[1].population.as_deref(), Some("Full"));
        assert_eq!((r[2].name.as_str(), r[2].level), ("quietmoor", Level::Unknown));
    }

    #[test]
    fn odd_answers_never_mean_up() {
        assert!(parse_realms(b"{}", "en_US").is_none());
        assert!(parse_realms(b"", "en_US").is_none());
        assert_eq!(parse_realms(br#"{"results":[]}"#, "en_US").unwrap().len(), 0);
        let odd = br#"{"results":[{"data":{"id":5,"status":{"type":"MAYBE"}}}]}"#;
        assert_eq!(parse_realms(odd, "en_US").unwrap()[0].level, Level::Unknown);
    }

    #[test]
    fn cleans_pastes() {
        assert_eq!(clean("  \"abc123\"\r\n"), "abc123");
        assert_eq!(clean("\u{201C}ab c\u{201D}"), "abc");
        assert!(plausible("aB3-_x"));
        assert!(!plausible("a:b"));
        assert!(!plausible(""));
    }

    #[test]
    fn namespaces() {
        assert_eq!(namespace("wow", "eu").as_deref(), Some("dynamic-eu"));
        assert_eq!(namespace("wow_classic_era", "us").as_deref(), Some("dynamic-classic1x-us"));
        assert_eq!(namespace("wow_anniversary", "kr").as_deref(), Some("dynamic-classicann-kr"));
        assert_eq!(namespace("wow_classic", "tw").as_deref(), Some("dynamic-classic-tw"));
        assert_eq!(namespace("wow_beta", "us"), None);
        assert_eq!(namespace("wow", "cn"), None);
    }

    #[test]
    fn starred_rows() {
        let list = parse_realms(ANSWER.as_bytes(), "en_US").unwrap();
        let a = RealmFav { region: "us".into(), flavor: "wow".into(), id: 22, name: "Mistvale".into() };
        let b = RealmFav { region: "us".into(), flavor: "wow".into(), id: 99, name: "Gone".into() };
        let rows = realm_rows(&[&a, &b], &list);
        assert_eq!(rows[0].level, Level::Outage);
        assert_eq!(rows[0].notes, vec!["Population: Full".to_string(), "Login queue".to_string()]);
        assert_eq!(rows[1].level, Level::Unknown);
    }
}
