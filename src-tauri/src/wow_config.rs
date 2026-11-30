//! WoW's graphics settings, read from `WTF\Config.wtf` after the game closes
//! (WoW writes the file on exit). Read-only: FX never writes this file.
//!
//! Only a fixed list of performance settings is kept, so nothing else in the
//! file (account or realm names) leaves it. Reports carry these so sessions
//! at different settings aren't treated as the same game's normal range.

use std::collections::BTreeMap;

use crate::models::Item;

/// The file is a few KB; anything far bigger isn't WoW's.
const MAX_FILE: u64 = 1 << 20;

/// Config.wtf name (lowercase) and the name shown in the WoW menu.
const KEYS: &[(&str, &str)] = &[
    ("graphicsviewdistance", "View distance"),
    ("graphicsenvironmentdetail", "Environment detail"),
    ("graphicsgroundclutter", "Ground clutter"),
    ("graphicsparticledensity", "Particle density"),
    ("graphicsspelldensity", "Spell density"),
    ("graphicsshadowquality", "Shadow quality"),
    ("graphicstextureresolution", "Texture resolution"),
    ("graphicsliquiddetail", "Liquid detail"),
    ("graphicsssao", "SSAO"),
    ("graphicsdeptheffects", "Depth effects"),
    ("graphicscomputeeffects", "Compute effects"),
    ("graphicsprojectedtextures", "Projected textures"),
    ("graphicsoutlinemode", "Outline mode"),
    ("renderscale", "Render scale"),
    ("gxapi", "Graphics API"),
    ("maxfps", "Max foreground FPS"),
    ("usemaxfps", "Max foreground FPS on/off"),
];

/// The listed settings from a Config.wtf. Missing ones (at WoW's default)
/// are left out; values that don't look like a setting are dropped.
pub fn parse(src: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for line in src.trim_start_matches('\u{feff}').lines() {
        let mut it = line.split_whitespace();
        let (Some(set), Some(name)) = (it.next(), it.next()) else { continue };
        let rest = it.collect::<Vec<_>>().join(" ");
        if !set.eq_ignore_ascii_case("SET") {
            continue;
        }
        let name = name.to_ascii_lowercase();
        if !KEYS.iter().any(|(k, _)| *k == name) {
            continue;
        }
        let v = rest.trim().trim_matches('"');
        if !v.is_empty() && v.len() <= 16 && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
            out.insert(name, v.to_string());
        }
    }
    out
}

/// The game's current settings, or None for other games or when the file
/// can't be read.
pub fn read(item: &Item) -> Option<BTreeMap<String, String>> {
    let p = crate::wow_addon::edition_dir(item)?.join("WTF").join("Config.wtf");
    let meta = std::fs::metadata(&p).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return None;
    }
    let bytes = std::fs::read(&p).ok()?;
    let s = parse(&String::from_utf8_lossy(&bytes));
    (!s.is_empty()).then_some(s)
}

/// Menu names of the settings that differ, in a stable order.
pub fn changed(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> Vec<&'static str> {
    KEYS.iter().filter(|(k, _)| a.get(*k) != b.get(*k)).map(|(_, label)| *label).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bom_and_extra_spaces() {
        let s = parse("\u{feff}SET  graphicsViewDistance   \"2\"\nset gxapi \"d3d11\"\n");
        assert_eq!(s.get("graphicsviewdistance").map(String::as_str), Some("2"));
        assert_eq!(s.get("gxapi").map(String::as_str), Some("d3d11"));
    }

    const CFG: &str = "SET accountName \"secret-account\"\r\nSET realmName \"Somewhere\"\r\nSET graphicsViewDistance \"1\"\r\nSET RenderScale \"1.5\"\r\nSET GxApi \"d3d12\"\r\nSET raidGraphicsViewDistance \"0\"\r\nSET graphicsParticleDensity \"3\"\r\nSET maxFPS \"180\"\r\nSET graphicsShadowQuality \"x y\"\r\ngarbage\r\n";

    #[test]
    fn keeps_only_listed_settings() {
        let s = parse(CFG);
        assert_eq!(s.get("graphicsviewdistance").map(String::as_str), Some("1"));
        assert_eq!(s.get("renderscale").map(String::as_str), Some("1.5"));
        assert_eq!(s.get("gxapi").map(String::as_str), Some("d3d12"));
        assert_eq!(s.len(), 5, "{s:?}");
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("secret") && !json.contains("Somewhere") && !json.contains("raid"), "{json}");
    }

    #[test]
    fn names_what_changed() {
        let a = parse(CFG);
        let mut b = a.clone();
        b.insert("graphicsviewdistance".into(), "3".into());
        b.remove("renderscale");
        assert_eq!(changed(&a, &b), vec!["View distance", "Render scale"]);
        assert!(changed(&a, &a).is_empty());
    }
}
