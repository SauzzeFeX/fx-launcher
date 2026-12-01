//! "Free up space": measures and cleans the fixed catalog of leftovers.
//! The page sends ids only; every folder is resolved and checked here.

pub mod admin;
pub mod catalog;
pub mod classify;
pub mod clean;
pub mod cmds;
pub mod games;
pub mod layout;
pub mod map;
pub mod scan;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, TryLockError};

use serde::Serialize;

use catalog::{How, Target, Wait, TARGETS};
use clean::Tally;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    pub mount: String,
    pub total: u64,
    pub free: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetState {
    pub id: &'static str,
    pub title: &'static str,
    pub what: &'static str,
    pub after: &'static str,
    pub rebuilt: bool,
    pub preselect: bool,
    pub caution: bool,
    pub bytes: u64,
    pub files: u64,
    /// Why it can't be cleaned right now, in plain words.
    pub blocked: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub drives: Vec<Drive>,
    pub targets: Vec<TargetState>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub id: String,
    pub title: String,
    pub ok: bool,
    pub bytes: u64,
    pub files: u64,
    pub left: u64,
    /// One plain sentence; never a path.
    pub message: String,
}

/// Fixed sentences: nothing from the file system ends up in them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Unknown,
    Protected,
    RecycleBinRead,
    RecycleBinEmpty,
    LibraryRead,
}

impl Refusal {
    pub fn text(self) -> &'static str {
        match self {
            Refusal::Unknown => "FX doesn't know that item.",
            Refusal::LibraryRead => "FX couldn't read its game library, so it won't clean this until it can. Try again in a moment.",
            Refusal::Protected => "FX won't clean this here: the folder is somewhere FX keeps its hands off, such as a game, Steam library or OneDrive folder.",
            Refusal::RecycleBinRead => "Windows didn't say what's in the Recycle Bin.",
            Refusal::RecycleBinEmpty => "Windows couldn't empty the Recycle Bin.",
        }
    }
}

const NO_GAME: &str = "Close your game first: games use these files while they run.";

/// Folders a root may never be, sit inside, or hold.
pub struct Fence {
    profile: Option<PathBuf>,
    protected: Vec<PathBuf>,
    /// The game library couldn't be read: folders are refused, since a game could be anywhere.
    broken: bool,
}

impl Fence {
    pub fn build(db: &crate::db::Db) -> Self {
        use windows::Win32::UI::Shell::*;
        let known = |id| crate::win::known_folder(id);
        let mut raw: Vec<PathBuf> = [
            &FOLDERID_Windows,
            &FOLDERID_ProgramFiles,
            &FOLDERID_ProgramFilesX86,
            &FOLDERID_Documents,
            &FOLDERID_Desktop,
            &FOLDERID_Pictures,
            &FOLDERID_Videos,
            &FOLDERID_Downloads,
            &FOLDERID_Music,
        ]
        .into_iter()
        .filter_map(known)
        .collect();
        for var in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
            if let Some(v) = std::env::var_os(var).filter(|v| !v.is_empty()) {
                raw.push(PathBuf::from(v));
            }
        }
        if let Some(root) = crate::scanners::steam::steam_root() {
            raw.extend(crate::scanners::steam::library_dirs(&root));
        }
        let mut broken = false;
        match db.list_items() {
            Ok(items) => {
                for it in items.into_iter().filter(|i| i.kind == "game") {
                    raw.extend(it.install_dir.map(PathBuf::from));
                    raw.extend(it.path.as_deref().and_then(|p| Path::new(p).parent()).map(Path::to_path_buf));
                }
            }
            Err(_) => broken = true,
        }
        let protected = raw
            .into_iter()
            .map(|p| PathBuf::from(p.to_string_lossy().replace('/', "\\")))
            .filter(|p| p.components().count() > 1)
            .map(|p| clean::canon(&p).unwrap_or(p))
            .collect();
        let profile = known(&FOLDERID_Profile).map(|p| clean::canon(&p).unwrap_or(p));
        Fence { profile, protected, broken }
    }

    /// The target's existing, safe folders. Refused when the library couldn't be read,
    /// or when every existing folder sits somewhere FX keeps its hands off.
    fn roots(&self, t: &Target) -> Result<Vec<PathBuf>, Refusal> {
        let How::Old { roots, .. } = t.how else { return Ok(Vec::new()) };
        if self.broken {
            return Err(Refusal::LibraryRead);
        }
        let mut ok = Vec::new();
        let mut refused = false;
        for r in roots {
            let Some((base, sub)) = catalog::resolve(*r) else { continue };
            match clean::checked_root(&base, sub, self.profile.as_deref(), &self.protected) {
                Ok(Some(d)) if !ok.contains(&d) => ok.push(d),
                Ok(_) => {}
                Err(()) => refused = true,
            }
        }
        if refused && ok.is_empty() {
            return Err(Refusal::Protected);
        }
        Ok(ok)
    }
}

