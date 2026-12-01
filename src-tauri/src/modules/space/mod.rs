//! "Free up space": measures and cleans the fixed catalog of leftovers.
//! The page sends ids only; every folder is resolved and checked here.

pub mod catalog;
pub mod clean;
pub mod cmds;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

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
}

impl Refusal {
    pub fn text(self) -> &'static str {
        match self {
            Refusal::Unknown => "FX doesn't know that item.",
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
        for it in db.list_items().unwrap_or_default().into_iter().filter(|i| i.kind == "game") {
            raw.extend(it.install_dir.map(PathBuf::from));
            raw.extend(it.path.as_deref().and_then(|p| Path::new(p).parent()).map(Path::to_path_buf));
        }
        let protected = raw.into_iter().filter(|p| p.components().count() > 1).map(|p| clean::canon(&p).unwrap_or(p)).collect();
        let profile = known(&FOLDERID_Profile).map(|p| clean::canon(&p).unwrap_or(p));
        Fence { profile, protected }
    }

    /// The target's existing, safe folders, and whether any existing one was refused.
    fn roots(&self, t: &Target) -> (Vec<PathBuf>, bool) {
        let How::Old { roots, .. } = t.how else { return (Vec::new(), false) };
        let mut ok = Vec::new();
        let mut refused = false;
        for r in roots {
            let Some(dir) = catalog::resolve(*r) else { continue };
            match clean::checked_root(&dir, self.profile.as_deref(), &self.protected) {
                Ok(Some(d)) if !ok.contains(&d) => ok.push(d),
                Ok(_) => {}
                Err(()) => refused = true,
            }
        }
        (ok, refused)
    }
}

fn running_names() -> HashSet<String> {
    crate::procs::ProcReader::default()
        .snapshot(&HashSet::new())
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.name.to_lowercase())
        .collect()
}

fn wait_block(t: &Target, procs: &HashSet<String>, game_running: bool) -> Option<String> {
    match t.wait {
        Wait::Nothing => None,
        Wait::Closed { process, app } => procs.contains(process).then(|| format!("Close {app} first, then try again.")),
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
                blocked: wait_block(t, &procs, game_running),
            };
            match t.how {
                How::Old { min_age_days, unit, .. } => {
                    let (roots, refused) = fence.roots(t);
                    let mut sum = Tally::default();
                    for r in &roots {
                        sum.add(clean::measure(r, unit, clean::cutoff(now, min_age_days)));
                    }
                    (s.bytes, s.files) = (sum.bytes, sum.files);
                    if refused && roots.is_empty() {
                        s.blocked = Some(Refusal::Protected.text().into());
                    }
                }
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

/// Cleans each id on its own; one that can't run doesn't stop the others.
pub fn clean_ids(fence: &Fence, ids: &[String], game_running: bool) -> Result<Vec<Outcome>, &'static str> {
    let Ok(_guard) = LOCK.try_lock() else { return Err(ALREADY) };
    let procs = running_names();
    let now = clean::filetime_now();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for id in ids.iter().filter(|id| seen.insert(id.as_str())) {
        let Some(t) = catalog::target(id) else {
            out.push(failed(id, "", Refusal::Unknown.text()));
            continue;
        };
        if let Some(why) = wait_block(t, &procs, game_running) {
            out.push(failed(id, t.title, &why));
            continue;
        }
        out.push(match t.how {
            How::Old { min_age_days, unit, .. } => {
                let (roots, refused) = fence.roots(t);
                if refused && roots.is_empty() {
                    failed(id, t.title, Refusal::Protected.text())
                } else {
                    let mut c = clean::Cleaned::default();
                    for r in &roots {
                        let one = clean::clean(r, unit, clean::cutoff(now, min_age_days));
                        c.freed.add(one.freed);
                        c.left += one.left;
                    }
                    done(id, t.title, c.freed, c.left)
                }
            }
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
    if b >= GB {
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
        assert!(wait_block(steam, &procs, true).is_none());
        procs.insert("steam.exe".to_string());
        assert_eq!(wait_block(steam, &procs, false).as_deref(), Some("Close Steam first, then try again."));
        assert!(wait_block(shaders, &procs, false).is_none());
        assert!(wait_block(shaders, &procs, true).is_some());
    }

    #[test]
    fn unknown_ids_fail_without_touching_anything() {
        let fence = Fence { profile: None, protected: Vec::new() };
        let r = clean_ids(&fence, &["../../Windows".into(), "nope".into()], false).unwrap();
        assert_eq!(r.len(), 2);
        assert!(r.iter().all(|o| !o.ok && o.message == Refusal::Unknown.text()));
    }
}
