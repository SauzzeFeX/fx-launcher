//! Cover art and icon pipeline. Everything is cached under the app data dir
//! so the library renders offline.
//!
//! Covers, in order: Steam's own local cache (no network) -> Steam CDN by
//! AppID -> SteamGridDB (if a key is set) -> Steam store search -> Wikipedia
//! (via Wikidata, only for entries confirmed to be video games). The last two
//! are games only, with a strict name match, so apps never get a random cover.
//!
//! Icons: Steam's per-game .ico -> the item's exe -> the main exe in its
//! install folder, keeping the sharpest one. The UI falls back to a gradient
//! monogram when nothing is found.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde::Deserialize;

use crate::models::{ArtOption, Item};
use crate::scanners::filters::names_match;

const MAX_IMAGE_BYTES: usize = 15 * 1024 * 1024;

/// A new cache file name for an item. The counter keeps two files written in
/// the same millisecond (a cover and wide art, say) from sharing a name.
fn cache_name(id: i64, ext: &str) -> String {
    static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{id}-{millis}-{n}.{ext}")
}

/// Hosts we accept image URLs from (the picker sends URLs back from the UI).
const ALLOWED_HOSTS: &[&str] = &[
    "shared.akamai.steamstatic.com",
    "shared.cloudflare.steamstatic.com",
    "cdn.cloudflare.steamstatic.com",
    "cdn.akamai.steamstatic.com",
    "steamcdn-a.akamaihd.net",
    "cdn2.steamgriddb.com",
    "cdn.steamgriddb.com",
    "upload.wikimedia.org",
];

pub struct Artwork {
    client: reqwest::Client,
    pub art_dir: PathBuf,
    pub icon_dir: PathBuf,
}

#[derive(Deserialize)]
struct StoreSearch {
    #[serde(default)]
    items: Vec<StoreItem>,
}
#[derive(Deserialize)]
struct StoreItem {
    id: u32,
    name: String,
}

#[derive(Deserialize)]
struct SgdbList<T> {
    #[serde(default = "Vec::new")]
    data: Vec<T>,
}
#[derive(Deserialize)]
struct SgdbGame {
    id: u64,
    name: String,
}
#[derive(Deserialize)]
struct SgdbGrid {
    url: String,
    thumb: String,
}

fn steam_cover_urls(appid: u32) -> Vec<String> {
    vec![
        format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{appid}/library_600x900_2x.jpg"),
        format!("https://steamcdn-a.akamaihd.net/steam/apps/{appid}/library_600x900_2x.jpg"),
        format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{appid}/library_600x900.jpg"),
        format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{appid}/header.jpg"),
        format!("https://steamcdn-a.akamaihd.net/steam/apps/{appid}/header.jpg"),
    ]
}

/// Steam's wide library art (1920x620): the art behind a game's page in the Steam library.
fn steam_hero_static_urls(appid: u32) -> Vec<String> {
    vec![
        format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{appid}/library_hero.jpg"),
        format!("https://steamcdn-a.akamaihd.net/steam/apps/{appid}/library_hero.jpg"),
    ]
}

/// Steam's current tall cover. The old unversioned asset paths keep serving
/// whatever art a game launched with (e.g. last season's Diablo IV cover);
/// the store API returns the hashed path of the art Steam shows today.
async fn steam_current_cover(client: &reqwest::Client, appid: u32) -> Option<String> {
    steam_current_asset(client, appid, &["library_capsule_2x", "library_capsule"]).await
}

/// The first of `keys` Steam's store lists for an app, as a checked URL.
async fn steam_current_asset(client: &reqwest::Client, appid: u32, keys: &[&str]) -> Option<String> {
    let input = serde_json::json!({
        "ids": [{ "appid": appid }],
        "context": { "language": "english", "country_code": "US" },
        "data_request": { "include_assets": true }
    })
    .to_string();
    let v: serde_json::Value = client
        .get("https://api.steampowered.com/IStoreBrowseService/GetItems/v1/")
        .query(&[("input_json", input.as_str())])
        .send().await.ok().map(json_capped)?.await?;
    let a = &v["response"]["store_items"][0]["assets"];
    let fmt = a["asset_url_format"].as_str()?;
    let file = keys.iter().find_map(|k| a[*k].as_str())?;
    steam_asset_url(fmt, file)
}

