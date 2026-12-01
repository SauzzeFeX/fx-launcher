//! Measuring and deleting by the catalog's rules. Sizes, times and
//! attributes come from directory listings only: no file is opened (so
//! nothing online-only downloads), and links are never followed.

use std::fs::DirEntry;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::catalog::Unit;

const REPARSE: u32 = 0x400;
const OFFLINE: u32 = 0x1000;
/// Shares its value with FILE_ATTRIBUTE_EA; skipping those too is the safe side.
const RECALL_ON_OPEN: u32 = 0x4_0000;
const PINNED: u32 = 0x8_0000;
const UNPINNED: u32 = 0x10_0000;
const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
/// Deleting a cloud file deletes it from the cloud too.
const CLOUD: u32 = OFFLINE | RECALL_ON_OPEN | PINNED | UNPINNED | RECALL_ON_DATA_ACCESS;
const MAX_DEPTH: u32 = 64;
const DAY: u64 = 86_400 * 10_000_000;

#[derive(Debug, Clone, Copy, Default)]
pub struct Meta {
    pub attrs: u32,
    /// The newer of created and last written (FILETIME).
    pub newest: u64,
    pub size: u64,
    pub dir: bool,
}

impl Meta {
    /// A link, or a file that lives in the cloud: never entered, never deleted.
    pub fn untouchable(&self) -> bool {
        self.attrs & (REPARSE | CLOUD) != 0
    }
}

fn meta(e: &DirEntry) -> Option<Meta> {
    // On Windows this comes from the listing itself and doesn't follow links.
    let m = e.metadata().ok()?;
    Some(Meta { attrs: m.file_attributes(), newest: m.creation_time().max(m.last_write_time()), size: m.file_size(), dir: m.is_dir() })
}

pub fn filetime_now() -> u64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (since.as_secs() + 11_644_473_600) * 10_000_000 + u64::from(since.subsec_nanos() / 100)
}

