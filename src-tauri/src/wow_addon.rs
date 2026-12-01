//! The FX Launcher companion addon for World of Warcraft.
//!
//! WoW measures how long each addon runs per frame (its built-in addon
//! profiler), but only code inside the game can ask. The companion addon
//! copies those numbers into its saved variables when the player logs out;
//! FX reads that one file after the game closes. FX never talks to the
//! running game.
//!
//! Since version 2 it also notes the kind of place the player is in (city
//! or inn, open world, dungeon, raid, PvP) and when it changed, from
//! `IsInInstance()` and `IsResting()` only: never a zone, map, character or
//! realm name.
//!
//! FX writes only its own folder `<edition>\Interface\AddOns\FXLauncher`,
//! and only when the user clicks Install, Update or Remove. It reads only
//! `<edition>\WTF\Account\*\SavedVariables\FXLauncher.lua`. Account folder
//! names are never stored or shown.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::models::Item;

/// Bump when the Lua changes; installed copies with a lower number show
/// "Update FX addon".
pub const ADDON_VERSION: u32 = 2;
const FOLDER: &str = "FXLauncher";
const LUA: &str = include_str!("../addon/FXLauncher/FXLauncher.lua");
const TOC: &str = include_str!("../addon/FXLauncher/FXLauncher.toc");
/// Saved-variables files bigger than this aren't read.
const MAX_SAVED: u64 = 4 << 20;
const MAX_ADDONS: usize = 1000;
/// Addons listed in a report.
const TOP: usize = 40;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub item_id: i64,
    pub game: String,
    /// "missing" | "outdated" | "installed" | "foreign" (another addon uses the name)
    pub state: &'static str,
    /// Outdated because FX has a newer addon (not only a WoW patch).
    pub older: bool,
}

/// Per-addon time per frame over one play session, from WoW's profiler.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddonStats {
    /// UI loads combined (each login or /reload is one).
    pub loads: u32,
    /// WoW's profiler answered. False on clients without it.
    pub profiler_on: bool,
    /// Average frame time counted by the companion addon, in ms.
    pub frame_ms: Option<f32>,
    /// Sum of every addon's average, ms per frame.
    pub total_ms: f32,
    /// Highest first; at most `TOP`.
    pub addons: Vec<AddonTime>,
    /// Addons with time that weren't listed.
    pub more: u32,
    /// Every addon with time, by name (the list above stops at `TOP`), so an
    /// addon added or removed can be noticed. Empty in older reports.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loaded: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddonTime {
    pub name: String,
    /// Average ms per frame over the session.
    pub avg_ms: f32,
    /// Longest single frame's time in this addon, ms.
    pub peak_ms: f32,
    /// Average ms per frame during boss encounters; 0 when there were none.
    pub boss_ms: f32,
}

/// The kind of place, never its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceKind {
    /// Resting: a city or an inn.
    City,
    World,
    /// Dungeons and scenarios (delves included).
    Dungeon,
    Raid,
    /// Battlegrounds and arenas.
    Pvp,
}

/// Where the player was for a stretch of the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    /// Seconds since the game started, like the timeline's `t`.
    pub from: u32,
    pub to: u32,
    pub kind: PlaceKind,
}

/// Place changes read from one record; the addon keeps 200 per login.
const MAX_PLACES: usize = 500;

/// One login's place changes: (unix time, kind); None ends a stretch.
#[derive(Debug, Clone, PartialEq)]
struct PlaceRecord {
    start: i64,
    stop: i64,
    marks: Vec<(i64, Option<PlaceKind>)>,
}

#[derive(Debug, Clone, PartialEq)]
struct Record {
    start: i64,
    stop: i64,
    frames: u64,
    secs: f64,
    on: bool,
    addons: Vec<(String, f32, f32, f32)>,
}

/// The edition folder (e.g. `_retail_`) when the item is a WoW edition.
pub fn edition_dir(item: &Item) -> Option<PathBuf> {
    if item.kind != "game" {
        return None;
    }
    let dir = Path::new(item.path.as_deref()?).parent()?.to_path_buf();
    crate::versions::flavor_product(&dir).filter(|p| p.starts_with("wow")).map(|_| dir)
}

