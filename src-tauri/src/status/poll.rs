//! Background checks: every 5 minutes while the Servers tab is open, every
//! 15 minutes otherwise, only when turned on, never while a game that needs
//! Strict mode runs. Sources that answer 403 or 429 are left alone for a
//! while. Results are kept with the time they were read.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::mapping::{self, Link};
use super::riot::{Game, Riot};
use super::{bnet, eve, statuspage, valve, Config, FetchErr, Provider, RealmFav, Row};
use crate::compat::{self, Policy};
use crate::AppState;

static WATCHING: AtomicBool = AtomicBool::new(false);
static POKE: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<Option<Instant>> = Mutex::new(None);
static POLLING: Mutex<()> = Mutex::new(());
/// Running item ids last assessed, and whether any needs Strict mode.
static STRICT: LazyLock<Mutex<(Vec<i64>, bool)>> = LazyLock::new(|| Mutex::new((Vec::new(), false)));
/// Source id -> (leave alone until, strikes).
static BACKOFF: LazyLock<Mutex<HashMap<String, (Instant, u32)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

const OPEN_EVERY: Duration = Duration::from_secs(5 * 60);
const CLOSED_EVERY: Duration = Duration::from_secs(15 * 60);

pub fn set_watching(on: bool) {
    WATCHING.store(on, Ordering::Relaxed);
}

/// Check on the next tick (turned on, region picked, realm starred).
pub fn poke() {
    POKE.store(true, Ordering::Relaxed);
}

pub fn paused() -> bool {
    PAUSED.load(Ordering::Relaxed)
}

pub fn spawn(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(15));
        loop {
            tick(&app);
            std::thread::sleep(Duration::from_secs(5));
        }
    });
}

fn emit_update(app: &AppHandle) {
    let st = app.state::<AppState>();
    let _ = app.emit("status-update", super::cmds::overview(&st.db));
}

fn tick(app: &AppHandle) {
    let st = app.state::<AppState>();
    let cfg = super::load_config(&st.db);
    if !cfg.enabled {
        POKE.store(false, Ordering::Relaxed);
        if PAUSED.swap(false, Ordering::Relaxed) {
            emit_update(app);
        }
        return;
    }
    let strict = strict_running(&st);
    if PAUSED.swap(strict, Ordering::Relaxed) != strict {
        emit_update(app);
    }
    if strict {
        return;
    }
    let every = if WATCHING.load(Ordering::Relaxed) { OPEN_EVERY } else { CLOSED_EVERY };
    let stale = LAST.lock().unwrap_or_else(|e| e.into_inner()).is_none_or(|t| t.elapsed() >= every);
    if POKE.swap(false, Ordering::Relaxed) || stale {
        poll_once(app, &cfg);
    }
}

/// A game FX started needs Strict mode (or can't be checked). Assessed
/// again only when the running set changes.
fn strict_running(st: &AppState) -> bool {
    let mut ids: Vec<i64> = match st.running.lock() {
        Ok(r) => r.iter().copied().collect(),
        Err(_) => return true,
    };
    if ids.is_empty() {
        return false;
    }
    ids.sort_unstable();
    let mut seen = STRICT.lock().unwrap_or_else(|e| e.into_inner());
    if seen.0 == ids {
        return seen.1;
    }
    let items = st.db.list_items().unwrap_or_default();
    let strict = ids.iter().any(|id| items.iter().find(|i| i.id == *id).is_none_or(|i| compat::assess(i).policy == Policy::Strict));
    *seen = (ids, strict);
    strict
}

fn backed_off(id: &str) -> bool {
    BACKOFF.lock().unwrap_or_else(|e| e.into_inner()).get(id).is_some_and(|(until, _)| *until > Instant::now())
}

