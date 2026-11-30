//! Heuristics shared by the scanners: noise filtering and display names.

/// File-name prefixes/substrings of executables that are never the thing a
/// user wants to launch (installers, crash reporters, redistributables...).
const NOISE_PREFIXES: &[&str] = &[
    "unins",
    "uninst",
    "crashhandler",
    "crashreport",
    "crashpad",
    "unitycrashhandler",
    "vcredist",
    "vc_redist",
    "dxsetup",
    "dxwebsetup",
    "redist",
    "setup",
    "updater",
    "installer",
    "ue4prereq",
    "ueprereq",
    "dotnet",
    "ndp4",
    "physx",
    "oalinst",
    "easyanticheat_setup",
    "eac_setup",
    "battleye_setup",
    "cleanup",
    "touchup",
];

const NOISE_CONTAINS: &[&str] = &[
    "crashhandler",
    "crashreporter",
    "redist",
    "uninstall",
    "_setup",
    "-setup",
    "helper",
    "bugreport",
    "errorreporter",
];

/// Directory names that only contain support files.
const NOISE_DIRS: &[&str] = &[
    "_commonredist",
    "commonredist",
    "redist",
    "redistributables",
    "__installer",
    "directx",
    "dotnet",
    "vcredist",
    "support",
    "prereqs",
    "$recycle.bin",
    "system volume information",
    "windows",
    "node_modules",
    ".git",
];

pub fn is_noise_exe(file_name: &str) -> bool {
    let n = file_name.to_ascii_lowercase();
    if !n.ends_with(".exe") {
        return true;
    }
    let stem = n.trim_end_matches(".exe");
    NOISE_PREFIXES.iter().any(|p| stem.starts_with(p)) || NOISE_CONTAINS.iter().any(|c| stem.contains(c))
}

pub fn is_noise_dir(dir_name: &str) -> bool {
    let n = dir_name.to_ascii_lowercase();
    NOISE_DIRS.contains(&n.as_str())
}

/// Start Menu shortcut names that point at docs, uninstallers and the like.
pub fn is_noise_shortcut(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["uninstall", "readme", "read me", "help", "manual", "website", "license", "release notes", "documentation", "support", "changelog"]
        .iter()
        .any(|w| n.contains(w))
}

const GENERIC_STEMS: &[&str] = &[
    "game", "launcher", "start", "play", "client", "main", "app", "bin", "win64", "win32", "x64", "shipping",
];

/// Picks a human display name for an executable: its stem, unless that is
/// generic ("game.exe", "Launcher.exe"), in which case the nearest
/// meaningful parent folder name is used.
pub fn display_name_for_exe(path: &std::path::Path) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let clean = stem.trim_end_matches("-Win64-Shipping").trim_end_matches("-Shipping");
    if !GENERIC_STEMS.contains(&clean.to_ascii_lowercase().as_str()) && !clean.is_empty() {
        return prettify(clean);
    }
    for anc in path.ancestors().skip(1) {
        if let Some(n) = anc.file_name() {
            let n = n.to_string_lossy();
            let l = n.to_ascii_lowercase();
            if !GENERIC_STEMS.contains(&l.as_str()) && !["binaries", "bin", "x64", "x86"].contains(&l.as_str()) {
                return prettify(&n);
            }
        }
    }
    prettify(clean)
}

fn prettify(s: &str) -> String {
    s.replace(['_'], " ").trim().to_string()
}