/// 12.1.5.70961 -> 120105, the number WoW expects in a .toc file.
pub fn interface_number(version: &str) -> Option<u32> {
    let mut it = version.split('.').map(|p| p.parse::<u32>().ok());
    let (a, b, c) = (it.next()??, it.next()??, it.next()??);
    (a < 100 && b < 100 && c < 100).then_some(a * 10000 + b * 100 + c)
}

/// The installed game version's interface number, from Battle.net's
/// `.build.info` next to the edition folders.
fn current_interface(dir: &Path) -> Option<u32> {
    let product = crate::versions::flavor_product(dir)?;
    let rows = crate::versions::build_rows(dir.parent()?);
    let row = rows.iter().find(|r| r.product == product && r.active).or_else(|| rows.iter().find(|r| r.product == product))?;
    interface_number(&row.version)
}

fn addon_dir(dir: &Path) -> PathBuf {
    dir.join("Interface").join("AddOns").join(FOLDER)
}

fn toc_text(interface: u32) -> String {
    TOC.replace("{INTERFACE}", &interface.to_string()).replace("{VERSION}", &ADDON_VERSION.to_string())
}

fn toc_field(toc: &str, key: &str) -> Option<String> {
    toc.lines().find_map(|l| {
        let (k, v) = l.trim().strip_prefix("##")?.split_once(':')?;
        k.trim().eq_ignore_ascii_case(key).then(|| v.trim().to_string())
    })
}

/// Our own .lua: a leftover from an install that stopped before the .toc.
fn is_our_lua(p: &Path) -> bool {
    std::fs::read(p).is_ok_and(|b| String::from_utf8_lossy(&b).starts_with("-- FX Launcher companion addon."))
}

fn state_of(dir: &Path) -> &'static str {
    state_and_older(dir).0
}

/// The state, and whether an installed copy is older than FX's addon.
fn state_and_older(dir: &Path) -> (&'static str, bool) {
    let ad = addon_dir(dir);
    match std::fs::symlink_metadata(&ad) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return ("missing", false),
        // A link could point the writes somewhere else; anything unreadable
        // is treated as someone else's.
        Err(_) => return ("foreign", false),
        Ok(m) if !m.is_dir() => return ("foreign", false),
        Ok(_) => {}
    }
    let toc = match std::fs::read(ad.join(format!("{FOLDER}.toc"))) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // No .toc: empty, or only our own leftover .lua, counts as missing.
            let Ok(entries) = std::fs::read_dir(&ad) else { return ("foreign", false) };
            let ours_only = entries.into_iter().all(|e| {
                e.is_ok_and(|e| e.file_name().eq_ignore_ascii_case(format!("{FOLDER}.lua")) && is_our_lua(&e.path()))
            });
            return (if ours_only { "missing" } else { "foreign" }, false);
        }
        Err(_) => return ("foreign", false),
    };
    let Some(ours) = toc_field(&toc, "X-FX-Launcher").and_then(|v| v.parse::<u32>().ok()) else { return ("foreign", false) };
    let interface = toc_field(&toc, "Interface").and_then(|v| v.split(',').next().and_then(|n| n.trim().parse::<u32>().ok()));
    let stale_game = current_interface(dir).is_some_and(|cur| interface != Some(cur));
    let older = ours < ADDON_VERSION;
    if older || stale_game || !ad.join(format!("{FOLDER}.lua")).is_file() {
        ("outdated", older)
    } else {
        ("installed", false)
    }
}

pub fn status(item: &Item) -> Option<Status> {
    let dir = edition_dir(item)?;
    let (state, older) = state_and_older(&dir);
    Some(Status { item_id: item.id, game: item.name.clone(), state, older })
}

fn write_error(e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        "Windows didn't let FX Launcher write to the WoW folder. Addon managers need the same access; check that the folder isn't read-only.".into()
    } else {
        format!("Couldn't write the addon: {e}")
    }
}

