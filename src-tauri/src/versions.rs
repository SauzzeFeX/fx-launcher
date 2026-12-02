//! Game versions and update checks.
//!
//! * Versions: Battle.net installs several editions of a game into one
//!   folder (World of Warcraft: `_retail_`, `_classic_`, `_classic_era_`...).
//!   Each edition folder has a `.flavor.info` naming its product code. They're
//!   discovered from disk, so new editions show up without code changes.
//! * Updates: Battle.net games are compared with Blizzard's public version
//!   server (only the product code is sent). Steam games use Steam's own
//!   "update queued" flag from the local manifest; no network.
//!
//! Anything that can't be checked is "unknown", never "up to date".

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::models::Item;
use crate::scanners::{steam, vdf};
use crate::AppState;

// ---------------------------------------------------------------- types --

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Variant {
    pub product: String,
    pub name: String,
    pub version: Option<String>,
    pub selected: bool,
    /// Newer version on Blizzard's server, when one is known.
    pub update_to: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    /// "battlenet" | "steam"
    pub store: String,
    pub latest: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ItemInfo {
    pub item_id: i64,
    /// Installed version of what Play starts.
    pub version: Option<String>,
    /// Editions found in the install folder (empty for single-edition games).
    pub variants: Vec<Variant>,
    /// Update pending for what Play starts.
    pub update: Option<Update>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAlert {
    pub item_id: i64,
    pub game: String,
    pub store: String,
    pub latest: Option<String>,
}

// ------------------------------------------------------ .build.info etc --

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BuildRow {
    pub branch: String,
    pub active: bool,
    pub build_key: String,
    pub version: String,
    pub product: String,
}

/// Parses Blizzard's pipe-separated tables (`Name!TYPE:n|...` header).
fn table(src: &str) -> Vec<HashMap<String, String>> {
    let mut lines = src.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("##"));
    let Some(header) = lines.next() else { return Vec::new() };
    let cols: Vec<String> = header.split('|').map(|c| c.split('!').next().unwrap_or("").to_ascii_lowercase()).collect();
    lines
        .map(|l| cols.iter().cloned().zip(l.split('|').map(str::to_string)).collect())
        .collect()
}

pub fn parse_build_info(src: &str) -> Vec<BuildRow> {
    table(src)
        .into_iter()
        .map(|r| {
            let g = |k: &str| r.get(k).cloned().unwrap_or_default();
            BuildRow { branch: g("branch"), active: g("active") == "1", build_key: g("build key"), version: g("version"), product: g("product") }
        })
        .collect()
}

pub(crate) fn build_rows(dir: &Path) -> Vec<BuildRow> {
    std::fs::read_to_string(dir.join(".build.info")).map(|s| parse_build_info(&s)).unwrap_or_default()
}

pub(crate) fn flavor_product(dir: &Path) -> Option<String> {
    let src = std::fs::read_to_string(dir.join(".flavor.info")).ok()?;
    let p = src.lines().map(str::trim).filter(|l| !l.is_empty()).nth(1)?.to_ascii_lowercase();
    valid_code(&p).then_some(p)
}

fn valid_code(p: &str) -> bool {
    !p.is_empty() && p.len() <= 40 && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

// ------------------------------------------------------------ product.db --

fn varint(b: &[u8], i: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *b.get(*i)?;
        *i += 1;
        v |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

/// Length-delimited fields of one protobuf message: (field number, bytes).
fn pb_fields(b: &[u8]) -> Option<Vec<(u64, &[u8])>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let key = varint(b, &mut i)?;
        match key & 7 {
            0 => {
                varint(b, &mut i)?;
            }
            1 => i = i.checked_add(8)?,
            5 => i = i.checked_add(4)?,
            2 => {
                let len = usize::try_from(varint(b, &mut i)?).ok()?;
                let end = i.checked_add(len).filter(|e| *e <= b.len())?;
                out.push((key >> 3, &b[i..end]));
                i = end;
            }
            _ => return None,
        }
    }
    (i == b.len()).then_some(out)
}

/// Battle.net's install list (`product.db`): (product code, install folder).
/// Any decoding problem returns what was read so far; callers treat a
/// missing entry as "unknown".
pub fn parse_product_db(b: &[u8]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (f, inst) in pb_fields(b).unwrap_or_default() {
        if f != 1 {
            continue;
        }
        let Some(fields) = pb_fields(inst) else { continue };
        let s = |n: u64| fields.iter().find(|(k, _)| *k == n).and_then(|(_, v)| std::str::from_utf8(v).ok());
        let code = s(2).map(str::to_ascii_lowercase);
        let path = fields
            .iter()
            .find(|(k, _)| *k == 3)
            .and_then(|(_, v)| pb_fields(v))
            .and_then(|st| st.iter().find(|(k, _)| *k == 1).and_then(|(_, v)| std::str::from_utf8(v).ok()).map(str::to_string));
        if let (Some(code), Some(path)) = (code, path) {
            if valid_code(&code) {
                out.push((code, path));
            }
        }
    }
    out
}

fn product_db() -> Vec<(String, String)> {
    let base = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    std::fs::read(base.join(r"Battle.net\Agent\product.db")).map(|b| parse_product_db(&b)).unwrap_or_default()
}

fn norm(p: &str) -> String {
    p.replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase()
}

// -------------------------------------------------------------- variants --

/// Friendly names, in the order they're listed. Unknown codes are named
/// from their folder and listed after these.
const NAMES: &[(&str, &str)] = &[
    ("wow", "Retail"),
    ("wow_classic", "Classic"),
    ("wow_anniversary", "Classic Anniversary"),
    ("wow_classic_era", "Classic Era"),
    ("wow_beta", "Beta"),
    ("wow_classic_beta", "Classic Beta"),
    ("wowt", "Public Test Realm"),
    ("wowxptr", "Public Test Realm 2"),
    ("wow_classic_ptr", "Classic PTR"),
    ("wow_classic_era_ptr", "Classic Era PTR"),
];

fn folder_name(dir: &Path) -> String {
    let raw = dir.file_name().map(|n| n.to_string_lossy().trim_matches('_').replace('_', " ")).unwrap_or_default();
    let mut words: Vec<String> = raw
        .split_whitespace()
        .map(|w| match w.to_ascii_lowercase().as_str() {
            "ptr" | "xptr" => w.to_ascii_uppercase(),
            _ => {
                let mut c = w.chars();
                c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
            }
        })
        .collect();
    if words.is_empty() {
        words.push("Edition".into());
    }
    words.join(" ")
}

/// The game program inside an edition folder. Blizzard's known program
/// names win; otherwise the largest .exe that isn't a crash reporter,
/// launcher or updater.
fn main_exe(dir: &Path) -> Option<PathBuf> {
    const KNOWN: &[&str] = &["wow.exe", "wowclassic.exe", "wowt.exe", "wowb.exe", "wowclassict.exe", "wowclassicb.exe"];
    const SKIP: &[&str] = &["error", "crash", "launcher", "update", "uninstall", "repair", "helper", "report"];
    let exes: Vec<(String, u64, PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_name()?.to_string_lossy().to_ascii_lowercase();
            let len = e.metadata().ok().filter(|m| m.is_file())?.len();
            (name.ends_with(".exe") && !SKIP.iter().any(|s| name.contains(s))).then_some((name, len, p))
        })
        .collect();
    if let Some(k) = KNOWN.iter().find_map(|k| exes.iter().find(|(n, _, _)| n == k)) {
        return Some(k.2.clone());
    }
    exes.into_iter().max_by_key(|(_, len, _)| *len).map(|(_, _, p)| p)
}

