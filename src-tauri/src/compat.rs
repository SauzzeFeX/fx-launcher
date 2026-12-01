//! Per-game compatibility policy.
//!
//! FX only *monitors* games (read-only system counters and ETW). The few
//! things it can *change* are session-scoped system settings the user turned
//! on (e.g. the power plan), plus the user's own before/after commands.
//! Those commands are opaque: FX can't tell what they do. So they're only run
//! for games where no anti-cheat was found; with anti-cheat detected,
//! possible, or unknown, the game gets the Strict policy and they are skipped.
//!
//! Detection is read-only: file and folder names in the install folder, the
//! store the game came from, and well-known install paths. Finding nothing is
//! not proof that a game has no anti-cheat; the UI says so.

use std::path::Path;

use serde::Serialize;

use crate::models::Item;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Policy {
    /// Opaque user commands allowed (an app, or a game with no anti-cheat found).
    Standard,
    /// Monitoring and FX's own documented, reversible system settings only.
    Strict,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    /// "Easy Anti-Cheat", "BattlEye", ...
    pub name: &'static str,
    /// "detected" (files found) or "possible" (the store or publisher uses it for some games).
    pub certainty: &'static str,
    pub evidence: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Compat {
    pub policy: Policy,
    pub anti_cheat: Vec<Finding>,
    /// Plain-language reason for the policy.
    pub reason: String,
}

impl Compat {
    pub fn allows_user_commands(&self) -> bool {
        self.policy == Policy::Standard
    }
}

/// Entries looked at in the install folder before giving up (big games have
/// tens of thousands of files; anti-cheat usually sits near the top). A scan
/// that hits a limit or an unreadable folder is incomplete, which counts as
/// unknown (Strict), never as "nothing found".
const MAX_ENTRIES: usize = 20_000;
/// Deep enough for Unreal's `<Game>/<Project>/Binaries/Win64/<AntiCheat>/<file>`.
const MAX_DEPTH: usize = 6;

/// (lowercase file or folder name, anti-cheat). A name ending in `*` is a prefix.
const MARKERS: &[(&str, &str)] = &[
    ("easyanticheat", "Easy Anti-Cheat"),
    ("easyanticheat_eos", "Easy Anti-Cheat"),
    ("easyanticheat_eos_setup.exe", "Easy Anti-Cheat"),
    ("easyanticheat_setup.exe", "Easy Anti-Cheat"),
    ("start_protected_game.exe", "Easy Anti-Cheat"),
    ("battleye", "BattlEye"),
    ("beservice*", "BattlEye"),
    ("beclient_x64.dll", "BattlEye"),
    ("beclient.dll", "BattlEye"),
    ("randgrid.sys", "Ricochet"),
    ("eaanticheat*", "EA Javelin"),
    ("vgc.exe", "Riot Vanguard"),
    ("pnkbstra.exe", "PunkBuster"),
    ("pnkbstrb.exe", "PunkBuster"),
    ("xigncode*", "XIGNCODE3"),
    ("gameguard*", "nProtect GameGuard"),
    ("equ8*", "EQU8"),
    ("mhyprot*", "mhyprot"),
    ("faceit*", "FACEIT"),
];

fn marker(name: &str) -> Option<&'static str> {
    let n = name.to_ascii_lowercase();
    MARKERS.iter().find_map(|(m, ac)| match m.strip_suffix('*') {
        Some(prefix) => n.starts_with(prefix).then_some(*ac),
        None => (n == *m).then_some(*ac),
    })
}

/// Breadth-first, bounded, names only. Returns the findings and whether
/// every folder was read within the limits.
fn scan_dir(root: &Path) -> (Vec<Finding>, bool) {
    let mut found: Vec<Finding> = Vec::new();
    let mut queue = std::collections::VecDeque::from([(root.to_path_buf(), 0usize)]);
    let mut seen = 0usize;
    let mut complete = true;
    while let Some((dir, depth)) = queue.pop_front() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            complete = false;
            continue;
        };
        for e in rd {
            let Ok(e) = e else {
                complete = false;
                continue;
            };
            seen += 1;
            if seen > MAX_ENTRIES {
                return (found, false);
            }
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(ac) = marker(&name) {
                if !found.iter().any(|f| f.name == ac) {
                    let rel = e.path().strip_prefix(root).map(|p| p.display().to_string()).unwrap_or(name.clone());
                    found.push(Finding { name: ac, certainty: "detected", evidence: format!("found {rel}") });
                }
            }
            // Don't follow junctions or symlinks out of the folder.
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink());
            if is_dir {
                if depth + 1 < MAX_DEPTH {
                    queue.push_back((e.path(), depth + 1));
                } else {
                    complete = false;
                }
            }
        }
    }
    (found, complete)
}

fn game_dir(item: &Item) -> Option<String> {
    item.install_dir.clone().or_else(|| {
        item.path
            .as_deref()
            .filter(|p| p.to_ascii_lowercase().ends_with(".exe"))
            .and_then(|p| Path::new(p).parent().map(|d| d.to_string_lossy().to_string()))
    })
}