/// Installs or updates the addon. Only ever writes FX's own folder.
pub fn install(item: &Item) -> Result<(), String> {
    let dir = edition_dir(item).ok_or("This isn't a World of Warcraft game folder.")?;
    install_in(&dir)
}

fn install_in(dir: &Path) -> Result<(), String> {
    if state_of(dir) == "foreign" {
        return Err(format!("Another addon named {FOLDER} is already installed, so FX Launcher won't overwrite it."));
    }
    let interface = current_interface(dir).ok_or("Couldn't read which WoW version is installed. Open Battle.net once so it updates its files, then try again.")?;
    let ad = addon_dir(dir);
    std::fs::create_dir_all(&ad).map_err(write_error)?;
    std::fs::write(ad.join(format!("{FOLDER}.lua")), LUA).map_err(write_error)?;
    // The .toc last: WoW only lists the addon once it exists.
    std::fs::write(ad.join(format!("{FOLDER}.toc")), toc_text(interface)).map_err(write_error)?;
    Ok(())
}

/// Removes the addon's files. Leaves its saved numbers in WTF (WoW's own
/// data folder) and anything else someone put in the folder.
pub fn remove(item: &Item) -> Result<(), String> {
    let dir = edition_dir(item).ok_or("This isn't a World of Warcraft game folder.")?;
    remove_in(&dir)
}

fn remove_in(dir: &Path) -> Result<(), String> {
    // "missing" can still hold our leftover .lua; clear that too.
    if state_of(dir) == "foreign" {
        return Err(format!("The {FOLDER} addon folder isn't FX Launcher's, so it was left alone."));
    }
    let ad = addon_dir(dir);
    if !ad.exists() {
        return Ok(());
    }
    for f in [format!("{FOLDER}.toc"), format!("{FOLDER}.lua")] {
        match std::fs::remove_file(ad.join(f)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(write_error(e)),
            _ => {}
        }
    }
    let _ = std::fs::remove_dir(&ad); // only succeeds when empty
    Ok(())
}

/// Longest string literal read as a record; FX records are far shorter.
const MAX_STRING: usize = 200_000;

/// The string literals in a saved-variables file that are FX records.
/// WoW writes them as `"..."` with backslash escapes.
#[cfg(test)]
fn parse_saved(src: &str) -> Vec<Record> {
    literals(src).iter().filter_map(|s| parse_record(s)).collect()
}

/// The string literals in a saved-variables file (over-long ones skipped).
fn literals(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = src.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        // An over-long string is read to its closing quote but not kept, so
        // the quotes after it stay paired.
        let mut s = String::new();
        let mut too_long = false;
        while let Some(c) = chars.next() {
            let c = match c {
                '"' => break,
                '\\' => match chars.next() {
                    Some(n) => n,
                    None => break,
                },
                _ => c,
            };
            if !too_long {
                s.push(c);
                too_long = s.len() > MAX_STRING;
            }
        }
        if too_long {
            continue;
        }
        out.push(s);
    }
    out
}

/// `FXL1;<start>;<stop>;<unix>:<kind>;...` from the addon's place notes.
/// Only the closed list of kinds is kept; anything else ends a stretch.
fn parse_places(s: &str) -> Option<PlaceRecord> {
    let mut parts = s.split(';');
    if parts.next()? != "FXL1" {
        return None;
    }
    let start = parts.next()?.parse().ok()?;
    let stop = parts.next()?.parse().ok()?;
    let marks = parts
        .take(MAX_PLACES)
        .filter_map(|m| {
            let (t, k) = m.split_once(':')?;
            let kind = match k {
                "c" => Some(PlaceKind::City),
                "w" => Some(PlaceKind::World),
                "d" => Some(PlaceKind::Dungeon),
                "r" => Some(PlaceKind::Raid),
                "p" => Some(PlaceKind::Pvp),
                _ => None,
            };
            Some((t.parse().ok()?, kind))
        })
        .collect();
    Some(PlaceRecord { start, stop, marks })
}