struct Edition {
    product: String,
    name: String,
    dir: PathBuf,
    exe: PathBuf,
}

fn editions(install_dir: &Path) -> Vec<Edition> {
    let Ok(rd) = std::fs::read_dir(install_dir) else { return Vec::new() };
    let mut out: Vec<Edition> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('_')))
        .filter_map(|dir| {
            let product = flavor_product(&dir)?;
            let exe = main_exe(&dir)?;
            let name = NAMES.iter().find(|(c, _)| *c == product).map(|(_, n)| n.to_string()).unwrap_or_else(|| folder_name(&dir));
            Some(Edition { product, name, dir, exe })
        })
        .collect();
    let rank = |p: &str| NAMES.iter().position(|(c, _)| *c == p).unwrap_or(NAMES.len());
    out.sort_by(|a, b| rank(&a.product).cmp(&rank(&b.product)).then_with(|| a.name.cmp(&b.name)));
    out
}

fn is_in(path: Option<&str>, dir: &Path) -> bool {
    path.is_some_and(|p| Path::new(p).parent().is_some_and(|d| norm(&d.to_string_lossy()) == norm(&dir.to_string_lossy())))
}

/// A working folder that pointed at an edition folder would start another
/// edition in the wrong place, so it's reset (Some(None)). A custom folder
/// is kept (None).
fn reset_workdir(item: &Item, all: &[Edition]) -> Option<Option<String>> {
    match item.working_dir.as_deref() {
        Some(w) if all.iter().any(|e| norm(w) == norm(&e.dir.to_string_lossy())) => Some(None),
        _ => None,
    }
}