/// Retry-After when given (up to 6 hours), else 30 minutes doubling.
fn back_off(id: &str, retry_after: Option<u64>) {
    let mut b = BACKOFF.lock().unwrap_or_else(|e| e.into_inner());
    let strikes = b.get(id).map(|(_, s)| s + 1).unwrap_or(1);
    let wait = retry_after.unwrap_or(30 * 60 * (1u64 << (strikes - 1).min(4))).clamp(60, 6 * 3600);
    b.insert(id.to_string(), (Instant::now() + Duration::from_secs(wait), strikes));
}

/// One source's answer: its id, who it is, the row keys it covers.
struct Outcome {
    id: String,
    who: &'static str,
    keys: Vec<String>,
    result: Result<Vec<Row>, FetchErr>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Alert {
    pub key: String,
    pub text: String,
    /// "success" (better) or "error" (worse).
    pub tone: &'static str,
}

/// Checks every source the library needs, all at once.
pub fn poll_once(app: &AppHandle, cfg: &Config) {
    let _one = POLLING.lock().unwrap_or_else(|e| e.into_inner());
    let st = app.state::<AppState>();
    let db = st.db.clone();
    let items = db.list_items().unwrap_or_default();
    let links: Vec<Link> = items.iter().filter_map(|i| mapping::link(i, cfg)).collect();
    let has = |p: &str| links.iter().any(|l| matches!(l, Link::Row(k) if k.starts_with(p)));

    let mut providers: Vec<Box<dyn Provider>> = Vec::new();
    if has("epic:") || mapping::wants_epic_store(&items) {
        providers.push(Box::new(statuspage::EPIC));
    }
    if has("discord") {
        providers.push(Box::new(statuspage::DISCORD));
    }
    for game in [Game::Lol, Game::Val] {
        if let Some(r) = cfg.regions.get(game.code()).and_then(|r| Riot::new(game, r)) {
            if has(&format!("riot:{}:", game.code())) {
                providers.push(Box::new(r));
            }
        }
    }
    if has(eve::KEY) {
        providers.push(Box::new(eve::Eve));
    }
    let apps: Vec<u32> = valve::APPS.iter().map(|(a, _)| *a).filter(|a| has(&valve::key(*a))).collect();
    let mut realm_groups: HashMap<(String, String), Vec<RealmFav>> = HashMap::new();
    if bnet::has_key(&db) {
        for f in &cfg.realms {
            realm_groups.entry((f.region.clone(), f.flavor.clone())).or_default().push(f.clone());
        }
    }

    let mut outcomes: Vec<Outcome> = Vec::new();
    let skip = |id: &str, who: &'static str, keys: Vec<String>, out: &mut Vec<Outcome>| {
        out.push(Outcome { id: id.into(), who, keys, result: Err(FetchErr::Refused { retry_after: None }) });
    };
    providers.retain(|p| {
        let off = backed_off(&p.id());
        if off {
            skip(&p.id(), p.who(), p.keys(), &mut outcomes);
        }
        !off
    });
    let now = super::now();
    let Some(client) = super::http() else {
        // Wait a full interval before trying again, not every tick.
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        return;
    };