/// Stretches of each place kind in a session that started at `start` (unix
/// seconds) and lasted `len` seconds, from logins that ended inside
/// `since..=until` (the same rule as the addon numbers).
fn places(records: &[PlaceRecord], since: i64, until: i64, start: i64, len: u32) -> Vec<Place> {
    let mut picked: Vec<&PlaceRecord> = records.iter().filter(|r| r.stop >= since && r.stop <= until && r.start <= r.stop).collect();
    picked.sort_by_key(|r| (r.start, r.stop));
    // Saturating: the times come from a file.
    let rel = |t: i64| t.saturating_sub(start).clamp(0, len as i64) as u32;
    let mut out: Vec<Place> = Vec::new();
    for r in picked {
        let mut marks = r.marks.clone();
        marks.sort_by_key(|m| m.0);
        for (i, &(t, kind)) in marks.iter().enumerate() {
            let Some(kind) = kind else { continue };
            let end = marks.get(i + 1).map_or(r.stop, |m| m.0).min(r.stop);
            let (from, to) = (rel(t.max(r.start)), rel(end));
            if to <= from {
                continue;
            }
            match out.last_mut() {
                Some(p) if p.kind == kind && p.to >= from => p.to = p.to.max(to),
                _ => out.push(Place { from, to, kind }),
            }
        }
    }
    out.truncate(MAX_PLACES);
    out
}

fn finite(v: f32) -> Option<f32> {
    (v.is_finite() && (0.0..1e6).contains(&v)).then_some(v)
}

fn parse_record(s: &str) -> Option<Record> {
    let mut parts = s.split(';');
    if parts.next()? != "FXP1" {
        return None;
    }
    let start = parts.next()?.parse().ok()?;
    let stop = parts.next()?.parse().ok()?;
    let frames: u64 = parts.next()?.parse().ok()?;
    let secs: f64 = parts.next()?.parse().ok()?;
    let on = parts.next()? == "1";
    let mut seen = std::collections::HashSet::new();
    let addons = parts
        .take(MAX_ADDONS)
        .filter_map(|a| {
            let (name, nums) = a.split_once('=')?;
            let mut n = nums.split(':').map(|x| x.parse::<f32>().ok().and_then(finite));
            // No control or text-direction characters in names shown in the UI.
            let name: String = name.chars().filter(|c| !c.is_control() && !is_format_char(*c)).take(64).collect();
            let row = (name.clone(), n.next()??, n.next()??, n.next()??);
            (!name.is_empty() && seen.insert(name)).then_some(row)
        })
        .collect();
    // Ten billion frames is over three years at 100 fps: anything more is junk
    // and could overflow the sums.
    (secs.is_finite() && (0.0..1e9).contains(&secs) && frames <= 10_000_000_000).then_some(Record { start, stop, frames, secs, on, addons })
}

fn is_format_char(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}')
}

/// Records whose UI load ended inside the session. WoW's profiler numbers
/// don't restart on /reload (a peak repeated exactly across one), so the
/// last record already covers the whole game run: its addon numbers are
/// used as they are. Frames and seconds are the addon's own per-load
/// counters, so those are summed.
fn combine(records: &[Record], since: i64, until: i64) -> Option<AddonStats> {
    let picked: Vec<&Record> = records.iter().filter(|r| r.stop >= since && r.stop <= until && r.start <= r.stop).collect();
    // Prefer the latest load that has numbers (the profiler may have been off
    // for the last one); frames break ties between identical times.
    let last = picked.iter().max_by_key(|r| (!r.addons.is_empty(), r.stop, r.start, r.frames))?;
    let frames: u64 = picked.iter().map(|r| r.frames).sum();
    let secs: f64 = picked.iter().map(|r| r.secs).sum();
    let mut addons: Vec<AddonTime> =
        last.addons.iter().map(|(name, avg, peak, boss)| AddonTime { name: name.clone(), avg_ms: *avg, peak_ms: *peak, boss_ms: *boss }).collect();
    addons.sort_by(|a, b| b.avg_ms.total_cmp(&a.avg_ms).then_with(|| b.peak_ms.total_cmp(&a.peak_ms)).then_with(|| a.name.cmp(&b.name)));
    let total_ms = addons.iter().map(|a| a.avg_ms).sum();
    let more = addons.len().saturating_sub(TOP) as u32;
    let mut loaded: Vec<String> = addons.iter().map(|a| a.name.clone()).collect();
    loaded.sort();
    addons.truncate(TOP);
    Some(AddonStats {
        loads: picked.len() as u32,
        profiler_on: picked.iter().any(|r| r.on),
        frame_ms: (frames > 0 && secs > 0.0).then(|| (secs * 1000.0 / frames as f64) as f32),
        total_ms,
        addons,
        more,
        loaded,
    })
}