/// Switches `item` to edition `product`. Returns the new exe path and the
/// working folder to store (None = leave as is).
pub fn switch_target(item: &Item, product: &str) -> Result<(String, Option<Option<String>>), String> {
    let dir = item.install_dir.as_deref().ok_or("This game has no install folder set.")?;
    let all = editions(Path::new(dir));
    let ed = all.iter().find(|e| e.product == product).ok_or("That version isn't installed any more. Install it from Battle.net, then try again.")?;
    Ok((ed.exe.to_string_lossy().to_string(), reset_workdir(item, &all)))
}

/// When the selected edition's program is gone (uninstalled), picks the
/// first installed one. Returns (new path, working folder change, name).
/// Only for items whose program sat in an edition folder of the install.
pub fn repair_target(item: &Item) -> Option<(String, Option<Option<String>>, String)> {
    let path = item.path.as_deref()?;
    if item.source != "battlenet" || Path::new(path).exists() {
        return None;
    }
    let install = Path::new(item.install_dir.as_deref()?);
    let parent = Path::new(path).parent()?;
    if norm(&parent.parent()?.to_string_lossy()) != norm(&install.to_string_lossy()) || !parent.file_name()?.to_string_lossy().starts_with('_') {
        return None;
    }
    let all = editions(install);
    let ed = all.first()?;
    Some((ed.exe.to_string_lossy().to_string(), reset_workdir(item, &all), ed.name.clone()))
}

// --------------------------------------------------------------- updates --

#[derive(Debug, Clone, PartialEq)]
pub struct Remote {
    pub region: String,
    pub build_config: String,
    pub build_id: u64,
    pub version: String,
}

pub fn parse_versions(src: &str) -> Vec<Remote> {
    table(src)
        .into_iter()
        .filter_map(|r| {
            Some(Remote {
                region: r.get("region")?.to_ascii_lowercase(),
                build_config: r.get("buildconfig")?.to_ascii_lowercase(),
                build_id: r.get("buildid")?.trim().parse().ok()?,
                version: r.get("versionsname").cloned().unwrap_or_default(),
            })
        })
        .collect()
}

/// Some(latest) when the server has a newer build than `local`; None when
/// up to date or it can't be told.
pub fn newer(local: &BuildRow, remote: &[Remote]) -> Option<String> {
    let region = if local.branch.is_empty() { "us".to_string() } else { local.branch.to_ascii_lowercase() };
    let r = remote.iter().find(|r| r.region == region)?;
    if r.build_config.eq_ignore_ascii_case(&local.build_key) {
        return None;
    }
    let local_build: u64 = local.version.rsplit('.').next()?.trim().parse().ok()?;
    (r.build_id > local_build).then(|| r.version.clone())
}

struct Cache {
    at: Option<Instant>,
    remote: HashMap<String, Vec<Remote>>,
}

static CACHE: std::sync::LazyLock<Mutex<Cache>> = std::sync::LazyLock::new(|| Mutex::new(Cache { at: None, remote: HashMap::new() }));
static CHECKING: Mutex<()> = Mutex::new(());
const REFRESH: Duration = Duration::from_secs(2 * 3600);

/// Product codes and rows to compare for one Battle.net item.
fn bnet_rows(item: &Item, pdb: &[(String, String)]) -> Vec<BuildRow> {
    let Some(dir) = item.install_dir.as_deref() else { return Vec::new() };
    let fallback = pdb.iter().find(|(_, p)| norm(p) == norm(dir)).map(|(c, _)| c.clone());
    build_rows(Path::new(dir))
        .into_iter()
        .filter(|r| r.active)
        .filter_map(|mut r| {
            if r.product.is_empty() {
                r.product = fallback.clone()?;
            }
            valid_code(&r.product).then_some(r)
        })
        .collect()
}