/// Lower-case names of running programs, or None when Windows wouldn't say.
fn running_names() -> Option<HashSet<String>> {
    let list = crate::procs::ProcReader::default().snapshot(&HashSet::new())?;
    Some(list.into_iter().map(|p| p.name.to_lowercase()).collect())
}

fn wait_block(t: &Target, procs: Option<&HashSet<String>>, game_running: bool) -> Option<String> {
    match t.wait {
        Wait::Nothing => None,
        Wait::Closed { process, app } => match procs {
            None => Some(format!("FX couldn't check whether {app} is open, so it leaves this alone. Try again in a moment.")),
            Some(p) => p.contains(process).then(|| format!("Close {app} first, then try again.")),
        },
        Wait::NoGame => game_running.then(|| NO_GAME.to_string()),
    }
}

pub fn measure_all(fence: &Fence, game_running: bool) -> Report {
    let procs = running_names();
    let now = clean::filetime_now();
    let targets = TARGETS
        .iter()
        .map(|t| {
            let mut s = TargetState {
                id: t.id,
                title: t.title,
                what: t.what,
                after: t.after,
                rebuilt: t.rebuilt,
                preselect: t.preselect,
                caution: t.caution,
                bytes: 0,
                files: 0,
                blocked: wait_block(t, procs.as_ref(), game_running),
            };
            match t.how {
                How::Old { min_age_days, unit, .. } => match fence.roots(t) {
                    Ok(roots) => {
                        let mut sum = Tally::default();
                        for r in &roots {
                            sum.add(clean::measure(r, unit, clean::cutoff(now, min_age_days)));
                        }
                        (s.bytes, s.files) = (sum.bytes, sum.files);
                    }
                    Err(why) => s.blocked = Some(why.text().into()),
                },
                How::RecycleBin => match clean::recycle_bin() {
                    Some(r) => (s.bytes, s.files) = (r.bytes, r.files),
                    None => s.blocked = Some(Refusal::RecycleBinRead.text().into()),
                },
            }
            s
        })
        .collect();
    let drives = crate::procs::fixed_drives().into_iter().map(|(mount, total, free)| Drive { mount, total, free }).collect();
    Report { drives, targets }
}

static LOCK: Mutex<()> = Mutex::new(());
pub const ALREADY: &str = "FX is already cleaning. Wait for it to finish.";
/// More ids than any page sends; the rest are ignored.
pub const MAX_IDS: usize = 32;

/// Cleans each id on its own; one that can't run doesn't stop the others.
pub fn clean_ids(fence: &Fence, ids: &[String], game_running: bool) -> Result<Vec<Outcome>, &'static str> {
    // A clean that panicked earlier leaves nothing half-held that matters here: carry on.
    let _guard = match LOCK.try_lock() {
        Ok(g) => g,
        Err(TryLockError::Poisoned(p)) => p.into_inner(),
        Err(TryLockError::WouldBlock) => return Err(ALREADY),
    };
    let procs = running_names();
    let now = clean::filetime_now();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for id in ids.iter().filter(|id| seen.insert(id.as_str())).take(MAX_IDS) {
        let Some(t) = catalog::target(id) else {
            out.push(failed(id, "", Refusal::Unknown.text()));
            continue;
        };
        if let Some(why) = wait_block(t, procs.as_ref(), game_running) {
            out.push(failed(id, t.title, &why));
            continue;
        }
        out.push(match t.how {
            How::Old { min_age_days, unit, .. } => match fence.roots(t) {
                Err(why) => failed(id, t.title, why.text()),
                Ok(roots) => {
                    let mut c = clean::Cleaned::default();
                    for r in &roots {
                        let one = clean::clean(r, unit, clean::cutoff(now, min_age_days));
                        c.freed.add(one.freed);
                        c.left += one.left;
                    }
                    done(id, t.title, c.freed, c.left)
                }
            },
            How::RecycleBin => match clean::recycle_bin() {
                None => failed(id, t.title, Refusal::RecycleBinRead.text()),
                Some(r) if r.files == 0 => done(id, t.title, Tally::default(), 0),
                Some(r) if clean::empty_recycle_bin() => done(id, t.title, r, 0),
                Some(_) => failed(id, t.title, Refusal::RecycleBinEmpty.text()),
            },
        });
    }
    Ok(out)
}