pub fn assess(item: &Item) -> Compat {
    if item.kind != "game" {
        return Compat { policy: Policy::Standard, anti_cheat: vec![], reason: "Apps aren't checked for anti-cheat.".into() };
    }
    let dir = game_dir(item).filter(|d| Path::new(d).is_dir());
    let (mut found, complete) = dir.as_deref().map(|d| scan_dir(Path::new(d))).unwrap_or_default();
    let hay = format!(
        "{} {} {}",
        dir.as_deref().unwrap_or(""),
        item.path.as_deref().unwrap_or(""),
        item.launch_uri.as_deref().unwrap_or("")
    )
    .to_ascii_lowercase();
    let mut add = |name: &'static str, certainty: &'static str, evidence: &str| {
        if !found.iter().any(|f| f.name == name) {
            found.push(Finding { name, certainty, evidence: evidence.into() });
        }
    };
    if item.source == "riot" || hay.contains("riot games") || hay.contains("riotclient") {
        add("Riot Vanguard", "detected", "Riot game");
    }
    if hay.contains("call of duty") {
        add("Ricochet", "detected", "Call of Duty install");
    }
    if item.source == "steam" {
        add("Valve Anti-Cheat", "possible", "Steam game (VAC is used by some Steam games)");
    }
    let battlenet = item.source == "battlenet" || dir.as_deref().is_some_and(|d| Path::new(d).join(".build.info").is_file());
    if battlenet {
        add("Blizzard anti-cheat", "possible", "Battle.net game");
    }
    if !found.is_empty() {
        let names: Vec<&str> = found.iter().map(|f| f.name).collect();
        let any_detected = found.iter().any(|f| f.certainty == "detected");
        let reason = format!(
            "{} {}. FX won't run your own before/after commands for this game.",
            names.join(", "),
            if any_detected { "found" } else { "may be in use" }
        );
        return Compat { policy: Policy::Strict, anti_cheat: found, reason };
    }
    if dir.is_some() && !complete {
        return Compat {
            policy: Policy::Strict,
            anti_cheat: vec![],
            reason: "Couldn't fully check the install folder for anti-cheat, so your own before/after commands are not run.".into(),
        };
    }
    if dir.is_none() {
        return Compat {
            policy: Policy::Strict,
            anti_cheat: vec![],
            reason: "Couldn't check for anti-cheat (no install folder), so your own before/after commands are not run.".into(),
        };
    }
    Compat {
        policy: Policy::Standard,
        anti_cheat: vec![],
        reason: "No anti-cheat files found in the install folder. That isn't a guarantee: some anti-cheat installs elsewhere.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: &str, source: &str, dir: Option<&str>) -> Item {
        Item {
            id: 1,
            name: "x".into(),
            kind: kind.into(),
            source: source.into(),
            path: None,
            launch_uri: None,
            args: None,
            working_dir: None,
            install_dir: dir.map(Into::into),
            steam_appid: None,
            artwork_path: None,
            icon_path: None,
            hero_path: None,
            category: None,
            favorite: false,
            hidden: false,
            optimize_on_launch: true,
            total_playtime_seconds: 0,
            last_played: None,
            added_at: 0,
        }
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("fx-compat-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn markers_match_names_and_prefixes() {
        assert_eq!(marker("EasyAntiCheat"), Some("Easy Anti-Cheat"));
        assert_eq!(marker("BEService_x64.exe"), Some("BattlEye"));
        assert_eq!(marker("start_protected_game.exe"), Some("Easy Anti-Cheat"));
        assert_eq!(marker("game.exe"), None);
        assert_eq!(marker("battleye_readme.txt"), None);
    }

    #[test]
    fn finds_anti_cheat_in_install_folder() {
        let d = tmp("eac");
        std::fs::create_dir_all(d.join("Game").join("EasyAntiCheat")).unwrap();
        let c = assess(&item("game", "epic", Some(d.to_str().unwrap())));
        assert_eq!(c.policy, Policy::Strict);
        assert_eq!(c.anti_cheat[0].name, "Easy Anti-Cheat");
        assert_eq!(c.anti_cheat[0].certainty, "detected");
        assert!(!c.allows_user_commands());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn finds_anti_cheat_in_unreal_layout() {
        let d = tmp("unreal");
        let ac = d.join("Project").join("Binaries").join("Win64").join("BattlEye");
        std::fs::create_dir_all(&ac).unwrap();
        std::fs::write(ac.join("BEClient_x64.dll"), b"").unwrap();
        let c = assess(&item("game", "epic", Some(d.to_str().unwrap())));
        assert_eq!((c.policy, c.anti_cheat[0].name), (Policy::Strict, "BattlEye"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn incomplete_scan_is_strict() {
        let d = tmp("deep");
        let mut p = d.clone();
        for i in 0..MAX_DEPTH + 1 {
            p = p.join(format!("d{i}"));
        }
        std::fs::create_dir_all(&p).unwrap();
        let c = assess(&item("game", "gog", Some(d.to_str().unwrap())));
        assert_eq!(c.policy, Policy::Strict);
        assert!(c.reason.contains("fully"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn unknown_and_store_cases_are_strict() {
        assert_eq!(assess(&item("game", "manual", None)).policy, Policy::Strict);
        let d = tmp("clean");
        std::fs::write(d.join("game.exe"), b"").unwrap();
        let steam = assess(&item("game", "steam", Some(d.to_str().unwrap())));
        assert_eq!((steam.policy, steam.anti_cheat[0].certainty), (Policy::Strict, "possible"));
        let clean = assess(&item("game", "gog", Some(d.to_str().unwrap())));
        assert_eq!(clean.policy, Policy::Standard);
        assert!(clean.reason.contains("isn't a guarantee"));
        assert_eq!(assess(&item("app", "manual", None)).policy, Policy::Standard);
        let _ = std::fs::remove_dir_all(&d);
    }
}