fn steam_update_queued(libs: &[PathBuf], appid: u32) -> bool {
    // StateFlags: 2 update required, 256 running, 512 paused, 1024 started.
    const PENDING: u64 = 2 | 256 | 512 | 1024;
    for lib in libs {
        let p = lib.join("steamapps").join(format!("appmanifest_{appid}.acf"));
        if let Ok(src) = std::fs::read_to_string(&p) {
            let v = vdf::parse(&src);
            let flags = v.get("AppState").and_then(|a| a.str("StateFlags")).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            return flags & PENDING != 0;
        }
    }
    false
}

/// Local facts plus whatever the last server check found. No network.
pub fn info(items: &[Item]) -> Vec<ItemInfo> {
    let pdb = product_db();
    // Steam's library list is read once, not once per game.
    let steam_libs: Vec<PathBuf> = if items.iter().any(|i| i.source == "steam" && !i.hidden) {
        steam::steam_root().map(|r| steam::library_dirs(&r)).unwrap_or_default()
    } else {
        Vec::new()
    };
    let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    items
        .iter()
        .filter(|i| !i.hidden)
        .filter_map(|item| match item.source.as_str() {
            "battlenet" => {
                let rows = bnet_rows(item, &pdb);
                let upd = |p: &str| rows.iter().find(|r| r.product == p).and_then(|r| newer(r, cache.remote.get(p)?));
                let ver = |p: &str| rows.iter().find(|r| r.product == p).map(|r| r.version.clone()).filter(|v| !v.is_empty());
                let eds = item.install_dir.as_deref().map(|d| editions(Path::new(d))).unwrap_or_default();
                let variants: Vec<Variant> = eds
                    .iter()
                    .map(|e| Variant {
                        product: e.product.clone(),
                        name: e.name.clone(),
                        version: ver(&e.product),
                        selected: is_in(item.path.as_deref(), &e.dir),
                        update_to: upd(&e.product),
                    })
                    .collect();
                // What Play starts: the selected edition, or the item's only product.
                let current = match variants.iter().find(|v| v.selected) {
                    Some(v) => Some(v.product.clone()),
                    None if variants.is_empty() => rows.first().map(|r| r.product.clone()),
                    None => None,
                };
                let version = current.as_deref().and_then(ver);
                let update = current.as_deref().and_then(upd).map(|l| Update { store: "battlenet".into(), latest: Some(l) });
                (version.is_some() || !variants.is_empty()).then(|| ItemInfo { item_id: item.id, version, variants, update })
            }
            "steam" => {
                let appid = item.steam_appid?;
                steam_update_queued(&steam_libs, appid).then(|| ItemInfo {
                    item_id: item.id,
                    version: None,
                    variants: Vec::new(),
                    update: Some(Update { store: "steam".into(), latest: None }),
                })
            }
            _ => None,
        })
        .collect()
}

async fn fetch(client: &reqwest::Client, product: &str) -> Option<Vec<Remote>> {
    if !valid_code(product) {
        return None;
    }
    let url = format!("https://us.version.battle.net/v2/products/{product}/versions");
    let resp = client.get(url).send().await.ok()?.error_for_status().ok()?;
    let bytes = crate::artwork::read_capped(resp, 1 << 20).await.ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let rows = parse_versions(&text);
    (!rows.is_empty()).then_some(rows)
}

/// Asks Blizzard's version server about every installed Battle.net product,
/// all at once. Failures leave that product unknown (the previous answer is
/// kept). Returns (products asked, products that failed).
fn refresh(items: &[Item]) -> (usize, usize) {
    let pdb = product_db();
    let products: HashSet<String> = items
        .iter()
        .filter(|i| i.source == "battlenet" && !i.hidden)
        .flat_map(|i| bnet_rows(i, &pdb).into_iter().map(|r| r.product))
        .collect();
    if products.is_empty() {
        return (0, 0);
    }
    let asked = products.len();
    let Ok(client) = reqwest::Client::builder().timeout(Duration::from_secs(10)).user_agent("FXLauncher").build() else { return (asked, asked) };
    let fetched: HashMap<String, Vec<Remote>> = tauri::async_runtime::block_on(async {
        let jobs: Vec<_> = products
            .into_iter()
            .map(|p| {
                let client = client.clone();
                tauri::async_runtime::spawn(async move { (fetch(&client, &p).await, p) })
            })
            .collect();
        let mut out = HashMap::new();
        for j in jobs {
            if let Ok((Some(rows), p)) = j.await {
                out.insert(p, rows);
            }
        }
        out
    });
    let failed = asked - fetched.len();
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    // Only a check that got answers counts; an offline start retries on the
    // next pass instead of waiting hours.
    if !fetched.is_empty() {
        cache.at = Some(Instant::now());
    }
    cache.remote.extend(fetched);
    (asked, failed)
}