fn failed(id: &str, title: &str, why: &str) -> Outcome {
    Outcome { id: id.into(), title: title.into(), ok: false, bytes: 0, files: 0, left: 0, message: why.into() }
}

fn done(id: &str, title: &str, freed: Tally, left: u64) -> Outcome {
    Outcome { id: id.into(), title: title.into(), ok: true, bytes: freed.bytes, files: freed.files, left, message: summary(freed, left) }
}

pub fn size_text(bytes: u64) -> String {
    const MB: f64 = (1u64 << 20) as f64;
    const GB: f64 = (1u64 << 30) as f64;
    let b = bytes as f64;
    if b >= 100.0 * GB {
        format!("{} GB", (b / GB).round())
    } else if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{} MB", (b / MB).round())
    } else if bytes > 0 {
        "less than 1 MB".into()
    } else {
        "0 MB".into()
    }
}

pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn summary(freed: Tally, left: u64) -> String {
    let mut s = if freed.files == 0 {
        "Nothing to clean.".to_string()
    } else {
        let files = if freed.files == 1 { "1 file".to_string() } else { format!("{} files", thousands(freed.files)) };
        format!("Freed {} ({files}).", size_text(freed.bytes))
    };
    match left {
        0 => {}
        1 => s.push_str(" 1 file in use was left."),
        n => s.push_str(&format!(" {} in use were left.", thousands(n))),
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summaries_read_plainly() {
        let gb = 1u64 << 30;
        assert_eq!(summary(Tally { bytes: 5 * gb + gb * 6 / 10, files: 41_203 }, 212), "Freed 5.6 GB (41,203 files). 212 in use were left.");
        assert_eq!(summary(Tally { bytes: 300 << 20, files: 1 }, 1), "Freed 300 MB (1 file). 1 file in use was left.");
        assert_eq!(summary(Tally::default(), 0), "Nothing to clean.");
        assert_eq!(size_text(10), "less than 1 MB");
        assert_eq!(size_text(931 * gb), "931 GB");
        assert_eq!(size_text(99 * gb + gb / 2), "99.5 GB");
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(thousands(999), "999");
    }

    #[test]
    fn refusals_name_no_path() {
        for r in [Refusal::Unknown, Refusal::Protected, Refusal::RecycleBinRead, Refusal::RecycleBinEmpty] {
            let t = r.text();
            assert!(!t.contains('\\') && !t.contains(":\\"), "{t}");
        }
        assert!(!NO_GAME.contains('\\') && !ALREADY.contains('\\'));
    }

    #[test]
    fn wait_rules() {
        let steam = catalog::target("steam-web").unwrap();
        let shaders = catalog::target("shaders").unwrap();
        let mut procs = HashSet::new();
        assert!(wait_block(steam, Some(&procs), true).is_none());
        procs.insert("steam.exe".to_string());
        assert_eq!(wait_block(steam, Some(&procs), false).as_deref(), Some("Close Steam first, then try again."));
        assert!(wait_block(steam, None, false).is_some(), "no process list: Steam might be open");
        assert!(wait_block(shaders, Some(&procs), false).is_none());
        assert!(wait_block(shaders, None, false).is_none());
        assert!(wait_block(shaders, Some(&procs), true).is_some());
    }

    #[test]
    fn unknown_ids_fail_without_touching_anything() {
        let fence = Fence { profile: None, protected: Vec::new(), broken: false };
        let r = clean_ids(&fence, &["../../Windows".into(), "nope".into(), "nope".into()], false).unwrap();
        assert_eq!(r.len(), 2);
        assert!(r.iter().all(|o| !o.ok && o.message == Refusal::Unknown.text()));
        let many: Vec<String> = (0..100).map(|i| format!("x{i}")).collect();
        assert_eq!(clean_ids(&fence, &many, false).unwrap().len(), MAX_IDS);
    }

    #[test]
    fn an_unread_library_refuses_every_folder() {
        let fence = Fence { profile: None, protected: Vec::new(), broken: true };
        for t in TARGETS.iter().filter(|t| matches!(t.how, How::Old { .. })) {
            assert_eq!(fence.roots(t), Err(Refusal::LibraryRead), "{}", t.id);
        }
        // clean_ids is not called with real ids here: a regression would clean this PC.
    }
}
