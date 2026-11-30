use serde::{Deserialize, Serialize};

/// A launchable entry in the library.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: i64,
    pub name: String,
    /// "game" or "app"
    pub kind: String,
    /// steam | epic | gog | battlenet | riot | ubisoft | ea | startmenu | folder | manual
    pub source: String,
    /// Executable path (or a .lnk path for shortcuts that could not be resolved).
    pub path: Option<String>,
    /// URI launch target such as `steam://rungameid/570`.
    pub launch_uri: Option<String>,
    pub args: Option<String>,
    pub working_dir: Option<String>,
    pub install_dir: Option<String>,
    pub steam_appid: Option<u32>,
    pub artwork_path: Option<String>,
    pub icon_path: Option<String>,
    pub favorite: bool,
    pub hidden: bool,
    pub optimize_on_launch: bool,
    pub total_playtime_seconds: i64,
    pub last_played: Option<i64>,
    pub added_at: i64,
}

/// Something discovered on the PC that the user has not yet added or ignored.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    /// Stable identity used for de-duplication and the ignore list.
    pub key: String,
    pub name: String,
    pub kind: String,
    pub source: String,
    pub path: Option<String>,
    pub launch_uri: Option<String>,
    pub args: Option<String>,
    pub working_dir: Option<String>,
    pub install_dir: Option<String>,
    pub steam_appid: Option<u32>,
    /// True for store-verified games (pre-checked in the review modal).
    pub verified: bool,
    /// On the ignore list. Still returned by scans so an accidental ignore can be undone.
    #[serde(default)]
    pub ignored: bool,
}

impl Candidate {
    /// Builds the identity key: URI when present, otherwise the lower-cased path.
    pub fn make_key(launch_uri: Option<&str>, path: Option<&str>, args: Option<&str>) -> String {
        if let Some(uri) = launch_uri {
            return uri.to_ascii_lowercase();
        }
        let mut key = path.unwrap_or_default().replace('/', "\\").to_lowercase();
        if let Some(a) = args.filter(|a| !a.trim().is_empty()) {
            key.push_str(" | ");
            key.push_str(&a.trim().to_lowercase());
        }
        key
    }
}

/// Partial update sent from the frontend. Absent fields are left unchanged.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemPatch {
    pub name: Option<String>,
    pub kind: Option<String>,
    /// absent = unchanged, null = clear, string = set
    #[serde(default, deserialize_with = "double_option")]
    pub args: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub working_dir: Option<Option<String>>,
    pub favorite: Option<bool>,
    pub hidden: Option<bool>,
    pub optimize_on_launch: Option<bool>,
}

fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[cfg(test)]
mod patch_tests {
    use super::ItemPatch;

    #[test]
    fn null_clears_absent_keeps() {
        let p: ItemPatch = serde_json::from_str(r#"{"args":null}"#).unwrap();
        assert_eq!(p.args, Some(None));
        assert_eq!(p.working_dir, None);
        let p: ItemPatch = serde_json::from_str(r#"{"workingDir":"C:\\x"}"#).unwrap();
        assert_eq!(p.working_dir, Some(Some("C:\\x".into())));
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub auto_scan_on_startup: bool,
    pub minimize_to_tray: bool,
    pub reduced_motion: bool,
    pub steamgriddb_key: String,
    pub first_run_done: bool,
    /// Accent preset id: aurora, ember, verdant, ocean, sakura, mono, or "custom".
    pub theme: String,
    pub appearance: Appearance,
    /// Check Blizzard's version server / Steam for game updates and alert.
    pub check_for_updates: bool,
}

/// User-tunable look. Applied as CSS variables by src/lib/theme.ts, which
/// also clamps every value, so a hand-edited database can't break the UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Appearance {
    /// Used when theme == "custom" (hex colors).
    pub accent: String,
    pub accent2: String,
    /// Window background tint (hex).
    pub background: String,
    /// Panel opacity, 20..=100 (%).
    pub glass_opacity: u32,
    /// Backdrop blur in px, 0..=40.
    pub blur: u32,
    /// Card corner radius in px, 0..=28.
    pub card_radius: u32,
    /// Minimum card width in px, 110..=260.
    pub card_size: u32,
    /// Ambient glow strength, 0..=100 (%).
    pub ambient: u32,
    pub show_card_titles: bool,
    /// "segoe" | "bahnschrift" | "system" | "mono"
    pub font: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            accent: "#a78bfa".into(),
            accent2: "#22d3ee".into(),
            background: "#09090b".into(),
            glass_opacity: 55,
            blur: 18,
            card_radius: 12,
            card_size: 156,
            ambient: 100,
            show_card_titles: true,
            font: "segoe".into(),
        }
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            auto_scan_on_startup: true,
            minimize_to_tray: false,
            reduced_motion: false,
            steamgriddb_key: String::new(),
            first_run_done: false,
            theme: "aurora".into(),
            appearance: Appearance::default(),
            check_for_updates: true,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtOption {
    pub url: String,
    pub thumb: String,
    pub source: String,
}

/// Event payload for launch progress.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchEvent {
    pub id: i64,
    /// optimizing | launching | running | exited | untracked | error
    pub state: String,
    pub message: Option<String>,
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
