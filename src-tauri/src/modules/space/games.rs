//! "Games": how much room each installed game takes and when it was last
//! played, so the player can pick what to uninstall. FX never uninstalls
//! anything itself and never deletes a game's files: the page sends a row's
//! id and FX opens that game's launcher (Steam's own uninstall prompt, the
//! Epic launcher, or Windows' Installed apps).
//!
//! Sizes come from what the launcher recorded (Steam `SizeOnDisk`, Epic
//! `InstallSize`), else Windows' estimate in the Uninstall list, else the
//! game folder's total from directory listings: no file is opened and no
//! name inside the folder leaves this module.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Serialize;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
use winreg::RegKey;

use crate::models::Item;
use crate::scanners::{epic, steam};

/// Where a row's size came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SizeFrom {
    /// Steam's own record.
    Steam,
    /// The Epic launcher's own record.
    Epic,
    /// Windows' estimate in Installed apps.
    Windows,
    /// The game folder, added up by FX.
    Folder,
    /// An Xbox or Microsoft Store game: Windows shows its size in Settings.
    Xbox,
    /// Nothing FX can read.
    Unknown,
}

/// How the page offers to uninstall a game. FX only ever opens one of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Via {
    /// `steam://uninstall/<appid>`: Steam asks to confirm.
    Steam,
    /// The Epic Games Launcher.
    Epic,
    /// Windows' Installed apps (`ms-settings:appsfeatures`).
    Settings,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameRow {
    /// `steam:<appid>` or `item:<library id>`; the only thing the page sends back.
    pub id: String,
    pub name: String,
    /// "Steam", "Epic Games", …
    pub store: &'static str,
    pub bytes: Option<u64>,
    pub size_from: SizeFrom,
    /// The folder total missed folders Windows wouldn't list: "at least".
    pub partial: bool,
    /// Unix seconds; None when nobody recorded it. Never read as "unplayed".
    pub last_played: Option<i64>,
    /// The date is from FX's own records (games started from FX), not the launcher's.
    pub played_via_fx: bool,
    pub running: bool,
    pub via: Via,
}

/// Windows' Uninstall list entry, as far as sizes go.
#[derive(Debug, Clone, Default)]
pub struct UninstallEntry {
    pub key: String,
    pub install_location: Option<String>,
    pub icon_exe: Option<String>,
    /// `EstimatedSize`, in KB.
    pub estimated_kb: Option<u32>,
}

/// Everything the rows are built from, read before building so tests can fake it.
#[derive(Debug, Default)]
pub struct Sources {
    pub items: Vec<Item>,
    pub steam: Vec<steam::ManifestSize>,
    pub epic: Vec<epic::ItemSize>,
    pub uninstall: Vec<UninstallEntry>,
    pub running: HashSet<i64>,
}

pub const RUNNING: &str = "Close the game first, then uninstall it.";
pub const UNKNOWN: &str = "FX doesn't know that game. Check again and try once more.";

fn norm(p: &str) -> String {
    let p = p.trim().trim_matches('"').replace('/', "\\");
    let p = p.strip_prefix(r"\\?\").unwrap_or(&p);
    p.trim_end_matches('\\').to_lowercase()
}

/// Installed by the Xbox app or the Microsoft Store: such games live in
/// WindowsApps or XboxGames (folders Windows protects) or start through
/// `shell:AppsFolder`. FX's library has no Xbox source, so this is how it tells.
pub fn is_xbox(it: &Item) -> bool {
    let inside = |p: &Option<String>| p.as_deref().is_some_and(|p| {
        let p = norm(p);
        p.contains(r"\windowsapps\") || p.ends_with(r"\windowsapps") || p.contains(r"\xboxgames\") || p.ends_with(r"\xboxgames")
    });
    let uri = it.launch_uri.as_deref().unwrap_or_default().to_ascii_lowercase();
    inside(&it.path) || inside(&it.install_dir) || uri.starts_with("shell:appsfolder") || uri.starts_with("ms-xbl")
}

fn store_label(source: &str) -> &'static str {
    match source {
        "steam" => "Steam",
        "epic" => "Epic Games",
        "gog" => "GOG",
        "battlenet" => "Battle.net",
        "riot" => "Riot",
        "ubisoft" => "Ubisoft Connect",
        "ea" => "EA app",
        _ => "Other",
    }
}

/// The Epic `AppName` in the library's launch link (`…%3A<app>?action=launch`
/// or `apps/<app>?…`). Read only to match the launcher's record.
fn epic_app(uri: &str) -> Option<&str> {
    let rest = uri.strip_prefix("com.epicgames.launcher://apps/")?;
    let rest = rest.split('?').next()?;
    rest.rsplit("%3A").next().filter(|s| !s.is_empty())
}

fn epic_size(it: &Item, epic: &[epic::ItemSize]) -> Option<u64> {
    let app = it.launch_uri.as_deref().and_then(epic_app);
    let dir = it.install_dir.as_deref().map(norm);
    epic.iter()
        .find(|e| {
            app.is_some_and(|a| e.app_name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(a)))
                || dir.as_ref().is_some_and(|d| e.install_location.as_deref().is_some_and(|l| norm(l) == *d))
        })
        .map(|e| e.size)
}

