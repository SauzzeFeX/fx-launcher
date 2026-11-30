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

/// Config.wtf name (lowercase) and a readable name (the WoW menu's where it has one).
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
    ("graphicsquality", "Graphics quality preset"),
    ("renderscale", "Render scale"),
    ("gxapi", "Graphics API"),
    ("vsync", "Vertical sync"),
    ("lowlatencymode", "Low latency mode"),
    ("maxfps", "Max foreground FPS"),
    ("usemaxfps", "Max foreground FPS on/off"),
    ("maxfpsbk", "Max background FPS"),
    ("usemaxfpsbk", "Max background FPS on/off"),
    // Raid and battleground settings (used there when enabled).
    ("raidsettingsenabled", "Raid and battleground settings on/off"),
    ("raidgraphicsquality", "Raid graphics quality preset"),
    ("raidgraphicsviewdistance", "Raid view distance"),
    ("raidgraphicsenvironmentdetail", "Raid environment detail"),
    ("raidgraphicsgroundclutter", "Raid ground clutter"),
    ("raidgraphicsparticledensity", "Raid particle density"),
    ("raidgraphicsspelldensity", "Raid spell density"),
    ("raidgraphicsshadowquality", "Raid shadow quality"),
    ("raidgraphicstextureresolution", "Raid texture resolution"),
    ("raidgraphicsliquiddetail", "Raid liquid detail"),
    ("raidgraphicsssao", "Raid SSAO"),
    ("raidgraphicsdeptheffects", "Raid depth effects"),
    ("raidgraphicscomputeeffects", "Raid compute effects"),
    ("raidgraphicsprojectedtextures", "Raid projected textures"),
    ("raidgraphicsoutlinemode", "Raid outline mode"),
    // Console-only distance, detail and streaming settings.
    ("farclip", "Draw distance (farclip)"),
    ("horizonstart", "Horizon start"),
    ("horizonclip", "Horizon clip"),
    ("terrainloddist", "Terrain detail distance"),
    ("wmoloddist", "Building detail distance"),
    ("entityloddist", "Object detail distance"),
    ("entitylodoffset", "Object detail offset"),
    ("doodadlodscale", "Doodad detail scale"),
    ("lodobjectcullsize", "Small object cull size"),
    ("lodobjectfadescale", "Object fade distance"),
    ("lodobjectminsize", "Object minimum size"),
    ("particlemtdensity", "Multithreaded particle density"),
    ("worldpreloadnoncritical", "World preload (non-critical)"),
    ("worldpreloadhighrestextures", "World preload (high-res textures)"),
    ("preloadstreamingdistobject", "Streaming preload distance (objects)"),
    ("preloadstreamingdistterrain", "Streaming preload distance (terrain)"),
    ("preloadloadingdistobject", "Loading preload distance (objects)"),
    ("preloadloadingdistterrain", "Loading preload distance (terrain)"),
    ("preloadplayermodels", "Preload player models"),
    ("worldviewcullmaxjobs", "World cull jobs"),
    ("locateviewermaxjobs", "Viewer locate jobs"),
];

/// Most names shown in a "settings changed" note; the rest are counted.
const MAX_LISTED: usize = 4;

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

/// A short list for a note: "A, B, C, D and 3 more".
pub fn list(names: &[&str]) -> String {
    if names.len() <= MAX_LISTED {
        return names.join(", ");
    }
    format!("{} and {} more", names[..MAX_LISTED].join(", "), names.len() - MAX_LISTED)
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

    const CFG: &str = "SET accountName \"secret-account\"\r\nSET realmName \"Somewhere\"\r\nSET graphicsViewDistance \"1\"\r\nSET RenderScale \"1.5\"\r\nSET GxApi \"d3d12\"\r\nSET raidGraphicsViewDistance \"0\"\r\nSET RAIDfarclip \"1500\"\r\nSET graphicsParticleDensity \"3\"\r\nSET maxFPS \"180\"\r\nSET graphicsShadowQuality \"x y\"\r\ngarbage\r\n";

    #[test]
    fn keeps_only_listed_settings() {
        let s = parse(CFG);
        assert_eq!(s.get("graphicsviewdistance").map(String::as_str), Some("1"));
        assert_eq!(s.get("renderscale").map(String::as_str), Some("1.5"));
        assert_eq!(s.get("gxapi").map(String::as_str), Some("d3d12"));
        assert_eq!(s.get("raidgraphicsviewdistance").map(String::as_str), Some("0"));
        // RAIDfarclip isn't listed (only the menu raid settings are).
        assert_eq!(s.len(), 6, "{s:?}");
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("secret") && !json.contains("Somewhere") && !json.contains("1500"), "{json}");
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

    #[test]
    fn long_change_lists_are_shortened() {
        assert_eq!(list(&["A", "B"]), "A, B");
        assert_eq!(list(&["A", "B", "C", "D", "E", "F"]), "A, B, C, D and 2 more");
    }

    #[test]
    fn every_listed_name_is_lowercase_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for (k, _) in KEYS {
            assert_eq!(*k, k.to_ascii_lowercase());
            assert!(seen.insert(*k), "{k} twice");
        }
    }
}