/// Things older than this go. `min_age_days` 0 means any age.
pub fn cutoff(now: u64, min_age_days: u32) -> u64 {
    if min_age_days == 0 {
        u64::MAX
    } else {
        now.saturating_sub(u64::from(min_age_days) * DAY)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Tally {
    pub bytes: u64,
    pub files: u64,
}

impl Tally {
    pub fn add(&mut self, o: Tally) {
        self.bytes += o.bytes;
        self.files += o.files;
    }
}

/// One thing to delete: its files, then its folders (deepest first).
#[derive(Debug, Default)]
struct Piece {
    files: Vec<(PathBuf, u64)>,
    dirs: Vec<PathBuf>,
}

#[derive(Default)]
struct Walk {
    newest: u64,
    /// Held a link, a cloud file, or a folder FX couldn't read or that went too deep.
    blocked: bool,
    /// (path, size, newest)
    files: Vec<(PathBuf, u64, u64)>,
    dirs: Vec<PathBuf>,
}

fn walk(dir: &Path, w: &mut Walk, depth: u32) {
    if depth > MAX_DEPTH {
        w.blocked = true;
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        w.blocked = true;
        return;
    };
    for e in rd {
        let Some(m) = e.ok().as_ref().and_then(|e| meta(e).map(|m| (e.path(), m))) else {
            w.blocked = true;
            continue;
        };
        let (path, m) = m;
        w.newest = w.newest.max(m.newest);
        if m.untouchable() {
            w.blocked = true;
        } else if m.dir {
            walk(&path, w, depth + 1);
            w.dirs.push(path);
        } else {
            w.files.push((path, m.size, m.newest));
        }
    }
}

/// What would go under `root` (already checked by `safe_root`).
fn plan(root: &Path, unit: Unit, cut: u64) -> Vec<Piece> {
    let Ok(rd) = std::fs::read_dir(root) else { return Vec::new() };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let Some(m) = meta(&e) else { continue };
        if m.untouchable() {
            continue;
        }
        let path = e.path();
        match unit {
            Unit::File => {
                if !m.dir {
                    if m.newest < cut {
                        out.push(Piece { files: vec![(path, m.size)], dirs: Vec::new() });
                    }
                    continue;
                }
                // Caches: every old file, folders stay.
                let mut w = Walk::default();
                walk(&path, &mut w, 1);
                let files: Vec<_> = w.files.into_iter().filter(|f| f.2 < cut).map(|(p, s, _)| (p, s)).collect();
                if !files.is_empty() {
                    out.push(Piece { files, dirs: Vec::new() });
                }
            }
            Unit::TopEntry => {
                if m.newest >= cut {
                    continue;
                }
                if !m.dir {
                    out.push(Piece { files: vec![(path, m.size)], dirs: Vec::new() });
                    continue;
                }
                // A folder goes whole, or not at all: nothing inside may be
                // newer, and it may hold no link, cloud file or unreadable part.
                let mut w = Walk::default();
                walk(&path, &mut w, 1);
                if w.blocked || w.newest >= cut {
                    continue;
                }
                let mut dirs = w.dirs;
                dirs.push(path);
                out.push(Piece { files: w.files.into_iter().map(|(p, s, _)| (p, s)).collect(), dirs });
            }
        }
    }
    out
}

pub fn measure(root: &Path, unit: Unit, cut: u64) -> Tally {
    let mut t = Tally::default();
    for p in plan(root, unit, cut) {
        for (_, size) in &p.files {
            t.bytes += size;
            t.files += 1;
        }
    }
    t
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Cleaned {
    pub freed: Tally,
    /// Files that weren't deleted: in use, no permission, or changed since
    /// they were listed.
    pub left: u64,
}

/// The folder still resolves to itself: nothing above it was swapped for a
/// link since it was listed. `dir` is under a canonical (`\\?\`) root.
fn same_place(dir: &Path) -> bool {
    std::fs::canonicalize(dir).is_ok_and(|c| c.as_os_str().eq_ignore_ascii_case(dir.as_os_str()))
}

enum Check {
    Go,
    Gone,
    Changed,
}

/// Looked at again right before deleting: still old, still not a link or
/// cloud file, and still in the folder that was listed. The folder is checked
/// for every file, not once: a clean can take minutes.
fn recheck(path: &Path, cut: u64) -> Check {
    let m = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Check::Gone,
        Err(_) => return Check::Changed,
    };
    if m.file_attributes() & (REPARSE | CLOUD) != 0 || m.creation_time().max(m.last_write_time()) >= cut {
        return Check::Changed;
    }
    if path.parent().is_some_and(same_place) {
        Check::Go
    } else {
        Check::Changed
    }
}

/// Deletes for good (not to the Recycle Bin). A file that won't go is left
/// and counted; folders go only when already empty.
pub fn clean(root: &Path, unit: Unit, cut: u64) -> Cleaned {
    let mut c = Cleaned::default();
    for p in plan(root, unit, cut) {
        for (path, size) in &p.files {
            match recheck(path, cut) {
                Check::Gone => continue,
                Check::Changed => {
                    c.left += 1;
                    continue;
                }
                Check::Go => {}
            }
            match std::fs::remove_file(path) {
                Ok(()) => {
                    c.freed.bytes += size;
                    c.freed.files += 1;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => c.left += 1,
            }
        }
        for d in &p.dirs {
            if d.parent().is_some_and(same_place) {
                let _ = std::fs::remove_dir(d);
            }
        }
    }
    c
}

fn lower(p: &Path) -> String {
    p.to_string_lossy().to_lowercase().trim_end_matches('\\').to_string()
}

/// A folder FX may clean: deep enough, not the profile, and neither inside
/// nor holding any protected folder (games, Steam libraries, OneDrive, the
/// user's documents, Windows, Program Files). All paths already canonical.
pub fn safe_root(root: &Path, profile: Option<&Path>, protected: &[PathBuf]) -> bool {
    if !root.is_absolute() || root.components().count() < 3 {
        return false;
    }
    let r = lower(root);
    if profile.is_some_and(|p| lower(p) == r) {
        return false;
    }
    let me = [root.to_path_buf()];
    !protected.iter().any(|p| lower(p) == r || crate::win::inside(root, std::slice::from_ref(p)) || crate::win::inside(p, &me))
}

/// `\\?\C:\x` as `C:\x`, for comparing with paths that were never
/// canonicalized. Anything else (volume GUIDs, network paths) stays as it is.
pub fn plain(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') && rest.as_bytes().get(2) == Some(&b'\\') && rest.as_bytes()[0].is_ascii_alphabetic() => {
            PathBuf::from(rest)
        }
        _ => p.to_path_buf(),
    }
}

/// The real path (links resolved), in plain form for comparing.
pub fn canon(p: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(p).ok().map(|c| plain(&c))
}

