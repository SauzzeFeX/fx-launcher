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
    fn skips_redistributables() {
        let src = "\"AppState\" { \"appid\" \"228980\" \"name\" \"Steamworks Common Redistributables\" }";
        assert!(parse_manifest(src, Path::new("C:\\")).is_none());
    }
}