    let (fetched, sites) = tauri::async_runtime::block_on(async {
        let mut jobs = Vec::new();
        for p in providers {
            let client = client.clone();
            jobs.push(tauri::async_runtime::spawn(async move {
                let result = super::run_provider(&client, p.as_ref(), now).await;
                Outcome { id: p.id(), who: p.who(), keys: p.keys(), result }
            }));
        }
        for ((region, flavor), favs) in realm_groups {
            let id = format!("bnet:{region}:{flavor}");
            let keys: Vec<String> = favs.iter().map(RealmFav::key).collect();
            if backed_off(&id) {
                jobs.push(tauri::async_runtime::spawn(async move { Outcome { id, who: "Blizzard", keys, result: Err(FetchErr::Refused { retry_after: None }) } }));
                continue;
            }
            let (client, db) = (client.clone(), db.clone());
            jobs.push(tauri::async_runtime::spawn(async move {
                let result = match bnet::realms(&client, &db, &region, &flavor).await {
                    // The list may be a few minutes old: keep its own time.
                    Ok((at, list)) => Ok(bnet::realm_rows(&favs.iter().collect::<Vec<_>>(), &list)
                        .into_iter()
                        .map(|r| Row { checked_at: Some(at), ..r })
                        .collect()),
                    Err(bnet::Fail::Fetch(e)) => Err(e),
                    Err(bnet::Fail::NoKey) => Err(FetchErr::Unauthorized),
                };
                Outcome { id, who: "Blizzard", keys, result }
            }));
        }
        let mut sites = Vec::new();
        for app in apps {
            let id = valve::key(app);
            if backed_off(&id) {
                sites.push((app, Err(FetchErr::Refused { retry_after: None })));
            } else {
                sites.push((app, valve::fetch_sites(&client, app).await));
            }
        }
        let mut out = Vec::new();
        for j in jobs {
            if let Ok(o) = j.await {
                out.push(o);
            }
        }
        (out, sites)
    });
    outcomes.extend(fetched);
    // Pings block; they run here, off the async runtime.
    for (app, sites) in sites {
        let result = sites.map(|s| vec![valve::probe(app, &s)]);
        outcomes.push(Outcome { id: valve::key(app), who: "Steam", keys: vec![valve::key(app)], result });
    }

    let favourite_keys = favourite_keys(&items, cfg);
    let alerts = merge(&db, outcomes, now, &favourite_keys);
    super::save_cache(&db);
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    emit_update(app);
    if !alerts.is_empty() {
        let _ = app.emit("status-alerts", &alerts);
    }
}

/// Rows the user follows: those of starred library items, and starred realms.
fn favourite_keys(items: &[crate::models::Item], cfg: &Config) -> Vec<String> {
    let mut keys: Vec<String> = items
        .iter()
        .filter(|i| i.favorite)
        .filter_map(|i| match mapping::link(i, cfg) {
            Some(Link::Row(k)) => Some(k),
            _ => None,
        })
        .collect();
    keys.extend(cfg.realms.iter().map(RealmFav::key));
    keys
}

/// Puts answers into the cache and returns alerts for followed rows whose
/// state changed between two known states. A failed check keeps the
/// last-known row and says why.
fn merge(db: &crate::db::Db, outcomes: Vec<Outcome>, now: i64, follow: &[String]) -> Vec<Alert> {
    let mut alerts = Vec::new();
    // The key may have been removed while this poll ran.
    let keyless = !bnet::has_key(db);
    super::with_cache(db, |cache| {
        for o in outcomes {
            match o.result {
                Ok(rows) => {
                    BACKOFF.lock().unwrap_or_else(|e| e.into_inner()).remove(&o.id);
                    for mut row in rows {
                        if keyless && row.key.starts_with("realm:") {
                            continue;
                        }
                        row.checked_at.get_or_insert(now);
                        row.error = None;
                        if follow.contains(&row.key) {
                            if let Some(a) = cache.get(&row.key).and_then(|old| alert(old, &row)) {
                                alerts.push(a);
                            }
                        }
                        cache.insert(row.key.clone(), row);
                    }
                }
                Err(e) => {
                    if let FetchErr::Refused { retry_after } = e {
                        if !backed_off(&o.id) {
                            back_off(&o.id, retry_after);
                        }
                    }
                    for k in o.keys {
                        if keyless && k.starts_with("realm:") {
                            continue;
                        }
                        let row = cache.entry(k.clone()).or_insert_with(|| Row { key: k, ..Row::default() });
                        row.error = Some(e.text(o.who));
                    }
                }
            }
        }
    });
    alerts
}

