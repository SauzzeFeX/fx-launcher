use std::path::Path;

use serde::Deserialize;

use crate::models::Candidate;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Manifest {
    display_name: Option<String>,
    install_location: Option<String>,
    launch_executable: Option<String>,
    app_name: Option<String>,
    catalog_namespace: Option<String>,
    catalog_item_id: Option<String>,
    #[serde(default)]
    app_categories: Vec<String>,
    // PascalCase would make this "BIsIncompleteInstall"; Epic writes a lower-case b.
    #[serde(default, rename = "bIsIncompleteInstall")]
    b_is_incomplete_install: bool,
}

pub fn parse_item(src: &str) -> Option<Candidate> {
    let m: Manifest = serde_json::from_str(src).ok()?;
    if m.b_is_incomplete_install {
        return None;
    }
    let cats: Vec<String> = m.app_categories.iter().map(|c| c.to_ascii_lowercase()).collect();
    if cats.iter().any(|c| c == "plugins" || c == "engines" || c == "addons") {
        return None;
    }
    let name = m.display_name?.trim().to_string();
    let install = m.install_location.filter(|s| !s.is_empty());
    let exe = match (&install, &m.launch_executable) {
        (Some(dir), Some(exe)) if !exe.is_empty() => Some(Path::new(dir).join(exe).to_string_lossy().to_string()),
        _ => None,
    };
    let uri = match (&m.catalog_namespace, &m.catalog_item_id, &m.app_name) {
        (Some(ns), Some(id), Some(app)) => Some(format!(
            "com.epicgames.launcher://apps/{ns}%3A{id}%3A{app}?action=launch&silent=true"
        )),
        (_, _, Some(app)) => Some(format!("com.epicgames.launcher://apps/{app}?action=launch&silent=true")),
        _ => None,
    };
    if uri.is_none() && exe.is_none() {
        return None;
    }
    Some(Candidate {
        key: Candidate::make_key(uri.as_deref(), exe.as_deref(), None),
        name,
        kind: "game".into(),
        source: "epic".into(),
        path: exe,
        launch_uri: uri,
        args: None,
        working_dir: None,
        install_dir: install,
        steam_appid: None,
        verified: true,
        ignored: false,
    })
}

const MANIFESTS: &str = r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests";

/// An installed Epic game's size, as the launcher recorded it in its `.item`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemSize {
    pub app_name: Option<String>,
    pub install_location: Option<String>,
    /// `InstallSize`, in bytes.
    pub size: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SizeFields {
    app_name: Option<String>,
    install_location: Option<String>,
    install_size: Option<u64>,
    #[serde(default, rename = "bIsIncompleteInstall")]
    b_is_incomplete_install: bool,
}

pub fn parse_size(src: &str) -> Option<ItemSize> {
    let m: SizeFields = serde_json::from_str(src).ok()?;
    let size = m.install_size.filter(|&b| b > 0 && !m.b_is_incomplete_install)?;
    Some(ItemSize { app_name: m.app_name.filter(|s| !s.is_empty()), install_location: m.install_location.filter(|s| !s.is_empty()), size })
}

/// Every complete Epic install's recorded size. Read only.
pub fn manifest_sizes() -> Vec<ItemSize> {
    let Ok(rd) = std::fs::read_dir(MANIFESTS) else { return Vec::new() };
    rd.flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("item")))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .filter_map(|s| parse_size(&s))
        .collect()
}

pub fn scan() -> Vec<Candidate> {
    let dir = Path::new(MANIFESTS);
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("item")))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .filter_map(|s| parse_item(&s))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_game_manifest() {
        let src = r#"{"DisplayName":"Fortnite","InstallLocation":"C:\\Program Files\\Epic Games\\Fortnite",
            "LaunchExecutable":"FortniteGame/Binaries/Win64/FortniteLauncher.exe","AppName":"Fortnite",
            "CatalogNamespace":"fn","CatalogItemId":"4fe7","AppCategories":["public","games","applications"]}"#;
        let c = parse_item(src).unwrap();
        assert_eq!(c.name, "Fortnite");
        assert!(c.launch_uri.unwrap().starts_with("com.epicgames.launcher://apps/fn%3A4fe7%3AFortnite"));
    }

    #[test]
    fn reads_install_size() {
        let src = r#"{"DisplayName":"Northwind Rally","InstallLocation":"D:\\Epic\\Northwind","AppName":"Gull","InstallSize":21474836480}"#;
        let s = parse_size(src).unwrap();
        assert_eq!(s.size, 21_474_836_480);
        assert_eq!(s.app_name.as_deref(), Some("Gull"));
        assert!(parse_size(r#"{"AppName":"Gull"}"#).is_none(), "no size recorded");
        assert!(parse_size(r#"{"AppName":"Gull","InstallSize":5,"bIsIncompleteInstall":true}"#).is_none());
    }

    #[test]
    fn skips_incomplete_installs() {
        let src = r#"{"DisplayName":"Northwind Rally","AppName":"Gull","bIsIncompleteInstall":true}"#;
        assert!(parse_item(src).is_none());
        let done = r#"{"DisplayName":"Northwind Rally","AppName":"Gull","bIsIncompleteInstall":false}"#;
        assert!(parse_item(done).is_some());
    }

    #[test]
    fn skips_engines() {
        let src = r#"{"DisplayName":"Unreal Engine","AppName":"UE_5","AppCategories":["engines"]}"#;
        assert!(parse_item(src).is_none());
    }
}
