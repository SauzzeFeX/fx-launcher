//! The fixed list of things "Free up space" can clean. Every folder is
//! resolved here, in Rust; the page only ever sends an id.

use std::path::PathBuf;

/// Where a cleanable folder lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Root {
    /// A folder under %LOCALAPPDATA%. Temporary files are `Local("Temp")`,
    /// Windows' own place for them, never %TEMP%: that can point anywhere.
    Local(&'static str),
    /// A folder at the top of the Windows drive, such as `C:\AMD`.
    SystemDrive(&'static str),
}

/// How old something must be, and what counts as one thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// Each file on its own (caches: any file not in use).
    File,
    /// Each top-level file or folder as a whole: a folder goes only when
    /// nothing inside it is newer than the age limit.
    TopEntry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Old { roots: &'static [Root], min_age_days: u32, unit: Unit },
    RecycleBin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    Nothing,
    /// The program must be closed first.
    Closed { process: &'static str, app: &'static str },
    /// No game FX launched may be running.
    NoGame,
}

#[derive(Debug)]
pub struct Target {
    pub id: &'static str,
    pub title: &'static str,
    /// What it is, in plain words.
    pub what: &'static str,
    /// What the user will notice afterwards.
    pub after: &'static str,
    /// Windows or an app makes it again by itself.
    pub rebuilt: bool,
    /// Picked by "Pick the safe ones".
    pub preselect: bool,
    /// Shown in amber: there's a real downside.
    pub caution: bool,
    pub wait: Wait,
    pub how: How,
}

pub const TARGETS: &[Target] = &[
    Target {
        id: "temp-user",
        title: "Old temporary files",
        what: "Scratch files apps and installers saved while working and forgot to throw away. Only ones untouched for over a week; anything an app still has open is left alone. Windows does the same cleanup itself when Storage Sense is on.",
        after: "Nothing changes for you. Apps make new temporary files when they need them.",
        rebuilt: true,
        preselect: true,
        caution: false,
        wait: Wait::Nothing,
        how: How::Old { roots: &[Root::Local("Temp")], min_age_days: 7, unit: Unit::TopEntry },
    },
    Target {
        id: "steam-web",
        title: "Steam's web cache",
        what: "Pictures and pages Steam saved from the store and community pages. Steam downloads them again when it needs them.",
        after: "The Steam store may load a little slower the first time.",
        rebuilt: true,
        preselect: true,
        caution: false,
        wait: Wait::Closed { process: "steam.exe", app: "Steam" },
        how: How::Old { roots: &[Root::Local(r"Steam\htmlcache")], min_age_days: 0, unit: Unit::File },
    },
    Target {
        id: "shaders",
        title: "Saved game shaders",
        what: "Your graphics driver saves each game's graphics instructions so it doesn't have to work them out again. Clearing them is safe and nothing breaks, but games stutter or hitch for a while as they're rebuilt, and the cache grows back. Only worth it if you're really short on space, or a driver update caused glitches.",
        after: "Games may stutter for the first few minutes, or the first time you visit each area, until the shaders are rebuilt.",
        rebuilt: true,
        preselect: false,
        caution: true,
        wait: Wait::NoGame,
        how: How::Old {
            roots: &[
                Root::Local(r"NVIDIA\DXCache"),
                Root::Local(r"NVIDIA\GLCache"),
                Root::Local("D3DSCache"),
                Root::Local(r"AMD\DxCache"),
                Root::Local(r"AMD\DxcCache"),
                Root::Local(r"AMD\VkCache"),
            ],
            min_age_days: 0,
            unit: Unit::File,
        },
    },
    Target {
        id: "crash-dumps",
        title: "Old crash reports",
        what: "Files Windows saves when an app crashes, older than a month. Developers use them to find bugs; unless you're sending a crash report, you don't need them.",
        after: "Nothing changes. If you're troubleshooting a crash right now, keep them.",
        rebuilt: false,
        preselect: false,
        caution: false,
        wait: Wait::Nothing,
        how: How::Old { roots: &[Root::Local("CrashDumps")], min_age_days: 30, unit: Unit::TopEntry },
    },
    Target {
        id: "driver-leftovers",
        title: "Old driver installers",
        what: "Setup files AMD and NVIDIA unpack when you install a graphics driver, older than a month. The driver is already installed and doesn't use them.",
        after: "Nothing changes. Reinstalling that exact driver version means downloading it again.",
        rebuilt: false,
        preselect: false,
        caution: false,
        wait: Wait::Nothing,
        how: How::Old { roots: &[Root::SystemDrive("AMD"), Root::SystemDrive("NVIDIA")], min_age_days: 30, unit: Unit::TopEntry },
    },
    Target {
        id: "recycle-bin",
        title: "Recycle Bin",
        what: "Files you already deleted. Once it's emptied, they can't be brought back.",
        after: "The Recycle Bin is empty. Those files are gone for good.",
        rebuilt: false,
        preselect: false,
        caution: true,
        wait: Wait::Nothing,
        how: How::RecycleBin,
    },
];

pub fn target(id: &str) -> Option<&'static Target> {
    TARGETS.iter().find(|t| t.id == id)
}

fn local_app_data() -> Option<PathBuf> {
    crate::win::known_folder(&windows::Win32::UI::Shell::FOLDERID_LocalAppData)
}

fn system_drive() -> Option<PathBuf> {
    let w = crate::win::known_folder(&windows::Win32::UI::Shell::FOLDERID_Windows)?;
    w.ancestors().last().map(PathBuf::from)
}

/// The Windows known folder `root` sits in, and the path below it, if
/// Windows can say where it is. The folder may not exist.
pub fn resolve(root: Root) -> Option<(PathBuf, &'static str)> {
    match root {
        Root::Local(sub) => local_app_data().map(|d| (d, sub)),
        Root::SystemDrive(sub) => system_drive().map(|d| (d, sub)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_texts_filled() {
        for (i, t) in TARGETS.iter().enumerate() {
            assert!(TARGETS[..i].iter().all(|o| o.id != t.id), "{} twice", t.id);
            assert!(!t.title.is_empty() && !t.what.is_empty() && !t.after.is_empty(), "{}", t.id);
            assert!(!(t.preselect && t.caution), "{}: a cautioned item is never picked for the user", t.id);
        }
        assert!(!target("shaders").unwrap().preselect, "shader cache is never in a one-click clean");
    }

    #[test]
    fn roots_resolve_under_the_right_folders() {
        let (drive, sub) = resolve(Root::SystemDrive("AMD")).unwrap();
        let sd = drive.join(sub);
        assert_eq!(sd.components().count(), 3, "{sd:?}");
        let (local, sub) = resolve(Root::Local("Temp")).unwrap();
        assert!(local.ends_with(r"AppData\Local") && sub == "Temp", "{local:?}");
    }
}