/// `base` (a Windows known folder) joined with `sub`, when it's there and
/// safe. No folder from `base` down may be a link. Returned in `\\?\` form,
/// so file names are used exactly as listed. Err when FX won't touch it.
pub fn checked_root(base: &Path, sub: &str, profile: Option<&Path>, protected: &[PathBuf]) -> Result<Option<PathBuf>, ()> {
    let mut p = base.to_path_buf();
    for part in Path::new(sub).components() {
        let std::path::Component::Normal(name) = part else { return Err(()) };
        p.push(name);
        let Ok(m) = std::fs::symlink_metadata(&p) else { return Ok(None) };
        if m.file_attributes() & REPARSE != 0 || !m.is_dir() {
            return Err(());
        }
    }
    let real = std::fs::canonicalize(&p).map_err(|_| ())?;
    // Nothing was swapped for a link between the walk and here: the real path
    // is still the real base with `sub` below it.
    let walked = std::fs::canonicalize(base).map_err(|_| ())?.join(sub);
    if !real.as_os_str().eq_ignore_ascii_case(walked.as_os_str()) {
        return Err(());
    }
    if safe_root(&plain(&real), profile, protected) {
        Ok(Some(real))
    } else {
        Err(())
    }
}

/// (bytes, items) in the Recycle Bin on every drive.
pub fn recycle_bin() -> Option<Tally> {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.ok()?;
    Some(Tally { bytes: info.i64Size.max(0) as u64, files: info.i64NumItems.max(0) as u64 })
}

