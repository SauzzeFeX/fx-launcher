//! PC discovery. Scanners only read the registry and file system; nothing is
//! added to the library until the user approves it in the review modal.

pub mod epic;
pub mod filters;
pub mod folder;
pub mod registry;
pub mod startmenu;
pub mod steam;
pub mod vdf;

use std::collections::{HashMap, HashSet};

use crate::models::Candidate;

fn under(path: &str, dir: &str) -> bool {
    let p = path.to_ascii_lowercase().replace('/', "\\");
    let d = dir.to_ascii_lowercase().replace('/', "\\");
    let d = d.trim_end_matches('\\');
    p.starts_with(d) && p[d.len()..].starts_with('\\')
}

/// Merges store results with Start Menu results. Shortcuts that point inside
/// a store game's install folder are dropped as duplicates.
pub fn merge(store: Vec<Candidate>, shortcuts: Vec<Candidate>) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    let mut seen = HashSet::new();
    let mut seen_paths = HashSet::new();
    for c in store {
        if let Some(p) = &c.path {
            if !seen_paths.insert(p.to_ascii_lowercase()) {
                continue;
            }
        }
        if seen.insert(c.key.clone()) {
            out.push(c);
        }
    }
    let store_dirs: Vec<String> = out
        .iter()
        .filter_map(|c| c.install_dir.clone())
        .filter(|d| !filters::is_broad_dir(std::path::Path::new(d)))
        .collect();
    for c in shortcuts {
        let Some(p) = &c.path else { continue };
        if seen_paths.contains(&p.to_ascii_lowercase()) || store_dirs.iter().any(|d| under(p, d)) {
            continue;
        }
        if seen.insert(c.key.clone()) {
            out.push(c);
        }
    }
    out
}

/// Full automatic scan, minus what is already in the library.
pub fn scan_all() -> Vec<Candidate> {
    let mut store = steam::scan();
    store.extend(epic::scan());
    store.extend(registry::scan());
    merge(store, startmenu::scan())
}

/// Drops library items, flags ignored ones, and (when `include_stored`) appends
/// stored ignored entries this scan didn't find, so an accidental ignore can
/// always be reviewed and undone.
pub fn apply_lists(
    found: Vec<Candidate>,
    library: &HashSet<String>,
    ignored: &HashMap<String, Option<Candidate>>,
    include_stored: bool,
) -> Vec<Candidate> {
    let mut seen = HashSet::new();
    let mut out: Vec<Candidate> = found
        .into_iter()
        .filter(|c| !library.contains(&c.key))
        .map(|mut c| {
            c.ignored = ignored.contains_key(&c.key);
            seen.insert(c.key.clone());
            c
        })
        .collect();
    if include_stored {
        let mut extra: Vec<Candidate> = ignored
            .iter()
            .filter(|(k, _)| !seen.contains(*k) && !library.contains(*k))
            .filter_map(|(_, c)| c.clone())
            .collect();
        extra.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        out.extend(extra);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(key: &str, path: Option<&str>, dir: Option<&str>) -> Candidate {
        Candidate {
            key: key.into(),
            name: key.into(),
            kind: "game".into(),
            source: "x".into(),
            path: path.map(Into::into),
            launch_uri: None,
            args: None,
            working_dir: None,
            install_dir: dir.map(Into::into),
            steam_appid: None,
            verified: true,
            ignored: false,
        }
    }

    #[test]
    fn shortcuts_inside_store_dirs_are_dropped() {
        let store = vec![c("steam://1", None, Some(r"D:\Lib\steamapps\common\Celeste"))];
        let sc = vec![
            c("a", Some(r"D:\Lib\steamapps\common\Celeste\Celeste.exe"), None),
            c("b", Some(r"C:\Tools\Notepad++\notepad++.exe"), None),
            c("c", Some(r"D:\Lib\steamapps\common\CelesteMod\x.exe"), None),
        ];
        let keys: Vec<_> = merge(store, sc).into_iter().map(|c| c.key).collect();
        assert_eq!(keys, vec!["steam://1", "b", "c"]);
    }

    #[test]
    fn ignored_are_flagged_and_stored_ones_come_back() {
        let found = vec![c("lib", None, None), c("new", None, None), c("ign", None, None)];
        let library: HashSet<String> = ["lib".to_string()].into();
        let mut stored = c("gone", None, None);
        stored.ignored = true;
        let ignored: HashMap<String, Option<Candidate>> =
            [("ign".to_string(), None), ("gone".to_string(), Some(stored)), ("old".to_string(), None)].into();
        let out = apply_lists(found.clone(), &library, &ignored, true);
        let got: Vec<_> = out.iter().map(|c| (c.key.as_str(), c.ignored)).collect();
        assert_eq!(got, vec![("new", false), ("ign", true), ("gone", true)]);
        assert_eq!(apply_lists(found, &library, &ignored, false).len(), 2);
    }
}
