use std::path::{Path, PathBuf};

use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

use super::vdf;
use crate::models::Candidate;

/// AppIDs/names that are tools rather than games.
const SKIP_APPIDS: &[u32] = &[228980, 1070560, 1391110, 1628350, 1493710, 250820, 1826330];

pub fn steam_root() -> Option<PathBuf> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu.open_subkey(r"Software\Valve\Steam").ok()?;
    let p: String = key.get_value("SteamPath").ok()?;
    let p = PathBuf::from(p.replace('/', "\\"));
    p.exists().then_some(p)
}

pub fn library_dirs(root: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![root.to_path_buf()];
    let lf = root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(src) = std::fs::read_to_string(&lf) {
        let v = vdf::parse(&src);
        if let Some(folders) = v.get("libraryfolders") {
            for (_, entry) in folders.entries() {
                if let Some(path) = entry.str("path") {
                    let pb = PathBuf::from(path.replace("\\\\", "\\"));
                    if !dirs.iter().any(|d| d.to_string_lossy().eq_ignore_ascii_case(&pb.to_string_lossy())) {
                        dirs.push(pb);
                    }
                }
            }
        }
    }
    dirs
}

pub fn parse_manifest(src: &str, library: &Path) -> Option<Candidate> {
    let v = vdf::parse(src);
    let st = v.get("appstate")?;
    let appid: u32 = st.str("appid")?.parse().ok()?;
    let name = st.str("name")?.trim().to_string();
    if SKIP_APPIDS.contains(&appid) {
        return None;
    }
    let lname = name.to_ascii_lowercase();
    if lname.contains("redistributable") || lname.starts_with("proton") || lname.starts_with("steam linux runtime") || lname.contains("steamworks common") {
        return None;
    }
    let install_dir = st
        .str("installdir")
        .map(|d| library.join("steamapps").join("common").join(d).to_string_lossy().to_string());
    let uri = format!("steam://rungameid/{appid}");
    Some(Candidate {
        key: Candidate::make_key(Some(&uri), None, None),
        name,
        kind: "game".into(),
        source: "steam".into(),
        path: None,
        launch_uri: Some(uri),
        args: None,
        working_dir: None,
        install_dir,
        steam_appid: Some(appid),
        verified: true,
        ignored: false,
    })
}

pub fn scan() -> Vec<Candidate> {
    let Some(root) = steam_root() else { return Vec::new() };
    let mut out = Vec::new();
    for lib in library_dirs(&root) {
        let apps = lib.join("steamapps");
        let Ok(rd) = std::fs::read_dir(&apps) else { continue };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            if n.starts_with("appmanifest_") && n.ends_with(".acf") {
                if let Ok(src) = std::fs::read_to_string(e.path()) {
                    if let Some(c) = parse_manifest(&src, &lib) {
                        if !out.iter().any(|o: &Candidate| o.key == c.key) {
                            out.push(c);
                        }
                    }
                }
            }
        }
    }
    out
}

/// One installed Steam game's size and last play, as Steam recorded it in
/// its appmanifest. Read only; nothing in the game's folder is touched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestSize {
    pub appid: u32,
    pub name: String,
    /// `SizeOnDisk`, in bytes; None when Steam didn't write it.
    pub size: Option<u64>,
    /// `LastPlayed`, in Unix seconds; 0 (unknown) becomes None.
    pub last_played: Option<i64>,
}

/// Size and last play from one appmanifest. Tools and redistributables are
/// skipped the same way `parse_manifest` skips them.
pub fn parse_size(src: &str) -> Option<ManifestSize> {
    let c = parse_manifest(src, Path::new(r"C:\"))?;
    let v = vdf::parse(src);
    let st = v.get("appstate")?;
    let size = st.str("sizeondisk").and_then(|s| s.trim().parse::<u64>().ok()).filter(|&b| b > 0);
    let last_played = st.str("lastplayed").and_then(|s| s.trim().parse::<i64>().ok()).filter(|&t| t > 0);
    Some(ManifestSize { appid: c.steam_appid?, name: c.name, size, last_played })
}

/// Every installed Steam game's recorded size, from each library's
/// appmanifests. Empty when Steam isn't installed.
pub fn manifest_sizes() -> Vec<ManifestSize> {
    let Some(root) = steam_root() else { return Vec::new() };
    let mut out: Vec<ManifestSize> = Vec::new();
    for lib in library_dirs(&root) {
        let Ok(rd) = std::fs::read_dir(lib.join("steamapps")) else { continue };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            if !(n.starts_with("appmanifest_") && n.ends_with(".acf")) {
                continue;
            }
            let Some(m) = std::fs::read_to_string(e.path()).ok().and_then(|s| parse_size(&s)) else { continue };
            if !out.iter().any(|o| o.appid == m.appid) {
                out.push(m);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_to_candidate() {
        let src = "\"AppState\" { \"appid\" \"570\" \"name\" \"Dota 2\" \"installdir\" \"dota 2 beta\" }";
        let c = parse_manifest(src, Path::new(r"D:\SteamLibrary")).unwrap();
        assert_eq!(c.launch_uri.as_deref(), Some("steam://rungameid/570"));
        assert_eq!(c.install_dir.as_deref(), Some(r"D:\SteamLibrary\steamapps\common\dota 2 beta"));
        assert!(c.verified);
    }

    #[test]
    fn manifest_sizes_read_size_and_last_play() {
        let src = "\"AppState\" { \"appid\" \"4001\" \"name\" \"Copperline Racing\" \"installdir\" \"Copperline\" \"SizeOnDisk\" \"53687091200\" \"LastPlayed\" \"1790000000\" }";
        let m = parse_size(src).unwrap();
        assert_eq!(m, ManifestSize { appid: 4001, name: "Copperline Racing".into(), size: Some(53_687_091_200), last_played: Some(1_790_000_000) });
        // Never played (or not recorded): 0 means unknown, not "never".
        let src = "\"AppState\" { \"appid\" \"4002\" \"name\" \"Ember Road\" \"SizeOnDisk\" \"0\" \"LastPlayed\" \"0\" }";
        let m = parse_size(src).unwrap();
        assert_eq!((m.size, m.last_played), (None, None));
        let tool = "\"AppState\" { \"appid\" \"228980\" \"name\" \"Steamworks Common Redistributables\" \"SizeOnDisk\" \"9\" }";
        assert!(parse_size(tool).is_none());
    }

    #[test]
    fn skips_redistributables() {
        let src = "\"AppState\" { \"appid\" \"228980\" \"name\" \"Steamworks Common Redistributables\" }";
        assert!(parse_manifest(src, Path::new("C:\\")).is_none());
    }
}