/// Forgets server answers (update checks turned off).
pub fn clear() {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.at = None;
    cache.remote.clear();
}

const PREFIX: &str = "update_alerted:";

/// Alert-key prefixes for games whose update state is known right now.
fn known_prefixes(items: &[Item]) -> Vec<String> {
    let pdb = product_db();
    let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let mut known = Vec::new();
    for item in items {
        match item.source.as_str() {
            "steam" => known.push(format!("{PREFIX}{}::", item.id)),
            "battlenet" => {
                for r in bnet_rows(item, &pdb).into_iter().filter(|r| cache.remote.contains_key(&r.product)) {
                    known.push(format!("{PREFIX}{}:{}:", item.id, r.product));
                    // Single-edition games are keyed without a product.
                    known.push(format!("{PREFIX}{}::", item.id));
                }
            }
            _ => {}
        }
    }
    known
}

/// Updates not alerted before (per game, edition and version), marking
/// them as alerted. Also forgets alerts that no longer apply, so a later
/// update of the same game alerts again; only for games in `known`, so a
/// failed check never causes a repeat alert.
fn new_alerts(db: &crate::db::Db, items: &[Item], infos: &[ItemInfo], known: &[String]) -> Vec<UpdateAlert> {
    let mut live = HashSet::new();
    let mut out = Vec::new();
    for inf in infos {
        let Some(item) = items.iter().find(|i| i.id == inf.item_id) else { continue };
        let mut pending: Vec<(String, String, Option<String>, String)> = inf
            .variants
            .iter()
            .filter_map(|v| v.update_to.clone().map(|l| (v.product.clone(), format!("{} ({})", item.name, v.name), Some(l), "battlenet".to_string())))
            .collect();
        if inf.variants.is_empty() {
            if let Some(u) = &inf.update {
                pending.push((String::new(), item.name.clone(), u.latest.clone(), u.store.clone()));
            }
        }
        for (product, game, latest, store) in pending {
            let key = format!("{PREFIX}{}:{product}:{}", item.id, latest.clone().unwrap_or_default());
            live.insert(key.clone());
            if db.get_setting(&key).ok().flatten().is_none() {
                let _ = db.set_setting(&key, "1");
                out.push(UpdateAlert { item_id: item.id, game, store, latest });
            }
        }
    }
    let exists = |k: &str| items.iter().any(|i| k.starts_with(&format!("{PREFIX}{}:", i.id)));
    for (k, _) in db.settings_with_prefix(PREFIX).unwrap_or_default() {
        if !live.contains(&k) && (!exists(&k) || known.iter().any(|p| k.starts_with(p))) {
            let _ = db.delete_setting(&k);
        }
    }
    out
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckResult {
    pub info: Vec<ItemInfo>,
    /// Update checks are turned on in Settings.
    pub enabled: bool,
    /// Battle.net products asked about / not answered this time.
    pub asked: usize,
    pub failed: usize,
}

/// Runs a check now (when `force` or the last one is stale), emits fresh
/// info and alerts, and returns what happened. One check at a time.
pub fn check(app: &AppHandle, force: bool) -> CheckResult {
    let _one = CHECKING.lock().unwrap_or_else(|e| e.into_inner());
    let st = app.state::<AppState>();
    let items = st.db.list_items().unwrap_or_default();
    let enabled = st.db.app_settings().check_for_updates;
    let (mut asked, mut failed) = (0, 0);
    if enabled {
        let stale = CACHE.lock().unwrap_or_else(|e| e.into_inner()).at.is_none_or(|t| t.elapsed() >= REFRESH);
        if force || stale {
            (asked, failed) = refresh(&items);
        }
    } else {
        clear();
    }
    let infos = info(&items);
    let _ = app.emit("game-info", &infos);
    if enabled {
        let alerts = new_alerts(&st.db, &items, &infos, &known_prefixes(&items));
        if !alerts.is_empty() {
            let _ = app.emit("game-updates", &alerts);
        }
    }
    CheckResult { info: infos, enabled, asked, failed }
}

/// Background checks: shortly after startup, then every couple of hours.
pub fn spawn(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(20));
        loop {
            check(&app, false);
            std::thread::sleep(Duration::from_secs(15 * 60));
        }
    });
}