fn steam_asset_url(fmt: &str, file: &str) -> Option<String> {
    let ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "/_.-?=${}".contains(c));
    if !ok(fmt) || !ok(file) || file.contains("..") || !fmt.contains("${FILENAME}") {
        return None;
    }
    let url = format!("https://shared.akamai.steamstatic.com/store_item_assets/{}", fmt.replace("${FILENAME}", file));
    url_allowed(&url).then_some(url)
}

/// Hosts FX calls for lookups (not image downloads).
fn is_api_host(u: &reqwest::Url) -> bool {
    u.scheme() == "https"
        && matches!(
            u.host_str(),
            Some("api.steampowered.com" | "store.steampowered.com" | "www.steamgriddb.com" | "www.wikidata.org" | "en.wikipedia.org")
        )
}

/// Reads a response body, giving up past `max` bytes (a hostile or broken
/// server can't fill memory).
pub async fn read_capped(mut resp: reqwest::Response, max: usize) -> Result<Vec<u8>> {
    if resp.content_length().is_some_and(|l| l as usize > max) {
        return Err(anyhow!("response too large"));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if buf.len() + chunk.len() > max {
            return Err(anyhow!("response too large"));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

async fn json_capped<T: for<'de> Deserialize<'de>>(resp: reqwest::Response) -> Option<T> {
    serde_json::from_slice(&read_capped(resp, 2 << 20).await.ok()?).ok()
}

/// The file must actually be the image type the server claimed.
fn magic_ok(ext: &str, b: &[u8]) -> bool {
    match ext {
        "png" => b.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]),
        "jpg" => b.starts_with(&[0xFF, 0xD8, 0xFF]),
        "webp" => b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP",
        _ => false,
    }
}

pub fn url_allowed(url: &str) -> bool {
    match reqwest::Url::parse(url) {
        Ok(u) => u.scheme() == "https" && u.host_str().is_some_and(|h| ALLOWED_HOSTS.contains(&h)),
        Err(_) => false,
    }
}

impl Artwork {
    pub fn new(data_dir: &Path) -> Result<Self> {
        let art_dir = data_dir.join("artwork");
        let icon_dir = data_dir.join("icons");
        std::fs::create_dir_all(&art_dir)?;
        std::fs::create_dir_all(&icon_dir)?;
        let client = reqwest::Client::builder()
            .user_agent("FXLauncher/0.1 (game launcher; cover art lookup)")
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(8))
            // Never follow a redirect off the allowlisted hosts.
            .redirect(reqwest::redirect::Policy::custom(|a| {
                if a.previous().len() < 5 && url_allowed(a.url().as_str()) || is_api_host(a.url()) {
                    a.follow()
                } else {
                    a.stop()
                }
            }))
            .build()?;
        Ok(Self { client, art_dir, icon_dir })
    }

    /// Downloads an image to `<art_dir>/<id>-<millis>-<n>.<ext>`. Rejects
    /// non-image responses and oversized files.
    async fn download(&self, id: i64, url: &str) -> Result<PathBuf> {
        let resp = self.client.get(url).send().await?;
        if !url_allowed(resp.url().as_str()) {
            return Err(anyhow!("artwork redirected to a host that is not allowed"));
        }
        if !resp.status().is_success() {
            return Err(anyhow!("HTTP {}", resp.status()));
        }
        let ctype = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let ext = match ctype.as_str() {
            t if t.contains("png") => "png",
            t if t.contains("webp") => "webp",
            t if t.contains("jpeg") || t.contains("jpg") => "jpg",
            _ => return Err(anyhow!("not an image: {ctype}")),
        };
        if resp.content_length().is_some_and(|l| l as usize > MAX_IMAGE_BYTES) {
            return Err(anyhow!("image too large"));
        }
        let bytes = read_capped(resp, MAX_IMAGE_BYTES).await?;
        if bytes.len() < 512 || !magic_ok(ext, &bytes) {
            return Err(anyhow!("not a valid image"));
        }
        let dest = self.art_dir.join(cache_name(id, ext));
        tokio::fs::write(&dest, &bytes).await?;
        Ok(dest)
    }

    /// Every cover URL to try for a Steam app, newest art first.
    async fn steam_urls(&self, appid: u32) -> Vec<String> {
        let mut v: Vec<String> = steam_current_cover(&self.client, appid).await.into_iter().collect();
        v.extend(steam_cover_urls(appid));
        v
    }

    async fn first_ok(&self, id: i64, urls: &[String]) -> Option<PathBuf> {
        for u in urls {
            if let Ok(p) = self.download(id, u).await {
                return Some(p);
            }
        }
        None
    }

    /// Finds a Steam AppID for a non-Steam game by exact-ish title match.
    async fn steam_search(&self, name: &str) -> Option<u32> {
        let resp = self
            .client
            .get("https://store.steampowered.com/api/storesearch/")
            .query(&[("term", name), ("l", "english"), ("cc", "US")])
            .send()
            .await
            .ok()?;
        let res: StoreSearch = json_capped(resp).await?;
        res.items.into_iter().find(|i| names_match(&i.name, name)).map(|i| i.id)
    }

    async fn sgdb_get<T: for<'de> Deserialize<'de>>(&self, key: &str, path: &str) -> Option<Vec<T>> {
        let resp = self
            .client
            .get(format!("https://www.steamgriddb.com/api/v2/{path}"))
            .bearer_auth(key)
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        json_capped::<SgdbList<T>>(resp).await.map(|l| l.data)
    }

    /// SteamGridDB vertical grids. `strict` requires a confident title match
    /// for name lookups (used for automatic fetching).
    async fn sgdb_grids(&self, key: &str, item: &Item, strict: bool) -> Vec<SgdbGrid> {
        self.sgdb_art(key, item, strict, "grids", "?dimensions=600x900").await
    }

    /// SteamGridDB wide heroes (the art behind a game's library page).
    async fn sgdb_heroes(&self, key: &str, item: &Item) -> Vec<SgdbGrid> {
        self.sgdb_art(key, item, true, "heroes", "").await
    }

    async fn sgdb_art(&self, key: &str, item: &Item, strict: bool, what: &str, query: &str) -> Vec<SgdbGrid> {
        if key.trim().is_empty() {
            return Vec::new();
        }
        if let Some(appid) = item.steam_appid {
            if let Some(g) = self.sgdb_get::<SgdbGrid>(key, &format!("{what}/steam/{appid}{query}")).await {
                if !g.is_empty() {
                    return g;
                }
            }
        }
        let term: String = url_escape(&item.name);
        let Some(games) = self.sgdb_get::<SgdbGame>(key, &format!("search/autocomplete/{term}")).await else {
            return Vec::new();
        };
        let game = if strict {
            games.into_iter().find(|g| names_match(&g.name, &item.name))
        } else {
            games.into_iter().next()
        };
        let Some(game) = game else { return Vec::new() };
        self.sgdb_get::<SgdbGrid>(key, &format!("{what}/game/{}{query}", game.id))
            .await
            .unwrap_or_default()
    }

    /// Copies Steam's own cached cover for an installed Steam game. Works
    /// offline and is exactly what the Steam client shows. `tall_only` limits
    /// it to the full-size 600x900 art.
    fn steam_local_cover(&self, id: i64, appid: u32, tall_only: bool) -> Option<PathBuf> {
        let mut names = vec!["library_600x900_2x.jpg", "library_600x900.jpg"];
        if !tall_only {
            names.push("library_capsule.jpg");
        }
        self.steam_local(id, appid, &names)
    }

    /// Copies the first of `names` from Steam's library cache for this app.
    fn steam_local(&self, id: i64, appid: u32, names: &[&str]) -> Option<PathBuf> {
        let cache = crate::scanners::steam::steam_root()?.join("appcache").join("librarycache");
        let dir = cache.join(appid.to_string());
        // Newer Steam: <appid>/<name> or <appid>/<hash>/<name>. Older: <appid>_<name>.
        let found = names.iter().find_map(|name| {
            let direct = dir.join(name);
            if direct.is_file() {
                return Some(direct);
            }
            let nested = std::fs::read_dir(&dir)
                .ok()
                .and_then(|rd| rd.flatten().map(|e| e.path().join(name)).find(|p| p.is_file()));
            nested.or_else(|| Some(cache.join(format!("{appid}_{name}"))).filter(|p| p.is_file()))
        })?;
        let len = std::fs::metadata(&found).ok()?.len() as usize;
        if !(2048..=MAX_IMAGE_BYTES).contains(&len) {
            return None; // tiny files are placeholders
        }
        let dest = self.art_dir.join(cache_name(id, "jpg"));
        std::fs::copy(&found, &dest).ok()?;
        Some(dest)
    }

    /// Looks a game up on Wikidata. Only entries that are an instance of
    /// "video game" (Q7889) and whose title matches are accepted. Returns the
    /// Steam AppID Wikidata knows about and the English Wikipedia lead image
    /// (usually the box art).
    async fn wikipedia_game(&self, name: &str) -> Option<(Option<u32>, Option<String>)> {
        let search: serde_json::Value = self
            .client
            .get("https://www.wikidata.org/w/api.php")
            .query(&[("action", "wbsearchentities"), ("search", name), ("language", "en"), ("type", "item"), ("limit", "7"), ("format", "json")])
            .send().await.ok().map(json_capped)?.await?;
        let ids: Vec<String> = search["search"]
            .as_array()?
            .iter()
            .filter(|h| h["label"].as_str().is_some_and(|l| names_match(l, name)))
            .filter_map(|h| h["id"].as_str().map(String::from))
            .collect();
        if ids.is_empty() {
            return None;
        }
        let joined = ids.join("|");
        let ents: serde_json::Value = self
            .client
            .get("https://www.wikidata.org/w/api.php")
            .query(&[("action", "wbgetentities"), ("ids", joined.as_str()), ("props", "claims|sitelinks"), ("sitefilter", "enwiki"), ("format", "json")])
            .send().await.ok().map(json_capped)?.await?;
        let entity = ids.iter().map(|id| &ents["entities"][id]).find(|e| is_video_game(e))?;
        let appid = entity["claims"]["P1733"]
            .as_array()
            .and_then(|cs| cs.iter().find_map(|c| c["mainsnak"]["datavalue"]["value"].as_str()?.parse::<u32>().ok()));
        let mut image = None;
        if let Some(title) = entity["sitelinks"]["enwiki"]["title"].as_str() {
            let url = format!("https://en.wikipedia.org/api/rest_v1/page/summary/{}", url_escape(&title.replace(' ', "_")));
            if let Ok(resp) = self.client.get(url).send().await {
                if let Some(sum) = json_capped::<serde_json::Value>(resp).await {
                    image = sum["originalimage"]["source"]
                        .as_str()
                        .or_else(|| sum["thumbnail"]["source"].as_str())
                        .filter(|u| url_allowed(u))
                        .map(String::from);
                }
            }
        }
        Some((appid, image))
    }

    /// Automatic best-available cover. Only games are looked up by name, so
    /// ordinary apps never get a random game's cover.
    pub async fn fetch_best(&self, item: &Item, sgdb_key: &str) -> Option<PathBuf> {
        if let Some(appid) = item.steam_appid {
            if let Some(p) = self.steam_local_cover(item.id, appid, true) {
                return Some(p);
            }
            if let Some(p) = self.first_ok(item.id, &self.steam_urls(appid).await).await {
                return Some(p);
            }
            if let Some(p) = self.steam_local_cover(item.id, appid, false) {
                return Some(p);
            }
        }
        let grids = self.sgdb_grids(sgdb_key, item, true).await;
        let urls: Vec<String> = grids.into_iter().take(3).map(|g| g.url).filter(|u| url_allowed(u)).collect();
        if let Some(p) = self.first_ok(item.id, &urls).await {
            return Some(p);
        }
        if item.steam_appid.is_some() || item.kind != "game" {
            return None;
        }
        if let Some(appid) = self.steam_search(&item.name).await {
            if let Some(p) = self.first_ok(item.id, &self.steam_urls(appid).await).await {
                return Some(p);
            }
        }
        let (appid, image) = self.wikipedia_game(&item.name).await?;
        if let Some(appid) = appid {
            if let Some(p) = self.first_ok(item.id, &self.steam_urls(appid).await).await {
                return Some(p);
            }
        }
        self.first_ok(item.id, &image.into_iter().collect::<Vec<_>>()).await
    }

    /// Wide art for the library reel. Games only, and only from places that
    /// know the game for sure: Steam (its own cache first, then the store),
    /// SteamGridDB on a confident title match, or Steam found by exact title.
    pub async fn fetch_hero(&self, item: &Item, sgdb_key: &str) -> Option<PathBuf> {
        if item.kind != "game" {
            return None;
        }
        if let Some(appid) = item.steam_appid {
            if let Some(p) = self.steam_local(item.id, appid, &["library_hero.jpg"]) {
                return Some(p);
            }
            if let Some(p) = self.first_ok(item.id, &self.steam_hero_urls(appid).await).await {
                return Some(p);
            }
        }
        let urls: Vec<String> =
            self.sgdb_heroes(sgdb_key, item).await.into_iter().take(3).map(|g| g.url).filter(|u| url_allowed(u)).collect();
        if let Some(p) = self.first_ok(item.id, &urls).await {
            return Some(p);
        }
        if item.steam_appid.is_some() {
            return None;
        }
        let appid = self.steam_search(&item.name).await?;
        self.first_ok(item.id, &self.steam_hero_urls(appid).await).await
    }

    /// Every wide-art URL to try for a Steam app, the store's current art first.
    async fn steam_hero_urls(&self, appid: u32) -> Vec<String> {
        let mut v: Vec<String> =
            steam_current_asset(&self.client, appid, &["library_hero", "library_hero_2x"]).await.into_iter().collect();
        v.extend(steam_hero_static_urls(appid));
        v
    }

    /// Covers offered in the "Change Artwork" picker.
    pub async fn options(&self, item: &Item, sgdb_key: &str) -> Vec<ArtOption> {
        let mut out = Vec::new();
        for g in self.sgdb_grids(sgdb_key, item, false).await.into_iter().take(24) {
            if url_allowed(&g.url) && url_allowed(&g.thumb) {
                out.push(ArtOption { url: g.url, thumb: g.thumb, source: "SteamGridDB".into() });
            }
        }
        let wiki = self.wikipedia_game(&item.name).await;
        if let Some(img) = wiki.as_ref().and_then(|w| w.1.clone()) {
            out.push(ArtOption { url: img.clone(), thumb: img, source: "Wikipedia".into() });
        }
        let appid = match item.steam_appid {
            Some(a) => Some(a),
            None => match self.steam_search(&item.name).await {
                Some(a) => Some(a),
                None => wiki.and_then(|w| w.0),
            },
        };
        if let Some(appid) = appid {
            let urls = steam_cover_urls(appid);
            for (u, label) in [(&urls[0], "Steam cover"), (&urls[3], "Steam header")] {
                if self.client.head(u.as_str()).send().await.is_ok_and(|r| r.status().is_success()) {
                    out.push(ArtOption { url: u.clone(), thumb: u.clone(), source: label.into() });
                }
            }
        }
        out
    }

    pub async fn download_allowed(&self, id: i64, url: &str) -> Result<PathBuf> {
        if !url_allowed(url) {
            return Err(anyhow!("artwork URL host is not allowed"));
        }
        self.download(id, url).await
    }

    /// Copies a user-picked local image into the cache.
    pub fn import_local(&self, id: i64, src: &Path) -> Result<PathBuf> {
        let ext = src.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if !["png", "jpg", "jpeg", "webp", "gif"].contains(&ext.as_str()) {
            return Err(anyhow!("choose a PNG, JPG, WEBP or GIF image"));
        }
        let len = std::fs::metadata(src)?.len() as usize;
        if len > MAX_IMAGE_BYTES {
            return Err(anyhow!("image too large (max 15 MB)"));
        }
        let dest = self.art_dir.join(cache_name(id, &ext));
        std::fs::copy(src, &dest)?;
        Ok(dest)
    }

    /// Deletes a previously cached file, but only if it lives in our cache.
    pub fn discard(&self, path: Option<&str>) {
        if let Some(p) = path {
            let p = Path::new(p);
            if p.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
                return;
            }
            if p.starts_with(&self.art_dir) || p.starts_with(&self.icon_dir) {
                let _ = std::fs::remove_file(p);
            }
        }
    }

    /// Extracts an icon for an item (blocking). Tries Steam's own game icon,
    /// the item's exe, then the main exe in its install folder, and keeps the
    /// first sharp one (or the largest it found).
    pub fn extract_item_icon(&self, item: &Item) -> Option<PathBuf> {
        let mut sources: Vec<PathBuf> = Vec::new();
        if let Some(appid) = item.steam_appid {
            sources.extend(steam_icon_file(appid));
        }
        let exe = item.path.as_deref().map(PathBuf::from).filter(|p| {
            p.is_file() && p.extension().is_some_and(|e| ["exe", "ico", "dll"].iter().any(|x| e.eq_ignore_ascii_case(x)))
        });
        sources.extend(exe);
        if let Some(dir) = item.install_dir.as_deref() {
            sources.extend(crate::scanners::registry::main_exe_in(Path::new(dir)));
        }
        let out = self.icon_dir.join(format!("{}.png", item.id));
        let tmp = self.icon_dir.join(format!("{}.tmp.png", item.id));
        let mut best = 0u32;
        for src in sources {
            let Ok(size) = crate::win::extract_icon_png(&src, &tmp) else { continue };
            if size > best && std::fs::rename(&tmp, &out).is_ok() {
                best = size;
            }
            if best >= 128 {
                break;
            }
        }
        let _ = std::fs::remove_file(&tmp);
        (best > 0).then_some(out)
    }

    /// Icon for a not-yet-imported candidate, cached by path hash (blocking).
    pub fn candidate_icon(&self, path: &Path) -> Option<PathBuf> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        path.to_string_lossy().to_ascii_lowercase().hash(&mut h);
        let out = self.icon_dir.join(format!("c-{:016x}.png", h.finish()));
        if out.exists() {
            return Some(out);
        }
        crate::win::extract_icon_png(path, &out).ok()?;
        Some(out)
    }
}