fn uninstall_size(it: &Item, list: &[UninstallEntry]) -> Option<u64> {
    let dir = it.install_dir.as_deref().map(norm).filter(|d| !d.is_empty());
    let exe = it.path.as_deref().map(norm);
    let uplay = it.launch_uri.as_deref().and_then(|u| u.strip_prefix("uplay://launch/")).and_then(|r| r.split('/').next());
    list.iter()
        .find(|e| {
            dir.as_ref().is_some_and(|d| e.install_location.as_deref().is_some_and(|l| norm(l) == *d))
                || exe.as_ref().is_some_and(|x| e.icon_exe.as_deref().is_some_and(|i| norm(i) == *x))
                || uplay.is_some_and(|id| e.key == format!("Uplay Install {id}"))
        })
        .and_then(|e| e.estimated_kb)
        .filter(|&kb| kb > 0)
        .map(|kb| u64::from(kb) * 1024)
}

/// The folder FX may add up for a game: its install folder, else the folder
/// its exe is in. None when that is missing or too broad to be one game's.
pub fn game_folder(it: &Item, known: &[String]) -> Option<PathBuf> {
    let dir = it.install_dir.clone().or_else(|| it.path.as_deref().and_then(|p| Path::new(p).parent()).map(|p| p.to_string_lossy().into_owned()))?;
    let p = PathBuf::from(dir.replace('/', "\\"));
    if crate::scanners::filters::is_broad_dir(&p) {
        return None;
    }
    let d = norm(&dir);
    // A "game folder" that is, or holds, a known place (Windows, Program
    // Files, your profile…) would count much more than the game.
    if known.iter().any(|k| *k == d || k.starts_with(&format!("{d}\\"))) {
        return None;
    }
    Some(p)
}