/// Opens the store that installs updates for `item`.
pub fn open_store(item: &Item) -> Result<(), String> {
    match item.source.as_str() {
        "steam" => crate::win::shell_open("steam://open/downloads", None, None).map_err(|e| e.to_string()),
        "battlenet" => {
            let exe = bnet_exe().ok_or("Battle.net doesn't seem to be installed.")?;
            crate::win::shell_open(&exe.to_string_lossy(), None, None).map_err(|e| e.to_string())
        }
        _ => Err("This game's store isn't supported for updates.".into()),
    }
}

/// Battle.net program ids for products whose own exe doesn't start the game:
/// run directly, it only opens Battle.net with the game selected. The ids are
/// case sensitive and match Battle.net's own logs ("Game Family Added: id=").
/// WoW's exe starts the game itself, so it isn't listed.
const PROGRAM_IDS: &[(&str, &str)] = &[("fenris", "Fen"), ("pro", "Pro")];

/// The Battle.net program id that starts `item`, given its installed product
/// codes. Items with their own arguments keep their direct launch, since
/// Battle.net's launch command can't pass them on.
fn bnet_program(item: &Item, products: &[String]) -> Option<&'static str> {
    if item.source != "battlenet" || item.launch_uri.is_some() || item.args.as_deref().is_some_and(|a| !a.trim().is_empty()) {
        return None;
    }
    products.iter().find_map(|p| PROGRAM_IDS.iter().find(|(code, _)| code == p).map(|(_, id)| *id))
}

/// Battle.net and the program id to ask it to launch, for games whose exe
/// only opens Battle.net. Battle.net then starts the game without a Play click.
pub fn bnet_launch(item: &Item) -> Option<(PathBuf, &'static str)> {
    if item.source != "battlenet" {
        return None;
    }
    let products: Vec<String> = bnet_rows(item, &product_db()).into_iter().map(|r| r.product).collect();
    let id = bnet_program(item, &products)?;
    Some((bnet_exe()?, id))
}