/// Lower-case, alphanumeric-only form used for fuzzy-but-strict name matching.
pub fn normalize_name(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// True when two titles are confidently the same game. Deliberately strict:
/// wrong cover art is worse than none.
pub fn names_match(a: &str, b: &str) -> bool {
    let (na, nb) = (normalize_name(a), normalize_name(b));
    if na.is_empty() || nb.is_empty() {
        return false;
    }
    if na == nb {
        return true;
    }
    // Allow trivial edition suffixes, e.g. "Hades" vs "Hades II"? No: only
    // allow when the shorter is a prefix and the remainder is short and
    // looks like a year or edition tag.
    let (short, long) = if na.len() <= nb.len() { (&na, &nb) } else { (&nb, &na) };
    if short.len() >= 4 && long.starts_with(short.as_str()) {
        let rest = &long[short.len()..];
        return ["goty", "definitiveedition", "remastered", "gameoftheyearedition", "enhancededition", "complete", "completeedition"]
            .contains(&rest);
    }
    false
}

/// True if `path` is too broad to identify a single program's processes.
pub fn is_broad_dir(path: &std::path::Path) -> bool {
    let comps = path.components().count();
    if comps <= 2 {
        return true; // "C:\" or "C:\Games"
    }
    let l = path.to_string_lossy().to_ascii_lowercase().replace('/', "\\");
    let l = l.trim_end_matches('\\');
    let broad = [
        "\\program files",
        "\\program files (x86)",
        "\\windows",
        "\\windows\\system32",
        "\\programdata",
        "\\users",
        "\\steamapps\\common",
        "\\steamlibrary\\steamapps\\common",
        "\\epic games",
        "\\gog galaxy\\games",
        "\\appdata\\local",
        "\\appdata\\roaming",
        "\\appdata\\local\\programs",
    ];
    broad.iter().any(|b| l.ends_with(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn filters_noise_executables() {
        for n in [
            "unins000.exe",
            "UnityCrashHandler64.exe",
            "vcredist_x64.exe",
            "VC_redist.x64.exe",
            "DXSETUP.exe",
            "setup.exe",
            "Updater.exe",
            "redist.exe",
            "CrashHandler.exe",
            "readme.txt",
        ] {
            assert!(is_noise_exe(n), "{n} should be noise");
        }
        for n in ["eldenring.exe", "Hades.exe", "Cyberpunk2077.exe", "steam.exe", "Notepad++.exe"] {
            assert!(!is_noise_exe(n), "{n} should be kept");
        }
    }

    #[test]
    fn generic_exe_uses_folder_name() {
        assert_eq!(display_name_for_exe(Path::new(r"D:\Games\Hollow Knight\game.exe")), "Hollow Knight");
        assert_eq!(
            display_name_for_exe(Path::new(r"D:\Games\Stray\Binaries\Win64\Launcher.exe")),
            "Stray"
        );
        assert_eq!(display_name_for_exe(Path::new(r"D:\Games\Celeste\Celeste.exe")), "Celeste");
        assert_eq!(
            display_name_for_exe(Path::new(r"D:\G\Hogwarts\HogwartsLegacy-Win64-Shipping.exe")),
            "HogwartsLegacy"
        );
    }

    #[test]
    fn strict_name_matching() {
        assert!(names_match("DOOM Eternal", "Doom Eternal"));
        assert!(names_match("The Witcher® 3: Wild Hunt", "The Witcher 3 Wild Hunt"));
        assert!(names_match("Skyrim Special Edition", "Skyrim Special Edition"));
        assert!(names_match("Hades GOTY", "Hades"));
        assert!(!names_match("Hades", "Hades II"));
        assert!(!names_match("Portal", "Portal 2"));
        assert!(!names_match("Discord", "Discord Bot Maker"));
        assert!(!names_match("", "x"));
    }

    #[test]
    fn broad_dirs_detected() {
        assert!(is_broad_dir(Path::new(r"C:\")));
        assert!(is_broad_dir(Path::new(r"C:\Program Files")));
        assert!(is_broad_dir(Path::new(r"D:\SteamLibrary\steamapps\common")));
        assert!(is_broad_dir(Path::new(r"C:\Windows\System32")));
        assert!(!is_broad_dir(Path::new(r"D:\SteamLibrary\steamapps\common\Celeste")));
        assert!(!is_broad_dir(Path::new(r"C:\Program Files\Epic Games\Fortnite")));
    }
}
