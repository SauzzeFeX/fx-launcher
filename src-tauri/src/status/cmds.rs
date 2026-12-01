//! Commands for the Servers tab and the library dots.

use serde::Serialize;
use tauri::State;

use super::mapping::{self, Link};
use super::riot::{Game, Riot};
use super::{bnet, poll, summary_for, worst, Level, Part, RealmFav, Row};
use crate::db::Db;
use crate::AppState;

type CmdResult<T> = Result<T, String>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub id: String,
    pub label: String,
}

fn choices(list: &[(&str, &str)]) -> Vec<Choice> {
    list.iter().map(|(id, label)| Choice { id: (*id).into(), label: (*label).into() }).collect()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionPick {
    /// "lol" | "val"
    pub game: String,
    pub value: Option<String>,
    pub choices: Vec<Choice>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemRef {
    pub id: i64,
    pub name: String,
    pub favorite: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameRow {
    pub row: Row,
    /// Library items this row is about (empty for the store row).
    pub items: Vec<ItemRef>,
    pub region: Option<RegionPick>,
}

/// The dot on a library card.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dot {
    pub item_id: i64,
    pub level: Level,
    pub title: String,
    pub summary: String,
    pub checked_at: Option<i64>,
    pub unofficial: bool,
    pub from_pc: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BnetInfo {
    pub has_key: bool,
    /// Shortened, e.g. "1a2b…9z8y". The secret is never sent.
    pub client_id: Option<String>,
    pub region: String,
    pub regions: Vec<Choice>,
    pub flavors: Vec<Choice>,
    /// WoW editions found in the library (product codes).
    pub installed: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub enabled: bool,
    /// Why checks are paused right now.
    pub paused: Option<String>,
    pub games: Vec<GameRow>,
    pub dots: Vec<Dot>,
    /// Starred realms.
    pub realms: Vec<Row>,
    pub bnet: BnetInfo,
}

fn mask(id: &str) -> String {
    let chars: Vec<char> = id.chars().collect();
    if chars.len() <= 10 {
        return "…".into();
    }
    format!("{}…{}", chars[..4].iter().collect::<String>(), chars[chars.len() - 4..].iter().collect::<String>())
}

fn placeholder(key: &str, title: &str, enabled: bool) -> Row {
    let summary = if enabled { "Not checked yet." } else { "Turn on checks to see this." };
    Row { key: key.into(), title: title.into(), summary: summary.into(), ..Row::default() }
}

fn fallback_title(key: &str) -> String {
    let static_title = super::statuspage::EPIC
        .targets
        .iter()
        .chain(super::statuspage::DISCORD.targets)
        .find(|t| t.key == key)
        .map(|t| t.title.to_string());
    static_title
        .or_else(|| (key == super::eve::KEY).then(|| "EVE Online".into()))
        .or_else(|| key.strip_prefix("valve:").and_then(|a| a.parse().ok()).and_then(super::valve::title).map(|t| format!("{t}: Valve relay network")))
        .or_else(|| {
            let mut p = key.split(':');
            let (_, g, r) = (p.next()?, Game::from_code(p.next()?)?, p.next()?);
            let label = g.regions().iter().find(|(id, _)| *id == r)?.1;
            Some(format!("{} ({label})", g.title()))
        })
        .unwrap_or_else(|| key.into())
}

/// A cached row, or a placeholder; titles filled in for rows that only
/// ever failed.
fn row_for(cache: &std::collections::HashMap<String, Row>, key: &str, enabled: bool) -> Row {
    match cache.get(key) {
        Some(r) => {
            let mut r = r.clone();
            if r.title.is_empty() {
                r.title = fallback_title(key);
            }
            if r.checked_at.is_none() && r.summary.is_empty() {
                r.summary = "Not checked yet.".into();
            }
            r
        }
        None => placeholder(key, &fallback_title(key), enabled),
    }
}

/// A starred realm's row; titled from the star when it was never checked.
fn realm_row(cache: &std::collections::HashMap<String, Row>, f: &RealmFav, enabled: bool) -> Row {
    let mut r = row_for(cache, &f.key(), enabled);
    if r.title == f.key() {
        r.title = bnet::realm_title(f);
    }
    r
}

/// WoW edition row from its starred realms.
fn wow_row(cache: &std::collections::HashMap<String, Row>, product: &str, cfg: &super::Config, has_key: bool) -> Row {
    let label = bnet::flavor_label(product).unwrap_or(product);
    let base = Row {
        key: format!("wow:{product}"),
        title: format!("World of Warcraft ({label})"),
        source: "Blizzard's realm list (your key)".into(),
        ..Row::default()
    };
    if !has_key {
        return Row { summary: "Add your Battle.net key below to see realms.".into(), ..base };
    }
    let rows: Vec<Row> = cfg.realms.iter().filter(|f| f.flavor == product).map(|f| realm_row(cache, f, cfg.enabled)).collect();
    if rows.is_empty() {
        return Row { summary: "Star realms below to follow them here.".into(), ..base };
    }
    let parts: Vec<Part> = rows.iter().map(|r| Part { name: r.title.clone(), level: r.level }).collect();
    let level = worst(parts.iter().map(|p| p.level));
    let checked_at = if rows.iter().all(|r| r.checked_at.is_some()) { rows.iter().filter_map(|r| r.checked_at).min() } else { None };
    let n = rows.len();
    let summary = match level {
        Level::Unknown => "Starred realms not checked yet.".to_string(),
        Level::Ok | Level::Notice => format!("{n} starred realm{} up.", if n == 1 { "" } else { "s" }),
        _ => summary_for(level, &parts),
    };
    Row { level, summary, parts, checked_at, error: rows.iter().find_map(|r| r.error.clone()), ..base }
}

pub fn overview(db: &Db) -> Overview {
    let cfg = super::load_config(db);
    let items = db.list_items().unwrap_or_default();
    let has_key = bnet::has_key(db);
    let mut games: Vec<GameRow> = Vec::new();
    let mut dots = Vec::new();
    let mut installed: Vec<String> = Vec::new();
    // Working out links can read game folders, so do it before taking the cache lock.
    let links: Vec<_> = items.iter().filter_map(|i| mapping::link(i, &cfg).map(|l| (i, l))).collect();
    let realms = super::with_cache(db, |cache| {
        for (item, link) in &links {
            let (row, region) = match link {
                Link::Row(k) => {
                    let region = k.strip_prefix("riot:").and_then(|rest| {
                        let (g, r) = rest.split_once(':')?;
                        let game = Game::from_code(g)?;
                        Some(RegionPick { game: g.into(), value: Some(r.into()), choices: choices(game.regions()) })
                    });
                    (row_for(cache, k, cfg.enabled), region)
                }
                Link::RiotUnset(g) => (
                    Row { key: format!("riot:{}", g.code()), title: g.title().into(), summary: "Pick your region to check.".into(), unofficial: true, ..Row::default() },
                    Some(RegionPick { game: g.code().into(), value: None, choices: choices(g.regions()) }),
                ),
                Link::Wow(p) => {
                    if !installed.contains(p) {
                        installed.push(p.clone());
                    }
                    (wow_row(cache, p, &cfg, has_key), None)
                }
            };
            if row.checked_at.is_some() {
                dots.push(Dot {
                    item_id: item.id,
                    level: row.level,
                    title: row.title.clone(),
                    summary: row.summary.clone(),
                    checked_at: row.checked_at,
                    unofficial: row.unofficial,
                    from_pc: row.from_pc,
                });
            }
            let r = ItemRef { id: item.id, name: item.name.clone(), favorite: item.favorite };
            match games.iter_mut().find(|g| g.row.key == row.key) {
                Some(g) => g.items.push(r),
                None => games.push(GameRow { row, items: vec![r], region }),
            }
        }
        if mapping::wants_epic_store(&items) {
            games.push(GameRow { row: row_for(cache, "epic:store", cfg.enabled), items: Vec::new(), region: None });
        }
        cfg.realms.iter().map(|f| realm_row(cache, f, cfg.enabled)).collect::<Vec<_>>()
    });
    games.sort_by_key(|g| g.row.title.to_lowercase());
    let paused = (cfg.enabled && poll::paused())
        .then(|| "Paused while a game that needs Strict mode is running. Checks start again when it closes.".to_string());
    Overview {
        enabled: cfg.enabled,
        paused,
        games,
        dots,
        realms,
        bnet: BnetInfo {
            has_key,
            client_id: bnet::client_id(db).map(|id| mask(&id)),
            region: cfg.wow_region.clone().filter(|r| bnet::region_label(r).is_some()).unwrap_or_else(|| "us".into()),
            regions: bnet::REGIONS.iter().map(|(id, _)| Choice { id: (*id).into(), label: id.to_uppercase() }).collect(),
            flavors: bnet::FLAVORS.iter().map(|(c, _, l)| Choice { id: (*c).into(), label: (*l).into() }).collect(),
            installed,
        },
    }
}

// ------------------------------------------------------------- commands --

#[tauri::command]
pub fn status_overview(state: State<'_, AppState>) -> Overview {
    overview(&state.db)
}

#[tauri::command]
pub fn status_set_enabled(state: State<'_, AppState>, on: bool) -> Overview {
    let mut cfg = super::load_config(&state.db);
    cfg.enabled = on;
    super::save_config(&state.db, &cfg);
    if on {
        poll::poke();
    }
    overview(&state.db)
}

/// The Servers tab opened or closed (checks every 5 or 15 minutes).
#[tauri::command]
pub fn status_set_watching(open: bool) {
    poll::set_watching(open);
}

#[tauri::command]
pub fn status_set_region(state: State<'_, AppState>, game: String, region: String) -> CmdResult<Overview> {
    let g = Game::from_code(&game).ok_or("That game has no region choice.")?;
    Riot::new(g, &region).ok_or("FX can't check that region yet. Pick one from the list.")?;
    let mut cfg = super::load_config(&state.db);
    cfg.regions.insert(g.code().into(), region.clone());
    super::save_config(&state.db, &cfg);
    poll::poke();
    Ok(overview(&state.db))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RealmList {
    pub region: String,
    pub flavor: String,
    pub checked_at: i64,
    pub realms: Vec<bnet::Realm>,
}

fn check_region_flavor(region: &str, flavor: &str) -> CmdResult<&'static str> {
    let label = bnet::region_label(region).ok_or("Pick a region from the list.")?;
    bnet::flavor_label(flavor).ok_or("Pick a game version from the list.")?;
    Ok(label)
}

/// Blizzard's realm list for one region and game version (asked when the
/// user picks them; kept for 5 minutes).
#[tauri::command]
pub async fn status_realms(state: State<'_, AppState>, region: String, flavor: String) -> CmdResult<RealmList> {
    let label = check_region_flavor(&region, &flavor)?;
    if poll::paused() {
        return Err("Realm lists wait while a game that needs Strict mode is running. Try again after it closes.".into());
    }
    let client = super::http().ok_or("Couldn't start a web request. Try again.")?;
    let (checked_at, realms) = bnet::realms(&client, &state.db, &region, &flavor).await.map_err(|e| match e {
        bnet::Fail::NoKey => "Add your Battle.net key first. The steps are below.".to_string(),
        bnet::Fail::Fetch(f) => bnet::sentence(f, label),
    })?;
    let mut cfg = super::load_config(&state.db);
    if cfg.wow_region.as_deref() != Some(region.as_str()) {
        cfg.wow_region = Some(region.clone());
        super::save_config(&state.db, &cfg);
    }
    Ok(RealmList { region, flavor, checked_at, realms })
}

#[tauri::command]
pub fn status_star_realm(state: State<'_, AppState>, region: String, flavor: String, id: u64, name: String, on: bool) -> CmdResult<Overview> {
    check_region_flavor(&region, &flavor)?;
    let name: String = name.trim().chars().take(120).collect();
    let fav = RealmFav { region, flavor, id, name };
    let mut cfg = super::load_config(&state.db);
    cfg.realms.retain(|f| f.key() != fav.key());
    if on {
        // Show it right away from the list the user is looking at.
        if let Some((at, list)) = bnet::cached_list(&fav.region, &fav.flavor) {
            if let Some(mut row) = bnet::realm_rows(&[&fav], &list).pop() {
                row.checked_at = Some(at);
                super::with_cache(&state.db, |c| c.insert(row.key.clone(), row));
            }
        }
        cfg.realms.push(fav);
        poll::poke();
    } else {
        super::with_cache(&state.db, |c| c.remove(&fav.key()));
    }
    super::save_config(&state.db, &cfg);
    super::save_cache(&state.db);
    Ok(overview(&state.db))
}

/// Test key: with pasted values (saved only when they work) or the saved
/// key. Answers in one plain sentence either way.
#[tauri::command]
pub async fn status_bnet_test(state: State<'_, AppState>, client_id: Option<String>, secret: Option<String>, region: String) -> CmdResult<String> {
    let label = bnet::region_label(&region).ok_or("Pick a region first.")?;
    if poll::paused() {
        return Err("Testing waits while a game that needs Strict mode is running. Try again after it closes.".into());
    }
    let pasted_id = client_id.as_deref().map(bnet::clean).filter(|s| !s.is_empty());
    let pasted_secret = secret.map(|s| bnet::clean(&s)).filter(|s| !s.is_empty());
    let (id, secret, fresh) = match (pasted_id, pasted_secret) {
        (Some(id), Some(s)) => (id, bnet::Secret::new(s), true),
        (None, None) => {
            let (id, s) = bnet::load(&state.db).ok_or("Paste your Client ID and Client secret first.")?;
            (id, s, false)
        }
        (Some(_), None) => return Err("Paste the Client secret too.".into()),
        (None, Some(_)) => return Err("Paste the Client ID too.".into()),
    };
    if !bnet::plausible(&id) {
        return Err("That Client ID doesn't look right. Copy it again from the portal: it's only letters and numbers.".into());
    }
    if !secret.plausible() {
        return Err("That Client secret doesn't look right. Copy it again from the portal: it's only letters and numbers.".into());
    }
    let client = super::http().ok_or("Couldn't start a web request. Try again.")?;
    let n = bnet::test(&client, &id, &secret, &region).await?;
    if fresh {
        bnet::store(&state.db, &id, &secret)?;
    }
    let mut cfg = super::load_config(&state.db);
    cfg.wow_region = Some(region);
    super::save_config(&state.db, &cfg);
    Ok(format!("Key works. {n} realms found in {label}."))
}

/// Deletes the saved Client ID and secret.
#[tauri::command]
pub fn status_bnet_remove(state: State<'_, AppState>) -> Overview {
    bnet::remove(&state.db);
    super::with_cache(&state.db, |c| c.retain(|k, _| !k.starts_with("realm:")));
    super::save_cache(&state.db);
    overview(&state.db)
}

/// Pages the Servers tab links to. Nothing else opens.
pub const LINKS: &[&str] = &[
    "https://develop.battle.net/access/clients",
    "https://account.battle.net/creation/",
    "https://support.blizzard.com/en/article/24520",
    "https://www.blizzard.com/en-us/legal/a2989b50-5f16-43b1-abec-2ae17cc09dd6/blizzard-developer-api-terms-of-use",
    "https://status.epicgames.com",
    "https://discordstatus.com",
];

#[tauri::command]
pub fn status_open_link(target: String) -> CmdResult<()> {
    if !LINKS.contains(&target.as_str()) {
        return Err("FX only opens its own help links from here.".into());
    }
    crate::win::shell_open(&target, None, None).map_err(|_| "Windows couldn't open your browser. Copy the address instead.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_listed_links_open() {
        assert!(status_open_link("https://example.invalid".into()).is_err());
        assert!(status_open_link("https://discordstatus.com.example.invalid".into()).is_err());
        for l in [super::super::statuspage::EPIC.link, super::super::statuspage::DISCORD.link] {
            assert!(LINKS.contains(&l));
        }
    }

    #[test]
    fn masks_ids() {
        assert_eq!(mask("abcd1234efgh5678"), "abcd…5678");
        assert_eq!(mask("short"), "…");
    }

    #[test]
    fn titles_for_rows_that_only_failed() {
        assert_eq!(fallback_title("epic:fortnite"), "Fortnite");
        assert_eq!(fallback_title("riot:lol:euw1"), "League of Legends (Europe West)");
        assert_eq!(fallback_title("valve:570"), "Dota 2: Valve relay network");
        assert_eq!(fallback_title("eve"), "EVE Online");
    }
}