fn bnet_exe() -> Option<PathBuf> {
    let pdb = product_db();
    pdb.iter()
        .filter(|(c, _)| c == "bna" || c == "battle.net")
        .map(|(_, p)| PathBuf::from(p.replace('/', "\\")))
        // A local drive folder only: no network shares or relative paths.
        .filter(|d| {
            let s = d.to_string_lossy();
            let b = s.as_bytes();
            b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' && !s.contains("..")
        })
        .map(|d| d.join("Battle.net.exe"))
        .chain(
            ["ProgramFiles(x86)", "ProgramFiles"]
                .iter()
                .filter_map(|v| std::env::var_os(v))
                .map(|d| PathBuf::from(d).join(r"Battle.net\Battle.net.exe")),
        )
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILD_INFO: &str = "Branch!STRING:0|Active!DEC:1|Build Key!HEX:16|CDN Key!HEX:16|Version!STRING:0|Product!STRING:0\n\
        us|1|505802ef9c3ac9cfbaea9006ce9e464c|bc77|12.1.5.70961|wow\n\
        eu|1|aaaa|bbbb|1.15.9.70576|wow_classic_era\n";

    #[test]
    fn parses_build_info() {
        let r = parse_build_info(BUILD_INFO);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0], BuildRow { branch: "us".into(), active: true, build_key: "505802ef9c3ac9cfbaea9006ce9e464c".into(), version: "12.1.5.70961".into(), product: "wow".into() });
        assert_eq!(r[1].product, "wow_classic_era");
    }

    const VERSIONS: &str = "Region!STRING:0|BuildConfig!HEX:16|CDNConfig!HEX:16|KeyRing!HEX:16|BuildId!DEC:4|VersionsName!String:0|ProductConfig!HEX:16\n\
        ## seqn = 1\n\
        us|505802ef9c3ac9cfbaea9006ce9e464c|x||70961|12.1.5.70961|y\n\
        eu|ffff|x||71200|12.1.7.71200|y\n";

    #[test]
    fn compares_with_server() {
        let remote = parse_versions(VERSIONS);
        assert_eq!(remote.len(), 2);
        let mut local = parse_build_info(BUILD_INFO).remove(0);
        // Same build: up to date.
        assert_eq!(newer(&local, &remote), None);
        // Other region has a newer build.
        local.branch = "eu".into();
        assert_eq!(newer(&local, &remote).as_deref(), Some("12.1.7.71200"));
        // Local newer than server (test realm etc.): not an update.
        local.version = "12.2.0.72000".into();
        assert_eq!(newer(&local, &remote), None);
        // Region missing or garbage: unknown, not "update".
        local.branch = "kr".into();
        assert_eq!(newer(&local, &remote), None);
        assert!(parse_versions("<html>error</html>").is_empty());
    }

    fn pb_len(field: u64, data: &[u8]) -> Vec<u8> {
        let mut v = vec![((field << 3) | 2) as u8];
        let mut n = data.len();
        loop {
            let b = (n & 0x7f) as u8;
            n >>= 7;
            if n == 0 {
                v.push(b);
                break;
            }
            v.push(b | 0x80);
        }
        v.extend_from_slice(data);
        v
    }

    #[test]
    fn decodes_product_db() {
        let settings = pb_len(1, b"C:/Program Files (x86)/World of Warcraft");
        let mut inst = pb_len(1, b"wow");
        inst.extend(pb_len(2, b"wow"));
        inst.extend(pb_len(3, &settings));
        inst.extend([0x20, 0x01]); // a varint field to skip
        let mut db = pb_len(1, &inst);
        db.extend(pb_len(1, &[0xff])); // junk entry is skipped
        let got = parse_product_db(&db);
        assert_eq!(got, vec![("wow".to_string(), "C:/Program Files (x86)/World of Warcraft".to_string())]);
        assert!(parse_product_db(&[0xff, 0xff, 0xff]).is_empty());
    }

    #[test]
    fn reads_real_product_db_if_present() {
        // Read-only sanity check against this PC's Battle.net, when installed.
        for (code, path) in product_db() {
            assert!(valid_code(&code), "{code}");
            assert!(path.contains(':'), "{path}");
        }
    }

    fn fixture() -> PathBuf {
        let d = std::env::temp_dir().join(format!("fxl-versions-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&d);
        let ed = |folder: &str, code: &str, exes: &[(&str, usize)]| {
            let p = d.join(folder);
            std::fs::create_dir_all(&p).unwrap();
            if !code.is_empty() {
                std::fs::write(p.join(".flavor.info"), format!("Product Flavor!STRING:0\n{code}\n")).unwrap();
            }
            for (n, size) in exes {
                std::fs::write(p.join(n), vec![0u8; *size]).unwrap();
            }
        };
        ed("_retail_", "wow", &[("Wow.exe", 300), ("BlizzardError.exe", 900)]);
        ed("_classic_era_", "wow_classic_era", &[("WowClassic.exe", 200)]);
        ed("_forever_", "wow_forever", &[("WowForever.exe", 200)]);
        ed("_classic_", "wow_classic", &[]); // leftover folder, not installed
        ed("_junk_", "", &[("x.exe", 10)]); // no .flavor.info
        std::fs::write(d.join(".build.info"), BUILD_INFO).unwrap();
        d
    }

    fn item(dir: &Path, exe: &str) -> Item {
        Item {
            id: 7,
            name: "World of Warcraft".into(),
            kind: "game".into(),
            source: "battlenet".into(),
            path: Some(dir.join(exe).to_string_lossy().to_string()),
            launch_uri: None,
            args: None,
            working_dir: Some(dir.join("_retail_").to_string_lossy().to_string()),
            install_dir: Some(dir.to_string_lossy().to_string()),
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
    fn launches_through_battle_net_only_where_the_exe_cant() {
        let mut it = item(Path::new(r"D:\Games\Northwind"), "Northwind.exe");
        let codes = |c: &[&str]| c.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // Diablo IV and Overwatch: exact, case-sensitive program ids.
        assert_eq!(bnet_program(&it, &codes(&["fenris"])), Some("Fen"));
        assert_eq!(bnet_program(&it, &codes(&["pro"])), Some("Pro"));
        // WoW's own exe starts the game; unknown products keep the direct launch.
        assert_eq!(bnet_program(&it, &codes(&["wow", "wow_classic"])), None);
        assert_eq!(bnet_program(&it, &[]), None);
        // The item's own arguments can't go through Battle.net: keep them.
        it.args = Some("-dx12".into());
        assert_eq!(bnet_program(&it, &codes(&["fenris"])), None);
        it.args = Some("  ".into());
        assert_eq!(bnet_program(&it, &codes(&["fenris"])), Some("Fen"));
        // Other stores never go through Battle.net.
        it.source = "steam".into();
        assert_eq!(bnet_program(&it, &codes(&["fenris"])), None);
    }

    #[test]
    fn finds_editions_and_switches() {
        let d = fixture();
        let it = item(&d, r"_retail_\Wow.exe");
        let inf = info(std::slice::from_ref(&it));
        assert_eq!(inf.len(), 1);
        let names: Vec<_> = inf[0].variants.iter().map(|v| (v.name.as_str(), v.selected)).collect();
        // Known names first in fixed order; unknown named from its folder;
        // folders without a program or .flavor.info are left out.
        assert_eq!(names, vec![("Retail", true), ("Classic Era", false), ("Forever", false)]);
        assert_eq!(inf[0].version.as_deref(), Some("12.1.5.70961"));
        assert_eq!(inf[0].variants[1].version.as_deref(), Some("1.15.9.70576"));
        assert_eq!(inf[0].variants[2].version, None);

        // Switching picks the edition's game program, not the crash reporter,
        // and resets a working folder that pointed at the old edition.
        let (path, wd) = switch_target(&it, "wow_classic_era").unwrap();
        assert!(path.ends_with(r"_classic_era_\WowClassic.exe"), "{path}");
        assert_eq!(wd, Some(None));
        assert!(switch_target(&it, "wow_classic").is_err());
        let (path, _) = switch_target(&it, "wow").unwrap();
        assert!(path.ends_with(r"_retail_\Wow.exe"));

        // Selected edition uninstalled: fall back to the first installed one.
        let gone = item(&d, r"_classic_\WowClassic.exe");
        let (p, wd, name) = repair_target(&gone).unwrap();
        assert!(p.ends_with(r"_retail_\Wow.exe") && name == "Retail");
        assert_eq!(wd, Some(None));
        assert!(repair_target(&it).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn alerts_once_and_survive_failed_checks() {
        let db = crate::db::Db::open_in_memory().unwrap();
        let d = std::env::temp_dir();
        let it = item(&d, "x.exe");
        let with = |latest: Option<&str>| {
            vec![ItemInfo {
                item_id: 7,
                version: Some("1.0.0.1".into()),
                variants: vec![Variant { product: "wow".into(), name: "Retail".into(), version: None, selected: true, update_to: latest.map(String::from) }],
                update: None,
            }]
        };
        let items = std::slice::from_ref(&it);
        let known = vec![format!("{PREFIX}7:wow:")];
        assert_eq!(new_alerts(&db, items, &with(Some("1.0.0.2")), &known).len(), 1);
        // Same update again: no repeat.
        assert!(new_alerts(&db, items, &with(Some("1.0.0.2")), &known).is_empty());
        // Check failed (state unknown): the alert record is kept...
        assert!(new_alerts(&db, items, &with(None), &[]).is_empty());
        assert!(new_alerts(&db, items, &with(Some("1.0.0.2")), &known).is_empty());
        // ...but once known up to date it's forgotten, and the next update alerts.
        assert!(new_alerts(&db, items, &with(None), &known).is_empty());
        assert_eq!(db.settings_with_prefix(PREFIX).unwrap().len(), 0);
        assert_eq!(new_alerts(&db, items, &with(Some("1.0.0.3")), &known)[0].latest.as_deref(), Some("1.0.0.3"));
        // A removed game's alerts are cleaned up.
        assert!(new_alerts(&db, &[], &[], &[]).is_empty());
        assert_eq!(db.settings_with_prefix(PREFIX).unwrap().len(), 0);
    }

    #[test]
    fn prefers_known_program_name() {
        let d = std::env::temp_dir().join(format!("fxl-exe-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("Wow.exe"), b"small").unwrap();
        std::fs::write(d.join("BlizzardBrowser.exe"), vec![0u8; 4096]).unwrap();
        assert!(main_exe(&d).unwrap().ends_with("Wow.exe"));
        std::fs::remove_file(d.join("Wow.exe")).unwrap();
        assert!(main_exe(&d).unwrap().ends_with("BlizzardBrowser.exe"));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn names_unknown_folders() {
        assert_eq!(folder_name(Path::new(r"C:\x\_forever_")), "Forever");
        assert_eq!(folder_name(Path::new(r"C:\x\_classic_xptr_")), "Classic XPTR");
    }
}