/// What the addon saved for a WoW session that started at `start` and lasted
/// `len` seconds; logins that ended inside `since..=until` (unix seconds)
/// count. The addon numbers are None, and the places empty, when the game
/// isn't WoW or nothing was saved, for example when the game is still
/// running or closed without logging out.
pub fn session(item: &Item, since: i64, until: i64, start: i64, len: u32) -> (Option<AddonStats>, Vec<Place>) {
    let Some(dir) = edition_dir(item) else { return (None, Vec::new()) };
    let Ok(accounts) = std::fs::read_dir(dir.join("WTF").join("Account")) else { return (None, Vec::new()) };
    let (mut records, mut place_records) = (Vec::new(), Vec::new());
    for acc in accounts.flatten() {
        let p = acc.path().join("SavedVariables").join(format!("{FOLDER}.lua"));
        let Ok(meta) = std::fs::metadata(&p) else { continue };
        if !meta.is_file() || meta.len() > MAX_SAVED {
            continue;
        }
        if let Ok(src) = std::fs::read_to_string(&p) {
            for s in literals(&src) {
                if let Some(r) = parse_record(&s) {
                    records.push(r);
                } else if let Some(r) = parse_places(&s) {
                    place_records.push(r);
                }
            }
        }
    }
    (combine(&records, since, until), places(&place_records, since, until, start, len))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fxl-wowaddon-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let ed = d.join("_retail_");
        std::fs::create_dir_all(&ed).unwrap();
        std::fs::write(ed.join(".flavor.info"), "Product Flavor!STRING:0\nwow\n").unwrap();
        std::fs::write(ed.join("Wow.exe"), b"x").unwrap();
        std::fs::write(d.join(".build.info"), "Branch!STRING:0|Active!DEC:1|Build Key!HEX:16|Version!STRING:0|Product!STRING:0\nus|1|ab|12.1.5.70961|wow\n").unwrap();
        ed
    }

    fn item(ed: &Path) -> Item {
        Item {
            id: 6,
            name: "World of Warcraft".into(),
            kind: "game".into(),
            source: "battlenet".into(),
            path: Some(ed.join("Wow.exe").to_string_lossy().into()),
            launch_uri: None,
            args: None,
            working_dir: None,
            install_dir: None,
            steam_appid: None,
            artwork_path: None,
            icon_path: None,
            hero_path: None,
            category: None,
            favorite: false,
            hidden: false,
            optimize_on_launch: false,
            total_playtime_seconds: 0,
            last_played: None,
            added_at: 0,
        }
    }

    #[test]
    fn interface_numbers() {
        assert_eq!(interface_number("12.1.5.70961"), Some(120105));
        assert_eq!(interface_number("1.15.9.70576"), Some(11509));
        assert_eq!(interface_number("12.1"), None);
        assert_eq!(interface_number("x.1.2"), None);
    }

    #[test]
    fn install_update_remove_only_touch_our_folder() {
        let ed = tmp("install");
        let it = item(&ed);
        assert_eq!(status(&it).unwrap().state, "missing");
        install(&it).unwrap();
        assert_eq!(status(&it).unwrap().state, "installed");
        let toc = std::fs::read_to_string(addon_dir(&ed).join("FXLauncher.toc")).unwrap();
        assert!(toc.contains("## Interface: 120105"));
        assert!(toc.contains(&format!("## X-FX-Launcher: {ADDON_VERSION}")));

        // A WoW patch makes the installed copy out of date.
        std::fs::write(ed.parent().unwrap().join(".build.info"), "Branch!STRING:0|Active!DEC:1|Version!STRING:0|Product!STRING:0\nus|1|12.1.7.71000|wow\n").unwrap();
        assert_eq!(status(&it).unwrap().state, "outdated");
        install(&it).unwrap();
        assert_eq!(status(&it).unwrap().state, "installed");

        // Something the user added in the folder survives removal.
        std::fs::write(addon_dir(&ed).join("notes.txt"), "mine").unwrap();
        remove(&it).unwrap();
        assert!(addon_dir(&ed).join("notes.txt").is_file());
        // A folder with someone's files and no .toc isn't ours to write into.
        assert_eq!(status(&it).unwrap().state, "foreign");
        assert!(!addon_dir(&ed).join("FXLauncher.lua").exists());
        let _ = std::fs::remove_dir_all(ed.parent().unwrap());
    }

    #[test]
    fn never_overwrites_or_removes_another_addon() {
        let ed = tmp("foreign");
        let it = item(&ed);
        std::fs::create_dir_all(addon_dir(&ed)).unwrap();
        std::fs::write(addon_dir(&ed).join("FXLauncher.toc"), "## Interface: 120105\n## Title: Someone else\n").unwrap();
        assert_eq!(status(&it).unwrap().state, "foreign");
        assert!(install(&it).is_err());
        assert!(remove(&it).is_err());
        assert!(std::fs::read_to_string(addon_dir(&ed).join("FXLauncher.toc")).unwrap().contains("Someone else"));
        let _ = std::fs::remove_dir_all(ed.parent().unwrap());
    }

    #[test]
    fn unreadable_or_unknown_folders_count_as_someone_elses() {
        let ed = tmp("odd");
        let it = item(&ed);
        let ad = addon_dir(&ed);
        std::fs::create_dir_all(&ad).unwrap();
        // A .toc that isn't UTF-8 (a Latin-1 author name) is still read.
        std::fs::write(ad.join("FXLauncher.toc"), b"## Interface: 120105\n## Author: Jos\xe9\n").unwrap();
        assert_eq!(status(&it).unwrap().state, "foreign");
        assert!(install(&it).is_err());
        assert!(std::fs::read(ad.join("FXLauncher.toc")).unwrap().ends_with(b"Jos\xe9\n"));
        // No .toc but a .lua that isn't ours.
        std::fs::remove_file(ad.join("FXLauncher.toc")).unwrap();
        std::fs::write(ad.join("FXLauncher.lua"), "print('hi')").unwrap();
        assert_eq!(status(&it).unwrap().state, "foreign");
        assert!(install(&it).is_err());
        // Our own leftover .lua (an install that stopped early) is missing; Remove clears it.
        std::fs::write(ad.join("FXLauncher.lua"), LUA).unwrap();
        assert_eq!(status(&it).unwrap().state, "missing");
        remove(&it).unwrap();
        assert!(!ad.exists());
        let _ = std::fs::remove_dir_all(ed.parent().unwrap());
    }

    /// The addon may ask only the kind of place: no zone, map, instance,
    /// character, guild, friend or realm name.
    #[test]
    fn addon_never_asks_for_names() {
        for bad in [
            "GetZoneText", "GetRealZoneText", "GetSubZoneText", "GetMinimapZoneText", "C_Map", "GetInstanceInfo", "UnitName", "UnitFullName",
            "GetUnitName", "UnitGUID", "GetRealmName", "GetNormalizedRealmName", "GetGuildInfo", "BNGet", "C_BattleNet", "C_FriendList", "SendAddonMessage",
            "C_ChatInfo",
        ] {
            assert!(!LUA.contains(bad), "the addon must not call {bad}");
        }
        for need in ["IsInInstance", "IsResting", "FXL1;"] {
            assert!(LUA.contains(need), "{need} missing from the addon");
        }
    }

    #[test]
    fn places_become_stretches_in_session_time() {
        // Session started at unix 1000 and lasted 900 s. A login 1010-1600:
        // city, then a dungeon, then something unknown; a /reload login
        // 1610-1890 back in the open world.
        let src = r#"FXLauncherDB = { ["p"] = {
"FXL1;1010;1600;1012:c;1100:d;1500:x", "FXL1;1610;1890;1611:w;1700:w;1800:r",
"FXL1;100;200;150:r", "FXL1;bad", "FXL1;1;2;nope:c;5:zzz",
} }"#;
        let recs: Vec<PlaceRecord> = literals(src).iter().filter_map(|s| parse_places(s)).collect();
        assert_eq!(recs.len(), 4);
        // Unknown letters end a stretch; a bad time drops that note.
        assert_eq!(recs[3].marks, vec![(5, None)]);
        let p = places(&recs, 940, 1960, 1000, 900);
        use PlaceKind::*;
        assert_eq!(
            p,
            vec![
                Place { from: 12, to: 100, kind: City },
                Place { from: 100, to: 500, kind: Dungeon },
                Place { from: 611, to: 800, kind: World },
                Place { from: 800, to: 890, kind: Raid },
            ]
        );
        // The old login (ended at 200) isn't part of this session.
        assert!(places(&recs, 940, 1960, 1000, 900).iter().all(|p| p.from >= 12));
        // Clipped to the session's length.
        assert_eq!(places(&recs, 940, 1960, 1000, 300).last(), Some(&Place { from: 100, to: 300, kind: Dungeon }));
        // The addon numbers ignore place records, and the other way round.
        assert!(literals(src).iter().all(|s| parse_record(s).is_none()));
        assert!(parse_places("FXP1;1;2;3;4.0;1").is_none());
        let json = serde_json::to_string(&p[0]).unwrap();
        assert_eq!(json, r#"{"from":12,"to":100,"kind":"city"}"#);
    }

    #[test]
    fn older_addon_says_so() {
        let ed = tmp("older");
        let it = item(&ed);
        install(&it).unwrap();
        assert!(!status(&it).unwrap().older);
        let toc = addon_dir(&ed).join("FXLauncher.toc");
        let old = std::fs::read_to_string(&toc).unwrap().replace(&format!("X-FX-Launcher: {ADDON_VERSION}"), "X-FX-Launcher: 1");
        std::fs::write(&toc, old).unwrap();
        let s = status(&it).unwrap();
        assert_eq!((s.state, s.older), ("outdated", true));
        let _ = std::fs::remove_dir_all(ed.parent().unwrap());
    }

    #[test]
    fn addon_files_keep_what_fx_relies_on() {
        assert!(LUA.starts_with("-- FX Launcher companion addon."));
        assert!(LUA.contains("FXLauncherDB"));
        for k in ["{INTERFACE}", "{VERSION}", "## X-FX-Launcher:", "## SavedVariables: FXLauncherDB"] {
            assert!(TOC.contains(k), "{k} missing from the .toc");
        }
        let t = toc_text(120105);
        assert_eq!(toc_field(&t, "Interface").as_deref(), Some("120105"));
        assert_eq!(toc_field(&t, "X-FX-Launcher"), Some(ADDON_VERSION.to_string()));
    }

    #[test]
    fn only_wow_editions_count() {
        let ed = tmp("notwow");
        std::fs::write(ed.join(".flavor.info"), "Product Flavor!STRING:0\nfenris\n").unwrap();
        assert!(status(&item(&ed)).is_none());
        let mut app = item(&ed);
        app.kind = "app".into();
        assert!(edition_dir(&app).is_none());
        let _ = std::fs::remove_dir_all(ed.parent().unwrap());
    }

    const SAVED: &str = r#"
