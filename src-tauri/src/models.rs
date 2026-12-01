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
    /// Wide art for the library reel. Games only; FX picks it. `Some("")`
    /// means the user picked their own cover, so the reel shows that instead.
    #[serde(default)]
    pub hero_path: Option<String>,
    /// The user's category ("Work", "Media"…); None = uncategorised.
    #[serde(default)]
    pub category: Option<String>,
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
    /// absent = unchanged, null or blank = uncategorised, string = that category
    #[serde(default, deserialize_with = "double_option")]
    pub category: Option<Option<String>>,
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
    /// The optional Origami dock skin (a folded-paper launcher on a screen edge).
    pub dock: DockSettings,
    /// Measure games started from FX in the background (opt-in), so each
    /// game's normal range is learned without dedicated test sessions.
    pub measure_games: bool,
}

/// Settings for the Origami dock. All values are clamped by `sanitized()`
/// (Rust) and again by the dock UI, so a hand-edited database can't break it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct DockSettings {
    pub enabled: bool,
    /// "top" | "left" | "right"
    pub edge: String,
    /// Position along the edge, 0..=1.
    pub pos: f64,
    /// Monitor name; empty = primary.
    pub monitor: String,
    /// Keep the telemetry strip showing.
    pub pinned: bool,
    /// While pinned: hide the FX mark and "now playing" for a slimmer strip.
    pub minimal: bool,
    /// Overall scale, 70..=140 (%).
    pub size: u32,
    /// Global shortcut that opens/closes the dock. Empty = none.
    pub hotkey: String,
    /// "classic" | "theme" | "custom"
    pub paper: String,
    /// Custom colours (hex) for the three strips, used when paper == "custom".
    pub color1: String,
    pub color2: String,
    pub color3: String,
    /// Number of game cards, 3..=8.
    pub games: u32,
    /// "recent" | "favorites"
    pub source: String,
    pub sounds: bool,
    /// Hide the corner tab while a game launched from FX is running (a pinned strip stays).
    pub hide_in_game: bool,
    /// Don't show the library window on startup.
    pub start_hidden: bool,
}

impl Default for DockSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            edge: "top".into(),
            pos: 0.5,
            monitor: String::new(),
            pinned: false,
            minimal: false,
            size: 100,
            hotkey: "Ctrl+Alt+Space".into(),
            paper: "classic".into(),
            color1: "#f3ede2".into(),
            color2: "#2a2c34".into(),
            color3: "#ff7a59".into(),
            games: 5,
            source: "recent".into(),
            sounds: true,
            hide_in_game: true,
            start_hidden: true,
        }
    }
}

impl DockSettings {
    pub fn sanitized(mut self) -> Self {
        if !matches!(self.edge.as_str(), "top" | "left" | "right") {
            self.edge = "top".into();
        }
        self.pos = if self.pos.is_finite() { self.pos.clamp(0.0, 1.0) } else { 0.5 };
        self.size = self.size.clamp(70, 140);
        self.games = self.games.clamp(3, 8);
        if !matches!(self.paper.as_str(), "classic" | "theme" | "custom") {
            self.paper = "classic".into();
        }
        if !matches!(self.source.as_str(), "recent" | "favorites") {
            self.source = "recent".into();
        }
        self
    }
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
            dock: DockSettings::default(),
            measure_games: false,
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

#[cfg(test)]
mod dock_settings_tests {
    use super::{AppSettings, DockSettings};

    #[test]
    fn old_settings_without_dock_still_load() {
        let s: AppSettings = serde_json::from_str(r#"{"theme":"ember","minimizeToTray":true}"#).unwrap();
        assert_eq!(s.theme, "ember");
        assert!(s.minimize_to_tray);
        assert_eq!(s.dock, DockSettings::default());
        let s: AppSettings = serde_json::from_str(r#"{"dock":{"enabled":true}}"#).unwrap();
        assert!(s.dock.enabled);
        assert_eq!(s.dock.hotkey, "Ctrl+Alt+Space");
    }

    #[test]
    fn dock_settings_are_clamped() {
        let d = DockSettings { edge: "bottom".into(), pos: f64::NAN, size: 500, games: 0, paper: "x".into(), source: "y".into(), ..Default::default() }.sanitized();
        assert_eq!((d.edge.as_str(), d.pos, d.size, d.games, d.paper.as_str(), d.source.as_str()), ("top", 0.5, 140, 3, "classic", "recent"));
    }
}