/// Builds the rows. `folder_total` adds up a folder (bytes, partial), or None.
pub fn rows(src: &Sources, known: &[String], mut folder_total: impl FnMut(&Path) -> Option<(u64, bool)>) -> Vec<GameRow> {
    let games: Vec<&Item> = src.items.iter().filter(|i| i.kind == "game").collect();
    let by_appid: HashMap<u32, &Item> = games.iter().filter_map(|i| i.steam_appid.map(|a| (a, *i))).collect();
    let mut out = Vec::new();
    // Every installed Steam game, in FX's library or not: Steam knows its size.
    for m in &src.steam {
        let it = by_appid.get(&m.appid);
        let fx_played = it.and_then(|i| i.last_played);
        out.push(GameRow {
            id: format!("steam:{}", m.appid),
            name: it.map_or_else(|| m.name.clone(), |i| i.name.clone()),
            store: "Steam",
            bytes: m.size,
            size_from: if m.size.is_some() { SizeFrom::Steam } else { SizeFrom::Unknown },
            partial: false,
            last_played: m.last_played.or(fx_played),
            played_via_fx: m.last_played.is_none() && fx_played.is_some(),
            running: it.is_some_and(|i| src.running.contains(&i.id)),
            via: Via::Steam,
        });
    }
    // A folder that holds another game's folder is a library, not one game.
    let all_folders: Vec<String> = games.iter().filter_map(|i| game_folder(i, known)).map(|f| norm(&f.to_string_lossy())).collect();
    let holds_another = |f: &Path| {
        let d = format!("{}\\", norm(&f.to_string_lossy()));
        all_folders.iter().any(|o| o.starts_with(&d))
    };
    let mut folders_seen: HashSet<String> = HashSet::new();
    for it in games {
        if it.source == "steam" && it.steam_appid.is_some() {
            // In the list above when installed; otherwise Steam says it isn't.
            continue;
        }
        let xbox = is_xbox(it);
        let folder = if xbox { None } else { game_folder(it, known) };
        // Two library entries for one folder (two exes of one game) show once.
        if let Some(f) = &folder {
            if !folders_seen.insert(norm(&f.to_string_lossy())) {
                continue;
            }
        }
        let (bytes, size_from, partial) = if xbox {
            (None, SizeFrom::Xbox, false)
        } else if let Some(b) = (it.source == "epic").then(|| epic_size(it, &src.epic)).flatten() {
            (Some(b), SizeFrom::Epic, false)
        } else if let Some(b) = uninstall_size(it, &src.uninstall) {
            (Some(b), SizeFrom::Windows, false)
        } else {
            match folder.as_deref().filter(|f| !holds_another(f) && f.is_dir()) {
                Some(f) => match folder_total(f) {
                    Some((b, partial)) => (Some(b), SizeFrom::Folder, partial),
                    None => (None, SizeFrom::Unknown, false),
                },
                None => (None, SizeFrom::Unknown, false),
            }
        };
        // Nothing on disk and nothing recorded: most likely uninstalled already.
        let on_disk = xbox || bytes.is_some() || folder.as_deref().is_some_and(Path::is_dir) || it.path.as_deref().is_some_and(|p| Path::new(p).is_file());
        if !on_disk {
            continue;
        }
        out.push(GameRow {
            id: format!("item:{}", it.id),
            name: it.name.clone(),
            store: if xbox { "Xbox" } else { store_label(&it.source) },
            bytes,
            size_from,
            partial,
            last_played: it.last_played,
            played_via_fx: it.last_played.is_some(),
            running: src.running.contains(&it.id),
            via: if xbox { Via::Settings } else if it.source == "epic" { Via::Epic } else { Via::Settings },
        });
    }
    out.sort_by(|a, b| b.bytes.unwrap_or(0).cmp(&a.bytes.unwrap_or(0)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

/// What to open for row `id`. Built here from FX's own records, never from
/// the page: only `steam://uninstall/<appid>`, Epic's launcher or Settings.
pub fn target(rows: &[GameRow], id: &str, epic_launcher: Option<PathBuf>) -> Result<String, &'static str> {
    let row = rows.iter().find(|r| r.id == id).ok_or(UNKNOWN)?;
    if row.running {
        return Err(RUNNING);
    }
    Ok(match row.via {
        Via::Steam => {
            let appid: u32 = id.strip_prefix("steam:").and_then(|a| a.parse().ok()).ok_or(UNKNOWN)?;
            format!("steam://uninstall/{appid}")
        }
        Via::Epic => match epic_launcher {
            Some(exe) => exe.to_string_lossy().into_owned(),
            None => "ms-settings:appsfeatures".into(),
        },
        Via::Settings => "ms-settings:appsfeatures".into(),
    })
}

/// The Epic Games Launcher's own exe, in Program Files, when it's there.
pub fn epic_launcher() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86};
    for id in [&FOLDERID_ProgramFilesX86, &FOLDERID_ProgramFiles] {
        let Some(pf) = crate::win::known_folder(id) else { continue };
        for arch in ["Win64", "Win32"] {
            let exe = pf.join(r"Epic Games\Launcher\Portal\Binaries").join(arch).join("EpicGamesLauncher.exe");
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

/// Windows' Uninstall list: install folder, icon exe and estimated size only.
pub fn uninstall_entries() -> Vec<UninstallEntry> {
    let mut out = Vec::new();
    for (hive, view) in [(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY), (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY), (HKEY_CURRENT_USER, KEY_WOW64_64KEY)] {
        let Ok(un) = RegKey::predef(hive).open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall", KEY_READ | view) else { continue };
        for key in un.enum_keys().flatten() {
            let Ok(k) = un.open_subkey(&key) else { continue };
            let s = |n: &str| k.get_value::<String, _>(n).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
            out.push(UninstallEntry {
                install_location: s("InstallLocation"),
                icon_exe: s("DisplayIcon").as_deref().and_then(crate::scanners::registry::exe_from_icon_value).map(|p| p.to_string_lossy().into_owned()),
                estimated_kb: k.get_value::<u32, _>("EstimatedSize").ok(),
                key,
            });
        }
    }
    out
}

/// Known places a game folder may never be or hold, as `norm` writes them.
pub fn known_places() -> Vec<String> {
    use windows::Win32::UI::Shell::*;
    [
        &FOLDERID_Windows,
        &FOLDERID_ProgramFiles,
        &FOLDERID_ProgramFilesX86,
        &FOLDERID_ProgramData,
        &FOLDERID_Profile,
        &FOLDERID_LocalAppData,
        &FOLDERID_RoamingAppData,
        &FOLDERID_Documents,
        &FOLDERID_Desktop,
        &FOLDERID_Downloads,
    ]
    .into_iter()
    .filter_map(crate::win::known_folder)
    .map(|p| norm(&p.to_string_lossy()))
    .collect()
}

/// A folder's total from directory listings (`scan::scan`: links aren't
/// followed, online-only files aren't counted, nothing is opened). The
/// names it lists stay in memory and are dropped here. Stops early (None)
/// when `stop` says so.
pub fn folder_total(dir: &Path, stop: impl Fn() -> bool) -> Option<(u64, bool)> {
    let s = dir.to_string_lossy();
    let root = if s.starts_with(r"\\?\") { dir.to_path_buf() } else { PathBuf::from(format!(r"\\?\{s}")) };
    let tree = super::scan::scan(&root, "game", &HashSet::new(), 2, |_| !stop())?;
    let n = tree.nodes.first()?;
    if n.denied && n.children.is_empty() && n.bytes == 0 {
        return None;
    }
    Some((n.bytes, tree.denied > 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: i64, name: &str, source: &str, o: impl FnOnce(&mut Item)) -> Item {
        let mut it = Item {
            id,
            name: name.into(),
            kind: "game".into(),
            source: source.into(),
            path: None,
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
        };
        o(&mut it);
        it
    }

    const GB: u64 = 1 << 30;

    fn sources() -> Sources {
        Sources {
            items: vec![
                item(1, "Starfall Tactics", "steam", |i| {
                    i.steam_appid = Some(4001);
                    i.last_played = Some(1_700_000_000);
                }),
                item(2, "Ember Road", "epic", |i| {
                    i.launch_uri = Some("com.epicgames.launcher://apps/ns%3Aid%3AGull?action=launch&silent=true".into());
                    i.last_played = Some(1_750_000_000);
                }),
                item(3, "Hollow Signal", "gog", |i| i.install_dir = Some(r"Z:\Games\Hollow Signal".into())),
                item(4, "Tidebreaker Online", "manual", |i| i.path = Some(r"C:\XboxGames\Tidebreaker\Content\tb.exe".into())),
                item(5, "Copperline", "steam", |i| i.steam_appid = Some(9999)),
                item(6, "Notes", "startmenu", |i| i.kind = "app".into()),
            ],
            steam: vec![
                steam::ManifestSize { appid: 4001, name: "Starfall Tactics (Steam)".into(), size: Some(60 * GB), last_played: None },
                steam::ManifestSize { appid: 4002, name: "Northwind Rally".into(), size: Some(20 * GB), last_played: Some(1_600_000_000) },
            ],
            epic: vec![epic::ItemSize { app_name: Some("Gull".into()), install_location: None, size: 40 * GB }],
            uninstall: vec![UninstallEntry { key: "x".into(), install_location: Some(r"z:\games\hollow signal\".into()), icon_exe: None, estimated_kb: Some(2 * 1024 * 1024) }],
            running: [1].into(),
        }
    }

    #[test]
    fn rows_take_each_launchers_record_and_never_guess_a_date() {
        let r = rows(&sources(), &[], |_| panic!("no folder needs adding up here"));
        let ids: Vec<&str> = r.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["steam:4001", "item:2", "steam:4002", "item:3", "item:4"], "largest first, Xbox (no size) last");
        let star = &r[0];
        assert_eq!((star.name.as_str(), star.bytes, star.size_from), ("Starfall Tactics", Some(60 * GB), SizeFrom::Steam));
        assert_eq!(star.last_played, Some(1_700_000_000), "Steam had no date: FX's own");
        assert!(star.played_via_fx && star.running);
        let north = &r[2];
        assert_eq!((north.last_played, north.played_via_fx), (Some(1_600_000_000), false));
        assert_eq!((r[1].bytes, r[1].size_from, r[1].via), (Some(40 * GB), SizeFrom::Epic, Via::Epic));
        assert_eq!((r[3].bytes, r[3].size_from), (Some(2 * GB), SizeFrom::Windows), "EstimatedSize is in KB");
        assert_eq!((r[4].store, r[4].bytes, r[4].size_from, r[4].via), ("Xbox", None, SizeFrom::Xbox, Via::Settings));
        // A Steam game Steam says isn't installed, and apps, aren't listed.
        assert!(!ids.contains(&"item:5") && !ids.contains(&"item:6"));
    }

    #[test]
    fn folder_totals_only_for_one_games_folder() {
        let known = vec![r"c:\program files".to_string(), r"c:\users\player".to_string()];
        let g = |dir: &str| item(9, "X", "manual", |i| i.install_dir = Some(dir.into()));
        assert!(game_folder(&g(r"C:\"), &known).is_none(), "too broad");
        assert!(game_folder(&g(r"C:\Program Files"), &known).is_none());
        assert!(game_folder(&g(r"C:\Users"), &known).is_none(), "holds the profile");
        assert!(game_folder(&g(r"D:\SteamLibrary\steamapps\common"), &known).is_none());
        assert!(game_folder(&g(r"C:\Program Files\Hollow Signal"), &known).is_some());
        let exe_only = item(9, "X", "manual", |i| i.path = Some(r"D:\Games\Quest\quest.exe".into()));
        assert_eq!(game_folder(&exe_only, &known), Some(PathBuf::from(r"D:\Games\Quest")));
    }

    #[test]
    fn a_scratch_folder_is_added_up_from_listings() {
        let d = std::env::temp_dir().join(format!("fx-games-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(r"Quest\data")).unwrap();
        std::fs::write(d.join(r"Quest\a.bin"), vec![0u8; 1000]).unwrap();
        std::fs::write(d.join(r"Quest\data\b.bin"), vec![0u8; 500]).unwrap();
        let it = item(7, "Quest", "manual", |i| i.install_dir = Some(d.join("Quest").to_string_lossy().into_owned()));
        let src = Sources { items: vec![it], ..Default::default() };
        let r = rows(&src, &[], |f| folder_total(f, || false));
        assert_eq!((r[0].bytes, r[0].size_from, r[0].partial), (Some(1500), SizeFrom::Folder, false));
        assert!(folder_total(&d.join("Quest"), || true).is_none(), "a stop is honoured");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_folder_holding_another_game_is_not_added_up() {
        let d = std::env::temp_dir().join(format!("fx-games-lib-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(r"Pack\Inner")).unwrap();
        let (pack, inner) = (d.join("Pack"), d.join(r"Pack\Inner"));
        let src = Sources {
            items: vec![
                item(1, "Pack", "manual", |i| i.install_dir = Some(pack.to_string_lossy().into_owned())),
                item(2, "Inner", "manual", |i| i.install_dir = Some(inner.to_string_lossy().into_owned())),
            ],
            ..Default::default()
        };
        let mut asked = Vec::new();
        rows(&src, &[], |f| {
            asked.push(f.to_path_buf());
            Some((1, false))
        });
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(asked, [inner], "the library-like folder is never added up");
    }

    #[test]
    fn uninstall_opens_only_the_launcher() {
        let r = rows(&sources(), &[], |_| None);
        assert_eq!(target(&r, "steam:4002", None), Ok("steam://uninstall/4002".into()));
        assert_eq!(target(&r, "steam:4001", None), Err(RUNNING), "running: close it first");
        assert_eq!(target(&r, "item:2", None), Ok("ms-settings:appsfeatures".into()), "no Epic launcher found");
        assert_eq!(target(&r, "item:2", Some(PathBuf::from(r"C:\PF\EpicGamesLauncher.exe"))), Ok(r"C:\PF\EpicGamesLauncher.exe".into()));
        assert_eq!(target(&r, "item:3", None), Ok("ms-settings:appsfeatures".into()));
        assert_eq!(target(&r, "item:4", None), Ok("ms-settings:appsfeatures".into()));
        for bad in ["steam:1", "item:99", "../x", "steam:4002;calc", ""] {
            assert_eq!(target(&r, bad, None), Err(UNKNOWN), "{bad}");
        }
        for g in &r {
            let t = target(&r, &g.id, Some(PathBuf::from(r"C:\PF\EpicGamesLauncher.exe"))).unwrap_or_default().to_lowercase();
            assert!(!t.contains("rungameid") && !t.contains("action=launch"), "{t}");
            assert!(t.is_empty() || t.starts_with("steam://uninstall/") || t.starts_with("ms-settings:") || t.ends_with("epicgameslauncher.exe"), "{t}");
        }
    }

    #[test]
    fn xbox_games_are_told_apart() {
        assert!(is_xbox(&item(1, "a", "manual", |i| i.path = Some(r"C:\Program Files\WindowsApps\Pkg\a.exe".into()))));
        assert!(is_xbox(&item(1, "a", "manual", |i| i.install_dir = Some(r"D:\XboxGames\Quest".into()))));
        assert!(is_xbox(&item(1, "a", "manual", |i| i.launch_uri = Some(r"shell:AppsFolder\Pkg!App".into()))));
        assert!(!is_xbox(&item(1, "a", "manual", |i| i.path = Some(r"D:\Games\NotXboxGamesFan\a.exe".into()))));
    }
}
