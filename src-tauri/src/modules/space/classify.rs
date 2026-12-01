//! What each folder on the disk map is: a colour group and, for well-known
//! names, one plain sentence. Paths are compared lower-case, without `\\?\`.

use std::collections::HashMap;

use serde::Serialize;

use super::scan::{Kind, Tree};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Cat {
    Games,
    Launchers,
    Apps,
    Yours,
    Videos,
    Cleanable,
    Windows,
    Other,
}

impl Cat {
    fn hint(self) -> Option<&'static str> {
        Some(match self {
            Cat::Games => "A game. To free this space, uninstall it from its launcher.",
            Cat::Launchers => "A game launcher and its own files.",
            Cat::Apps => "Installed apps and the data they keep.",
            Cat::Yours => "Your own files. FX never deletes these.",
            Cat::Videos => "Your videos and recordings. FX never deletes these.",
            Cat::Cleanable => "Something the Clean up tab can clear.",
            Cat::Windows => "Part of Windows. Leave it to Windows.",
            Cat::Other => return None,
        })
    }
}

/// Well-known names, wherever they are. Checked before the group's own sentence.
const NAMED: &[(&str, &str)] = &[
    ("pagefile.sys", "Windows' page file: extra memory on the drive. Windows sizes it itself."),
    ("hiberfil.sys", "Where Windows saves memory for Hibernate and Fast Startup."),
    ("swapfile.sys", "Extra memory on the drive that Windows uses for some apps."),
    ("winsxs", "Windows' store of its own parts. It looks bigger than it is, since many files are shared with the rest of Windows. Never delete it by hand."),
    ("system volume information", "Restore points and other data only Windows can open."),
    ("$recycle.bin", "The Recycle Bin."),
    ("windows.old", "Your previous version of Windows, kept so you can go back after an upgrade."),
    ("steamapps", "Steam's games, downloads and workshop items."),
    ("shadercache", "Steam's saved shaders for each game. Steam makes them again if they're cleared."),
    ("appdata", "Settings, saves and caches your apps keep for you."),
    ("programdata", "Data apps share between everyone who uses this PC."),
    ("driverstore", "Copies of the drivers Windows has installed."),
];

/// Groups for known places, as lower-case plain paths. The deepest match wins.
#[derive(Debug, Default)]
pub struct Places(HashMap<String, Cat>);

impl Places {
    pub fn add(&mut self, path: &str, cat: Cat) {
        let p = path.strip_prefix(r"\\?\").unwrap_or(path).trim_end_matches('\\').to_lowercase();
        if p.len() > 2 {
            self.0.insert(p, cat);
        }
    }

    /// `path` (lower-case, plain) is a known place or holds one.
    pub fn covers_known(&self, path: &str) -> bool {
        self.0.keys().any(|k| k == path || k.strip_prefix(path).is_some_and(|rest| rest.starts_with('\\')))
    }

    /// The group of node `i`: its own, or the nearest folder above it with one.
    /// Everything inside a game folder is a game.
    pub fn cat(&self, t: &Tree, i: u32) -> Cat {
        let chain = t.path_of(i);
        let mut path = String::new();
        let mut found = Cat::Other;
        for (k, &n) in chain.iter().enumerate() {
            let node = &t.nodes[n as usize];
            if k > 0 {
                path.push('\\');
            }
            path.push_str(&node.name.to_lowercase());
            if node.sealed {
                return Cat::Games;
            }
            if let Some(c) = self.0.get(&path) {
                found = *c;
            }
        }
        found
    }
}

/// One plain sentence about node `i`, if FX has one.
pub fn hint(t: &Tree, i: u32, cat: Cat) -> Option<&'static str> {
    let n = &t.nodes[i as usize];
    if n.kind == Kind::Link {
        return Some("A shortcut to another folder. FX doesn't follow it, so its size counts where it really is.");
    }
    let name = n.name.to_lowercase();
    NAMED.iter().find(|(k, _)| *k == name).map(|(_, h)| *h).or_else(|| cat.hint())
}