/// Steam keeps a per-game .ico and points the game's uninstall entry at it.
fn steam_icon_file(appid: u32) -> Option<PathBuf> {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    [r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"]
        .iter()
        .find_map(|base| {
            let key = hklm.open_subkey(format!(r"{base}\Steam App {appid}")).ok()?;
            let v: String = key.get_value("DisplayIcon").ok()?;
            let p = PathBuf::from(v.trim().trim_matches('"'));
            (p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ico"))).then_some(p)
        })
}

/// True when a Wikidata entity is an instance of "video game" (Q7889).
fn is_video_game(entity: &serde_json::Value) -> bool {
    entity["claims"]["P31"]
        .as_array()
        .is_some_and(|cs| cs.iter().any(|c| c["mainsnak"]["datavalue"]["value"]["id"] == "Q7889"))
}

fn url_escape(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_allowlisted_hosts() {
        assert!(url_allowed("https://cdn2.steamgriddb.com/grid/abc.png"));
        assert!(url_allowed("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/570/header.jpg"));
        assert!(url_allowed("https://upload.wikimedia.org/wikipedia/en/a/a5/Celeste_box_art.png"));
        assert!(!url_allowed("http://cdn2.steamgriddb.com/grid/abc.png"));
        assert!(!url_allowed("https://evil.example.com/x.png"));
        assert!(!url_allowed("https://cdn2.steamgriddb.com.evil.com/x.png"));
        assert!(!url_allowed("file:///C:/Windows/win.ini"));
    }

    #[test]
    fn only_video_game_entities_qualify() {
        let game = serde_json::json!({"claims": {"P31": [{"mainsnak": {"datavalue": {"value": {"id": "Q7889"}}}}]}});
        let film = serde_json::json!({"claims": {"P31": [{"mainsnak": {"datavalue": {"value": {"id": "Q11424"}}}}]}});
        assert!(is_video_game(&game));
        assert!(!is_video_game(&film));
        assert!(!is_video_game(&serde_json::json!({})));
    }

    #[test]
    fn steam_asset_urls_are_checked() {
        assert_eq!(
            steam_asset_url("steam/apps/2344520/${FILENAME}?t=1", "94a9/library_capsule_2x.jpg").as_deref(),
            Some("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/2344520/94a9/library_capsule_2x.jpg?t=1")
        );
        assert!(steam_asset_url("steam/apps/1/${FILENAME}", "../../x.jpg").is_none());
        assert!(steam_asset_url("@evil.com/${FILENAME}", "a.jpg").is_none());
        assert!(steam_asset_url("steam/apps/1/", "a.jpg").is_none());
    }

    #[test]
    fn escapes_path_segment() {
        assert_eq!(url_escape("Hades II: Ω"), "Hades%20II%3A%20%CE%A9");
    }
}