FXLauncherDB = {
["s"] = {
"FXP1;1000;1600;60000;600.0;1;BigWigs=0.2000:4.500:0.9000;Details=0.1000:2.000:0.0000", -- [1]
"FXP1;1700;2300;60000;600.0;1;BigWigs=0.4000:9.000:0.0000;Plater=0.0500:1.000:0.0000", -- [2]
"FXP1;50;90;10;1.0;1;Old=9.0:9.0:9.0", -- [3]
"not ours", "FXP1;broken", "FXP1;1;2;3;nan;1",
},
}
"#;

    #[test]
    fn parses_and_combines_sessions_in_the_window() {
        let recs = parse_saved(SAVED);
        assert_eq!(recs.len(), 3);
        let s = combine(&recs, 900, 2400).unwrap();
        assert_eq!(s.loads, 2);
        assert!(s.profiler_on);
        assert!((s.frame_ms.unwrap() - 10.0).abs() < 1e-3);
        // The profiler carries across /reload, so the last load's numbers
        // already cover the run; they aren't averaged with earlier loads.
        assert_eq!(s.addons[0].name, "BigWigs");
        assert!((s.addons[0].avg_ms - 0.4).abs() < 1e-4);
        assert_eq!(s.addons[0].peak_ms, 9.0);
        assert_eq!(s.addons[0].boss_ms, 0.0);
        // Details was turned off before the last load.
        assert!(s.addons.iter().all(|a| a.name != "Details" && a.name != "Old"));
        assert!((s.total_ms - (0.4 + 0.05)).abs() < 1e-4);
        assert!(combine(&recs, 5000, 6000).is_none());
        // A later load without numbers doesn't hide the earlier one's.
        let mut more = recs.clone();
        more.extend(parse_saved("\"FXP1;2310;2350;100;1.0;0\""));
        let s = combine(&more, 900, 2400).unwrap();
        assert_eq!(s.loads, 3);
        assert!((s.addons[0].avg_ms - 0.4).abs() < 1e-4);
    }

    #[test]
    fn long_string_doesnt_shift_the_quotes_after_it() {
        // Another addon's huge string, then a real record: the record must
        // still be read as a string, not as the text between two strings.
        let src = format!("Other = \"{}\"\nFXLauncherDB = {{ \"FXP1;1;2;600;10.0;1;A=0.1:1:0\" }}", "x".repeat(MAX_STRING + 10));
        let recs = parse_saved(&src);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].addons[0].0, "A");
    }

    #[test]
    fn hostile_input_doesnt_panic() {
        for src in ["\"", "\"FXP1;\\", "\"FXP1;1;2;3;4;1;=1:2:3;a=:::;b=1:2\"", "\"FXP1;1;2;3;4;1;x=1e40:1:1\"", &"\"".repeat(5000)] {
            let r = parse_saved(src);
            assert!(r.iter().all(|r| r.addons.iter().all(|a| a.1.is_finite() && a.1 < 1e6)));
        }
        // Frame counts that would overflow the sums are rejected.
        let big = format!("\"FXP1;1;2;{0};4;1;a=1:1:1\" \"FXP1;1;2;{0};4;1;a=1:1:1\"", u64::MAX);
        assert!(parse_saved(&big).is_empty());
        // A repeated name counts once; text-direction characters are dropped.
        let r = parse_saved("\"FXP1;1;2;10;1;1;X=1:1:1;X=5:5:5;\u{202E}Evil=1:1:1\"");
        assert_eq!(r[0].addons.len(), 2);
        assert_eq!(r[0].addons[0].1, 1.0);
        assert_eq!(r[0].addons[1].0, "Evil");
    }

    #[test]
    fn reads_saved_variables_from_every_account() {
        let ed = tmp("read");
        for (acc, rec) in [("111#1", "FXP1;1000;1600;600;6.0;1;A=1.0:2.0:0.0"), ("222#1", "FXP1;1100;1500;600;6.0;1;B=0.5:1.0:0.0")] {
            let sv = ed.join("WTF").join("Account").join(acc).join("SavedVariables");
            std::fs::create_dir_all(&sv).unwrap();
            std::fs::write(sv.join("FXLauncher.lua"), format!("FXLauncherDB = {{ [\"s\"] = {{ \"{rec}\" }} }}")).unwrap();
        }
        let (s, places) = session(&item(&ed), 900, 2000, 1000, 600);
        let s = s.unwrap();
        assert!(places.is_empty());
        // Both folders were read; the later record covers the whole run.
        assert_eq!(s.loads, 2);
        assert_eq!(s.addons.len(), 1);
        assert_eq!(s.addons[0].name, "A");
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("111") && !json.contains("222"), "account names must not leak: {json}");
        let _ = std::fs::remove_dir_all(ed.parent().unwrap());
    }
}