pub fn empty_recycle_bin() -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND};
    unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) }.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, FileTimes, OpenOptions};
    use std::os::windows::fs::{FileTimesExt, OpenOptionsExt};
    use std::time::{Duration, SystemTime};

    struct Scratch(PathBuf);
    impl Scratch {
        fn new(name: &str) -> Self {
            let nonce = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos();
            let p = std::env::temp_dir().join(format!("fx-space-{}-{name}-{nonce}", std::process::id()));
            fs::create_dir_all(&p).unwrap();
            // The `\\?\` form, as `checked_root` hands real roots over.
            Scratch(fs::canonicalize(&p).unwrap())
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn put(p: &Path, bytes: usize) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![7u8; bytes]).unwrap();
    }

    /// Sets both created and modified `days` back (dirs too).
    fn age(p: &Path, days: u64) {
        let t = SystemTime::now() - Duration::from_secs(days * 86_400);
        let f = OpenOptions::new().write(true).custom_flags(0x0200_0000).open(p).unwrap();
        f.set_times(FileTimes::new().set_modified(t).set_accessed(t).set_created(t)).unwrap();
    }

    fn old_tree(root: &Path) {
        put(&root.join("old.txt"), 100);
        put(&root.join("new.txt"), 10);
        put(&root.join(r"olddir\a.txt"), 50);
        put(&root.join(r"olddir\deeper\b.txt"), 25);
        put(&root.join(r"mixed\a.txt"), 40);
        put(&root.join(r"mixed\b.txt"), 4);
        for f in ["old.txt", r"olddir\a.txt", r"olddir\deeper\b.txt", r"mixed\a.txt"] {
            age(&root.join(f), 20);
        }
        // Folder times last: making files inside updates them.
        for d in [r"olddir\deeper", "olddir", "mixed"] {
            age(&root.join(d), 20);
        }
    }

    #[test]
    fn whole_entries_go_only_when_everything_inside_is_old() {
        let s = Scratch::new("top");
        old_tree(&s.0);
        let cut = cutoff(filetime_now(), 7);
        let m = measure(&s.0, Unit::TopEntry, cut);
        assert_eq!(m, Tally { bytes: 175, files: 3 });
        let c = clean(&s.0, Unit::TopEntry, cut);
        assert_eq!(c.freed, m, "freed equals what was measured");
        assert_eq!(c.left, 0);
        assert!(!s.0.join("old.txt").exists());
        assert!(!s.0.join("olddir").exists(), "old folder removed whole");
        assert!(s.0.join("new.txt").exists());
        assert!(s.0.join(r"mixed\a.txt").exists(), "a folder with anything new is left whole");
        assert!(s.0.join(r"mixed\b.txt").exists());
    }

    #[test]
    fn a_new_empty_folder_stays() {
        let s = Scratch::new("emptydir");
        fs::create_dir(s.0.join("just-made")).unwrap();
        clean(&s.0, Unit::TopEntry, cutoff(filetime_now(), 7));
        assert!(s.0.join("just-made").exists());
    }

    #[test]
    fn cache_files_go_folders_stay_and_open_files_are_left() {
        let s = Scratch::new("cache");
        put(&s.0.join("a.bin"), 30);
        put(&s.0.join(r"sub\b.bin"), 20);
        put(&s.0.join("locked.bin"), 5);
        let held = OpenOptions::new().read(true).share_mode(0).open(s.0.join("locked.bin")).unwrap();
        let c = clean(&s.0, Unit::File, cutoff(filetime_now(), 0));
        drop(held);
        assert_eq!(c.freed, Tally { bytes: 50, files: 2 });
        assert_eq!(c.left, 1, "the file in use is counted and left");
        assert!(s.0.join("locked.bin").exists());
        assert!(s.0.join("sub").is_dir(), "cache folders stay");
    }

    #[test]
    fn links_are_never_followed() {
        let s = Scratch::new("root");
        let other = Scratch::new("target");
        put(&other.0.join("precious.txt"), 9);
        age(&other.0.join("precious.txt"), 40);
        let link = s.0.join("link");
        junction(&link, &other.0);
        // A folder holding a link is never taken whole either.
        let holder = s.0.join("holder");
        fs::create_dir(&holder).unwrap();
        junction(&holder.join("inner"), &other.0);
        age(&holder, 40);
        for unit in [Unit::TopEntry, Unit::File] {
            assert_eq!(measure(&s.0, unit, cutoff(filetime_now(), 0)).files, 0);
            clean(&s.0, unit, cutoff(filetime_now(), 0));
        }
        assert!(other.0.join("precious.txt").exists(), "the link's target is untouched");
        assert!(link.exists() && holder.join("inner").exists());
        // Remove the junctions before the scratch folders go.
        fs::remove_dir(holder.join("inner")).unwrap();
        fs::remove_dir(&link).unwrap();
    }

    fn junction(link: &Path, target: &Path) {
        let ok = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(plain(link)).arg(plain(target)).output().unwrap();
        assert!(ok.status.success(), "couldn't make a junction");
    }

    #[test]
    fn a_root_reached_through_a_link_is_refused() {
        let base = Scratch::new("base");
        let other = Scratch::new("elsewhere");
        fs::create_dir_all(other.0.join("cache")).unwrap();
        fs::create_dir_all(base.0.join(r"real\cache")).unwrap();
        junction(&base.0.join("vendor"), &other.0);
        let b = plain(&base.0);
        assert_eq!(checked_root(&b, r"vendor\cache", None, &[]), Err(()), "a link partway down");
        assert_eq!(checked_root(&b, "vendor", None, &[]), Err(()), "the root itself a link");
        assert_eq!(checked_root(&b, r"missing\cache", None, &[]), Ok(None));
        assert_eq!(checked_root(&b, r"..\cache", None, &[]), Err(()), "only plain names below the base");
        let ok = checked_root(&b, r"real\cache", None, &[]).unwrap().unwrap();
        assert!(ok.to_string_lossy().starts_with(r"\\?\"), "kept in exact form: {ok:?}");
        assert!(checked_root(&b, r"real\cache", None, &[plain(&base.0)]).is_err(), "inside a protected folder");
        fs::remove_dir(base.0.join("vendor")).unwrap();
    }

    #[test]
    fn files_are_looked_at_again_before_deleting() {
        let s = Scratch::new("recheck");
        put(&s.0.join("fresh.txt"), 5);
        let now = cutoff(filetime_now(), 0);
        assert!(matches!(recheck(&s.0.join("fresh.txt"), cutoff(filetime_now(), 7)), Check::Changed), "new since listing");
        assert!(matches!(recheck(&s.0.join("fresh.txt"), now), Check::Go));
        assert!(matches!(recheck(&s.0.join("gone.txt"), now), Check::Gone));
        // A folder that was fine a moment ago, then swapped for a link mid-clean.
        put(&s.0.join(r"sub\x.txt"), 5);
        assert!(matches!(recheck(&s.0.join(r"sub\x.txt"), now), Check::Go));
        fs::remove_file(s.0.join(r"sub\x.txt")).unwrap();
        fs::remove_dir(s.0.join("sub")).unwrap();
        let other = Scratch::new("swapped");
        put(&other.0.join("x.txt"), 5);
        junction(&s.0.join("sub"), &other.0);
        assert!(!same_place(&s.0.join("sub")));
        assert!(matches!(recheck(&s.0.join(r"sub\x.txt"), now), Check::Changed), "the folder is checked again for each file");
        assert!(same_place(&s.0));
        fs::remove_dir(s.0.join("sub")).unwrap();
        assert!(other.0.join("x.txt").exists());
    }

    #[test]
    fn plain_only_strips_a_drive_prefix() {
        assert_eq!(plain(Path::new(r"\\?\C:\Users\a")), PathBuf::from(r"C:\Users\a"));
        assert_eq!(plain(Path::new(r"\\?\Volume{1234}\x\y")), PathBuf::from(r"\\?\Volume{1234}\x\y"));
        assert_eq!(plain(Path::new(r"\\?\UNC\srv\share")), PathBuf::from(r"\\?\UNC\srv\share"));
        assert!(!safe_root(Path::new(r"Volume{1234}\x\y\z"), None, &[]), "relative paths are refused");
    }

    /// Pins what happens to a read-only file: Rust's `remove_file` decides.
    #[test]
    fn read_only_files() {
        let s = Scratch::new("readonly");
        let f = s.0.join("ro.txt");
        put(&f, 7);
        let mut perm = fs::metadata(&f).unwrap().permissions();
        perm.set_readonly(true);
        fs::set_permissions(&f, perm).unwrap();
        // Rust's remove_file deletes read-only files on Windows. For old temporary and cache
        // files that is wanted: the flag doesn't mean an app still needs them.
        let c = clean(&s.0, Unit::File, cutoff(filetime_now(), 0));
        assert_eq!((c.freed.files, c.freed.bytes, c.left), (1, 7, 0));
        assert!(!f.exists());
    }

    #[test]
    fn cloud_and_link_attributes_are_untouchable() {
        for a in [REPARSE, OFFLINE, RECALL_ON_OPEN, RECALL_ON_DATA_ACCESS, PINNED, UNPINNED] {
            assert!(Meta { attrs: a | 0x20, ..Default::default() }.untouchable(), "{a:#x}");
        }
        assert!(!Meta { attrs: 0x20, ..Default::default() }.untouchable());
    }

    #[test]
    fn cutoff_boundaries() {
        assert_eq!(cutoff(100, 0), u64::MAX);
        assert_eq!(cutoff(10 * DAY, 7), 3 * DAY);
        assert_eq!(cutoff(DAY, 7), 0, "never below zero");
    }

    #[test]
    fn safe_root_refuses_wide_or_protected_folders() {
        let p = |s: &str| PathBuf::from(s);
        let profile = p(r"C:\Users\a");
        let prot = vec![p(r"C:\Users\a\OneDrive"), p(r"D:\SteamLibrary"), p(r"C:\Games\Elden")];
        let ok = |s: &str| safe_root(Path::new(s), Some(&profile), &prot);
        assert!(ok(r"C:\Users\a\AppData\Local\Temp"));
        assert!(ok(r"C:\AMD"));
        assert!(!ok(r"C:\"), "drive root");
        assert!(!ok(r"D:\"), "drive root");
        assert!(!ok(r"C:\Users\a"), "the profile itself");
        assert!(!ok(r"c:\users\A\"), "the profile, other case");
        assert!(!ok(r"C:\Users\a\OneDrive\Temp"), "inside OneDrive");
        assert!(!ok(r"C:\Users"), "holds OneDrive");
        assert!(!ok(r"D:\SteamLibrary"), "a Steam library");
        assert!(!ok(r"C:\Games"), "holds a game");
        assert!(!ok(r"C:\Games\Elden\cache"), "inside a game");
        assert!(ok(r"C:\Games2"), "a similar name is fine");
    }

    #[test]
    #[ignore = "reads this PC's real folders; run by hand"]
    fn measure_smoke() {
        for t in super::super::catalog::TARGETS {
            if let super::super::catalog::How::Old { roots, min_age_days, unit } = t.how {
                for r in roots {
                    let Some((base, sub)) = super::super::catalog::resolve(*r) else { continue };
                    match checked_root(&base, sub, None, &[]) {
                        Ok(Some(dir)) => {
                            let m = measure(&dir, unit, cutoff(filetime_now(), min_age_days));
                            println!("{:16} {:?}: {:.2} GiB, {} files", t.id, r, m.bytes as f64 / (1u64 << 30) as f64, m.files);
                        }
                        other => println!("{:16} {:?}: {other:?}", t.id, r),
                    }
                }
            }
        }
        println!("recycle bin: {:?}", recycle_bin());
    }
}