/// The full path of node `i`, for the drive root `C:` as `C:\`.
#[cfg(test)]
fn path(t: &Tree, i: u32) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let mut n = i;
    while n != super::scan::NO_PARENT {
        parts.push(&t.nodes[n as usize].name);
        n = t.nodes[n as usize].parent;
    }
    parts.reverse();
    let s = parts.join("\\");
    if parts.len() == 1 { format!("{s}\\") } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::space::scan::{Node, NO_PARENT};

    fn tree(paths: &[(&str, bool)]) -> Tree {
        let mut t = Tree::default();
        t.nodes.push(Node { name: "C:".into(), parent: NO_PARENT, kind: Kind::Folder, bytes: 0, children: vec![], denied: false, sealed: false });
        for (p, sealed) in paths {
            let mut at = 0u32;
            for part in p.split('\\') {
                let found = t.nodes[at as usize].children.iter().copied().find(|&c| &*t.nodes[c as usize].name == part);
                at = match found {
                    Some(c) => c,
                    None => {
                        let i = t.nodes.len() as u32;
                        t.nodes.push(Node { name: part.into(), parent: at, kind: Kind::Folder, bytes: 0, children: vec![], denied: false, sealed: false });
                        t.nodes[at as usize].children.push(i);
                        i
                    }
                };
            }
            t.nodes[at as usize].sealed = *sealed;
        }
        t
    }

    fn at(t: &Tree, p: &str) -> u32 {
        (0..t.nodes.len() as u32).find(|&i| path(t, i).eq_ignore_ascii_case(p)).unwrap()
    }

    #[test]
    fn the_deepest_known_place_wins_and_games_stay_games() {
        let t = tree(&[
            (r"Users\me\AppData\Local\Temp\x", false),
            (r"Users\me\Documents\notes", false),
            (r"Program Files (x86)\Steam\steamapps\common\Quest", true),
            (r"Program Files (x86)\Steam\config", false),
            (r"Windows\WinSxS", false),
            (r"Random\stuff", false),
        ]);
        let mut p = Places::default();
        p.add(r"\\?\C:\Users\me", Cat::Yours);
        p.add(r"C:\Users\me\AppData", Cat::Apps);
        p.add(r"C:\Users\me\AppData\Local\Temp\", Cat::Cleanable);
        p.add(r"C:\Program Files (x86)", Cat::Apps);
        p.add(r"C:\Program Files (x86)\Steam", Cat::Launchers);
        p.add(r"C:\Program Files (x86)\Steam\steamapps", Cat::Games);
        p.add(r"C:\Windows", Cat::Windows);
        p.add("C:", Cat::Windows); // too short: ignored
        assert_eq!(p.cat(&t, at(&t, r"C:\Users\me\AppData\Local\Temp\x")), Cat::Cleanable);
        assert_eq!(p.cat(&t, at(&t, r"C:\Users\me\AppData\Local")), Cat::Apps);
        assert_eq!(p.cat(&t, at(&t, r"C:\Users\me\Documents\notes")), Cat::Yours);
        assert_eq!(p.cat(&t, at(&t, r"C:\Program Files (x86)\Steam\config")), Cat::Launchers);
        assert_eq!(p.cat(&t, at(&t, r"C:\Program Files (x86)\Steam\steamapps\common")), Cat::Games);
        assert_eq!(p.cat(&t, at(&t, r"C:\Program Files (x86)\Steam\steamapps\common\Quest")), Cat::Games);
        assert_eq!(p.cat(&t, at(&t, r"C:\Random\stuff")), Cat::Other);
        assert_eq!(p.cat(&t, 0), Cat::Other);
        let sxs = at(&t, r"C:\Windows\WinSxS");
        assert!(hint(&t, sxs, Cat::Windows).unwrap().starts_with("Windows' store"));
        assert_eq!(hint(&t, at(&t, r"C:\Random"), Cat::Other), None);
        assert_eq!(path(&t, 0), r"C:\");
    }
}
