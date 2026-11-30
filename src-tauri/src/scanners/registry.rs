//! GOG, Battle.net, Riot, Ubisoft and EA games via the Windows registry.

use std::path::{Path, PathBuf};

use walkdir::WalkDir;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
use winreg::RegKey;

use super::filters;
use crate::models::Candidate;

fn s(key: &RegKey, name: &str) -> Option<String> {
    key.get_value::<String, _>(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn cand(name: String, source: &str, path: Option<String>, uri: Option<String>, args: Option<String>, install: Option<String>) -> Candidate {
    Candidate {
        key: Candidate::make_key(uri.as_deref(), path.as_deref(), args.as_deref()),
        name,
        kind: "game".into(),
        source: source.into(),
        path,
        launch_uri: uri,
        args,
        working_dir: None,
        install_dir: install,
        steam_appid: None,
        verified: true,
        ignored: false,
    }
}

/// Extracts an existing, non-noise .exe from a `DisplayIcon`-style value
/// (`"C:\x\game.exe",0`).
pub fn exe_from_icon_value(v: &str) -> Option<PathBuf> {
    let v = v.trim();
    let v = match v.rfind(',') {
        Some(i) if v[i + 1..].trim().parse::<i32>().is_ok() => &v[..i],
        _ => v,
    };
    let v = v.trim().trim_matches('"');
    let p = PathBuf::from(v);
    let fname = p.file_name()?.to_string_lossy().to_string();
    (!filters::is_noise_exe(&fname)).then_some(p)
}

/// Finds the most likely main executable in an install folder: the largest
/// non-noise .exe within three levels.
pub fn main_exe_in(dir: &Path) -> Option<PathBuf> {
    if !dir.is_dir() || filters::is_broad_dir(dir) {
        return None;
    }
    WalkDir::new(dir)
        .max_depth(3)
        .into_iter()
        .filter_entry(|e| !(e.file_type().is_dir() && filters::is_noise_dir(&e.file_name().to_string_lossy())))
        .flatten()
        .filter(|e| e.file_type().is_file() && !filters::is_noise_exe(&e.file_name().to_string_lossy()))
        .filter_map(|e| e.metadata().ok().map(|m| (m.len(), e.into_path())))
        .max_by_key(|(len, _)| *len)
        .map(|(_, p)| p)
}

fn gog() -> Vec<Candidate> {
    let mut out = Vec::new();
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let Ok(games) = hklm.open_subkey_with_flags(r"SOFTWARE\GOG.com\Games", KEY_READ | KEY_WOW64_32KEY) else {
        return out;
    };
    for id in games.enum_keys().flatten() {
        let Ok(k) = games.open_subkey(&id) else { continue };
        if s(&k, "dependsOn").is_some() {
            continue; // DLC
        }
        let (Some(name), Some(exe)) = (s(&k, "gameName"), s(&k, "exe")) else { continue };
        if !Path::new(&exe).exists() {
            continue;
        }
        let mut c = cand(name, "gog", Some(exe), None, s(&k, "launchParam"), s(&k, "path"));
        c.working_dir = s(&k, "workingDir");
        out.push(c);
    }
    out
}

/// Turns Riot's uninstall command into its launch command.
pub fn riot_launch(uninstall: &str) -> Option<(String, String)> {
    let u = uninstall.trim();
    let (exe, rest) = if let Some(stripped) = u.strip_prefix('"') {
        let end = stripped.find('"')?;
        (stripped[..end].to_string(), stripped[end + 1..].trim().to_string())
    } else {
        let i = u.find(".exe")? + 4;
        (u[..i].to_string(), u[i..].trim().to_string())
    };
    if !rest.contains("--uninstall-product") {
        return None;
    }
    let args = rest.replace("--uninstall-product", "--launch-product").replace("--uninstall-patchline", "--launch-patchline");
    Some((exe, args))
}

fn uninstall_entries() -> Vec<Candidate> {
    let mut out = Vec::new();
    let roots = [
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
        (HKEY_CURRENT_USER, KEY_WOW64_64KEY),
    ];
    for (hive, view) in roots {
        let root = RegKey::predef(hive);
        let Ok(un) = root.open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall", KEY_READ | view) else {
            continue;
        };
        for keyname in un.enum_keys().flatten() {
            let Ok(k) = un.open_subkey(&keyname) else { continue };
            if k.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1 || s(&k, "ParentKeyName").is_some() {
                continue;
            }
            let Some(name) = s(&k, "DisplayName") else { continue };
            let publisher = s(&k, "Publisher").unwrap_or_default().to_ascii_lowercase();
            let install = s(&k, "InstallLocation");
            let lname = name.to_ascii_lowercase();

            // Riot: "Riot Game <product>.<patchline>"
            if keyname.starts_with("Riot Game ") {
                if let Some((exe, args)) = s(&k, "UninstallString").as_deref().and_then(riot_launch) {
                    if Path::new(&exe).exists() {
                        out.push(cand(name, "riot", Some(exe), None, Some(args), install));
                    }
                }
                continue;
            }
            // Ubisoft Connect: "Uplay Install <id>"
            if let Some(id) = keyname.strip_prefix("Uplay Install ") {
                if id.chars().all(|c| c.is_ascii_digit()) {
                    out.push(cand(name, "ubisoft", None, Some(format!("uplay://launch/{id}/0")), None, install));
                }
                continue;
            }
            let source = if publisher.contains("blizzard") {
                if lname == "battle.net" {
                    continue;
                }
                "battlenet"
            } else if publisher.contains("electronic arts") {
                if lname == "ea app" || lname == "origin" || lname.contains("ea app") {
                    continue;
                }
                "ea"
            } else if publisher == "gog.com" {
                "gog"
            } else {
                continue;
            };
            let exe = s(&k, "DisplayIcon")
                .as_deref()
                .and_then(exe_from_icon_value)
                .filter(|p| p.exists())
                .or_else(|| install.as_deref().and_then(|d| main_exe_in(Path::new(d))));
            if let Some(exe) = exe {
                out.push(cand(name, source, Some(exe.to_string_lossy().to_string()), None, None, install));
            }
        }
    }
    out
}

pub fn scan() -> Vec<Candidate> {
    let mut v = gog();
    for c in uninstall_entries() {
        if !v.iter().any(|o| o.key == c.key) {
            v.push(c);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn riot_uninstall_to_launch() {
        let (exe, args) = riot_launch(
            r#""C:\Riot Games\Riot Client\RiotClientServices.exe" --uninstall-product=valorant --uninstall-patchline=live"#,
        )
        .unwrap();
        assert_eq!(exe, r"C:\Riot Games\Riot Client\RiotClientServices.exe");
        assert_eq!(args, "--launch-product=valorant --launch-patchline=live");
    }

    #[test]
    fn display_icon_parsing() {
        assert_eq!(
            exe_from_icon_value(r#""D:\Games\Diablo IV\Diablo IV Launcher.exe",0"#),
            Some(PathBuf::from(r"D:\Games\Diablo IV\Diablo IV Launcher.exe"))
        );
        assert_eq!(exe_from_icon_value(r"C:\x\unins000.exe,0"), None);
        assert_eq!(exe_from_icon_value(r"C:\x\game.ico"), None);
    }
}