fn alert(old: &Row, new: &Row) -> Option<Alert> {
    old.checked_at?;
    let (a, b) = (old.level.bucket()?, new.level.bucket()?);
    if a == b {
        return None;
    }
    let tag = if new.unofficial { " (unofficial)" } else { "" };
    let (text, tone) = if b == 0 {
        (format!("{}: working again{tag}.", new.title), "success")
    } else {
        (format!("{}: {}{tag}. Source: {}.", new.title, new.level.words(), new.source), "error")
    };
    Some(Alert { key: new.key.clone(), text, tone })
}

#[cfg(test)]
mod tests {
    use super::super::Level;
    use super::*;

    fn row(level: Level, checked: Option<i64>) -> Row {
        Row { key: "k".into(), title: "Invented Game".into(), level, source: "Test".into(), checked_at: checked, ..Row::default() }
    }

    #[test]
    fn alerts_only_between_known_states() {
        // First sight: nothing.
        assert!(alert(&row(Level::Unknown, None), &row(Level::Outage, Some(2))).is_none());
        // To or from unknown: nothing.
        assert!(alert(&row(Level::Ok, Some(1)), &row(Level::Unknown, Some(2))).is_none());
        assert!(alert(&row(Level::Unknown, Some(1)), &row(Level::Outage, Some(2))).is_none());
        // A notice is still working.
        assert!(alert(&row(Level::Ok, Some(1)), &row(Level::Notice, Some(2))).is_none());
        let worse = alert(&row(Level::Ok, Some(1)), &row(Level::Degraded, Some(2))).unwrap();
        assert_eq!((worse.text.as_str(), worse.tone), ("Invented Game: having problems. Source: Test.", "error"));
        let better = alert(&row(Level::Outage, Some(1)), &row(Level::Notice, Some(2))).unwrap();
        assert_eq!((better.text.as_str(), better.tone), ("Invented Game: working again.", "success"));
    }

    #[test]
    fn merge_keeps_list_time_and_drops_realms_without_key() {
        let db = crate::db::Db::open_in_memory().unwrap();
        let realm = |at| Row { key: "realm:test:merge".into(), checked_at: at, ..Row::default() };
        let other = Row { key: "test:merge".into(), ..Row::default() };
        let ok = |rows| Outcome { id: "test:merge".into(), who: "Test", keys: Vec::new(), result: Ok(rows) };
        let get = |k: &str| super::super::with_cache(&db, |c| c.get(k).cloned());

        // No key: a late realm answer is dropped, other rows get the poll's time.
        merge(&db, vec![ok(vec![realm(Some(100)), other.clone()])], 500, &[]);
        assert!(get("realm:test:merge").is_none());
        assert_eq!(get("test:merge").unwrap().checked_at, Some(500));
        let failed = Outcome { id: "test:merge".into(), who: "Test", keys: vec!["realm:test:merge".into()], result: Err(FetchErr::Offline) };
        merge(&db, vec![failed], 500, &[]);
        assert!(get("realm:test:merge").is_none());

        // With a key: the realm row keeps the list's own time.
        db.set_setting("status:bnet:id", "invented").unwrap();
        db.set_setting("status:bnet:secret", "00").unwrap();
        merge(&db, vec![ok(vec![realm(Some(100))])], 500, &[]);
        assert_eq!(get("realm:test:merge").unwrap().checked_at, Some(100));
        super::super::with_cache(&db, |c| c.retain(|k, _| !k.ends_with("test:merge")));
    }

    #[test]
    fn backoff_grows_and_honours_retry_after() {
        back_off("test:a", Some(120));
        assert!(backed_off("test:a"));
        let until = BACKOFF.lock().unwrap().get("test:a").unwrap().0;
        assert!(until <= Instant::now() + Duration::from_secs(121));
        back_off("test:b", None);
        back_off("test:b", None);
        let (until, strikes) = *BACKOFF.lock().unwrap().get("test:b").unwrap();
        assert_eq!(strikes, 2);
        assert!(until > Instant::now() + Duration::from_secs(59 * 60));
    }
}
