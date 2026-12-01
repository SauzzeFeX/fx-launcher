//! The disk map: one scan at a time, started from the page and kept in
//! memory until the next scan or until FX closes. Nothing here is written
//! to disk or logged, and nothing is changed on the drive.

use std::collections::HashSet;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::Serialize;

use super::catalog::{self, How, TARGETS};
use super::classify::{Cat, Places};
use super::layout::{self, Block};
use super::scan::{self, Kind, Tree};

pub const ALREADY: &str = "FX is already looking at a drive. Wait for it, or stop it first.";
pub const NOT_A_DRIVE: &str = "FX can only map this PC's own drives.";
pub const LIBRARY: &str = "FX couldn't read its game library, so it won't map the drive until it can: it needs it to keep your games' insides private. Try again in a moment.";
pub const STALE: &str = "That map is out of date. Scan again.";
pub const NO_INSIDE: &str = "There's nothing inside that to show.";
pub const SIZE: &str = "The map has no room to draw in.";
const STOPPED: &str = "Stopped.";
const FAILED: &str = "The scan didn't finish. Try again.";
pub const HALT_CHECK: &str = "Stopped for the bottleneck check, so it isn't slowed down. Scan again when it's done.";
pub const HALT_GAME: &str = "Stopped because a game started, so it doesn't slow the game down. Scan again when you're done playing.";

/// What the page shows; also sent as the `space-scan` event. Never holds a path.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Status {
    Idle,
    Scanning { id: u64, drive: String, folders: u64, bytes: u64 },
    Ready { id: u64, drive: String, used: u64, scanned: u64, cloud: u64 },
    Stopped { id: u64, drive: String, why: String },
}

/// Everything a scan needs, worked out before it starts.
pub struct Job {
    /// `C:`: the map's top block and the start of every known place.
    pub drive: String,
    /// The folder to scan, in `\\?\` form.
    pub root: PathBuf,
    pub sealed: HashSet<String>,
    pub places: Places,
    /// Used bytes on the drive, for "Not looked at".
    pub used: u64,
}

struct Done {
    tree: Tree,
    places: Places,
    used: u64,
}

struct Inner {
    next: u64,
    status: Status,
    done: Option<Arc<Done>>,
    cancel: Option<Arc<AtomicBool>>,
}

pub struct Maps(Mutex<Inner>);

pub static MAPS: Maps = Maps::new();

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Crumb {
    pub id: u32,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub id: u64,
    pub node: u32,
    /// The area the blocks were laid out in, as asked.
    pub w: f64,
    pub h: f64,
    /// From the drive down to `node`.
    pub crumbs: Vec<Crumb>,
    pub bytes: u64,
    pub blocks: Vec<Block>,
}

impl Maps {
    pub const fn new() -> Self {
        Maps(Mutex::new(Inner { next: 1, status: Status::Idle, done: None, cancel: None }))
    }

    // Nothing is left half-changed under this lock, so a panic elsewhere doesn't matter.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn status(&self) -> Status {
        self.lock().status.clone()
    }

    pub fn cancel(&self) {
        if let Some(c) = &self.lock().cancel {
            c.store(true, Ordering::Relaxed);
        }
    }

    /// Starts scanning on a thread of its own and returns the scan's id at once.
    /// `halt` is asked four times a second; a reason stops the scan.
    pub fn start(
        &'static self,
        job: Job,
        emit: impl Fn(&Status) + Send + 'static,
        halt: impl Fn() -> Option<&'static str> + Send + 'static,
    ) -> Result<u64, &'static str> {
        let cancel = Arc::new(AtomicBool::new(false));
        let id = {
            let mut g = self.lock();
            if matches!(g.status, Status::Scanning { .. }) {
                return Err(ALREADY);
            }
            let id = g.next;
            g.next += 1;
            g.done = None; // the old map goes first: only one is ever held
            g.cancel = Some(cancel.clone());
            g.status = Status::Scanning { id, drive: job.drive.clone(), folders: 0, bytes: 0 };
            id
        };
        emit(&self.status());
        let run = move || {
            let mut why = None;
            let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
                scan::scan(&job.root, &job.drive, &job.sealed, scan::threads(), |p| {
                    if cancel.load(Ordering::Relaxed) {
                        why = Some(STOPPED);
                        return false;
                    }
                    if let Some(w) = halt() {
                        why = Some(w);
                        return false;
                    }
                    if let Some(s) = self.progress(id, p) {
                        emit(&s);
                    }
                    true
                })
            }));
            let drive = job.drive.clone();
            // Decided under the lock, so a Stop that came after the last tick still wins.
            let mut g = self.lock();
            let (status, done) = match result {
                Ok(Some(_)) if cancel.load(Ordering::Relaxed) => (Status::Stopped { id, drive, why: STOPPED.into() }, None),
                Ok(Some(tree)) => {
                    let s = Status::Ready { id, drive, used: job.used, scanned: tree.nodes[0].bytes, cloud: tree.cloud };
                    (s, Some(Arc::new(Done { tree, places: job.places, used: job.used })))
                }
                Ok(None) => (Status::Stopped { id, drive, why: why.unwrap_or(STOPPED).into() }, None),
                Err(_) => (Status::Stopped { id, drive, why: FAILED.into() }, None),
            };
            g.status = status.clone();
            g.done = done;
            g.cancel = None;
            drop(g);
            emit(&status);
        };
        if std::thread::Builder::new().name("space-scan".into()).spawn(run).is_err() {
            let mut g = self.lock();
            g.status = Status::Idle;
            g.cancel = None;
            return Err(FAILED);
        }
        Ok(id)
    }

    fn progress(&self, id: u64, p: scan::Progress) -> Option<Status> {
        let mut g = self.lock();
        match &mut g.status {
            Status::Scanning { id: cur, folders, bytes, .. } if *cur == id => {
                (*folders, *bytes) = (p.folders, p.bytes);
                Some(g.status.clone())
            }
            _ => None,
        }
    }

    /// The blocks for folder `node` of scan `id`, in a `w` by `h` area.
    pub fn view(&self, id: u64, node: u32, w: f64, h: f64) -> Result<View, &'static str> {
        let done = {
            let g = self.lock();
            match (&g.status, &g.done) {
                (Status::Ready { id: cur, .. }, Some(d)) if *cur == id => d.clone(),
                _ => return Err(STALE),
            }
        };
        let t = &done.tree;
        let n = t.nodes.get(node as usize).ok_or(STALE)?;
        if n.kind != Kind::Folder || n.sealed {
            return Err(NO_INSIDE);
        }
        if !(1.0..=20_000.0).contains(&w) || !(1.0..=20_000.0).contains(&h) {
            return Err(SIZE);
        }
        let unseen = (node == 0).then(|| (done.used.saturating_sub(n.bytes), unseen_hint(t)));
        let blocks = layout::layout(t, &done.places, node, w, h, unseen);
        let crumbs = t.path_of(node).into_iter().map(|i| Crumb { id: i, name: t.nodes[i as usize].name.to_string() }).collect();
        Ok(View { id, node, w, h, crumbs, bytes: n.bytes, blocks })
    }
}

/// Why some used space isn't on the map, in plain words. Never says it needs
/// admin: most of it is space Windows keeps for itself.
fn unseen_hint(t: &Tree) -> String {
    const KEPT: &str = "space Windows keeps for itself, such as restore points and the drive's own records";
    let mut s = match t.denied {
        0 => format!("Used space FX couldn't count: {KEPT}."),
        n => format!("Used space FX couldn't count. Windows wouldn't let FX look inside {n} folder{}, and there's {KEPT}.", if n == 1 { "" } else { "s" }),
    };
    if t.truncated {
        s += " The drive has more folders than FX looks through in one go, so it stopped early.";
    }
    s
}

/// A path as the scan compares it: lower-case, `\` only, no `\\?\`, no trailing `\`.
fn plain(p: &str) -> String {
    let p = p.replace('/', "\\");
    let p = p.strip_prefix(r"\\?\").unwrap_or(&p);
    p.trim_end_matches('\\').to_lowercase()
}

/// Adds each folder's real path: a game reached through a junction, a subst
/// drive or a short 8.3 name is scanned under its real one.
fn with_real_paths(mut dirs: Vec<String>) -> Vec<String> {
    let real: Vec<String> = dirs.iter().filter_map(|d| std::fs::canonicalize(d).ok()).map(|p| p.to_string_lossy().into_owned()).collect();
    dirs.extend(real);
    dirs
}

/// Game folders whose insides stay unnamed. A folder that is a known place
/// or holds one (a drive, Program Files, your profile) is never sealed, so a
/// game listed in an odd place can't hide everything around it.
fn sealed_set(dirs: impl IntoIterator<Item = String>, places: &Places) -> HashSet<String> {
    dirs.into_iter()
        .map(|d| plain(&d))
        .filter(|d| d.len() > 3 && d.contains('\\') && !places.covers_known(d))
        .collect()
}

/// The known places on this PC and the drive being mapped.
fn places(drive: &str) -> Places {
    use windows::Win32::UI::Shell::*;
    let mut p = Places::default();
    let mut put = |path: &Path, c: Cat| p.add(&path.to_string_lossy(), c);
    let known = |id| crate::win::known_folder(id);
    for (id, c) in [
        (&FOLDERID_Windows, Cat::Windows),
        (&FOLDERID_ProgramFiles, Cat::Apps),
        (&FOLDERID_ProgramFilesX86, Cat::Apps),
        (&FOLDERID_ProgramData, Cat::Apps),
        (&FOLDERID_LocalAppData, Cat::Apps),
        (&FOLDERID_RoamingAppData, Cat::Apps),
        (&FOLDERID_UserProgramFiles, Cat::Apps),
        (&FOLDERID_Profile, Cat::Yours),
        (&FOLDERID_Documents, Cat::Yours),
        (&FOLDERID_Desktop, Cat::Yours),
        (&FOLDERID_Pictures, Cat::Yours),
        (&FOLDERID_Downloads, Cat::Yours),
        (&FOLDERID_Music, Cat::Yours),
        (&FOLDERID_Videos, Cat::Videos),
    ] {
        if let Some(d) = known(id) {
            put(&d, c);
        }
    }
    if let Some(profile) = known(&FOLDERID_Profile) {
        put(&profile.join("AppData"), Cat::Apps);
    }
    for var in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
        if let Some(v) = std::env::var_os(var).filter(|v| !v.is_empty()) {
            put(Path::new(&v), Cat::Yours);
        }
    }
    for (id, sub) in [
        (&FOLDERID_ProgramFilesX86, r"Epic Games\Launcher"),
        (&FOLDERID_ProgramFiles, r"Epic Games\Launcher"),
        (&FOLDERID_ProgramFilesX86, "GOG Galaxy"),
        (&FOLDERID_ProgramFilesX86, r"Ubisoft\Ubisoft Game Launcher"),
        (&FOLDERID_ProgramFilesX86, "Battle.net"),
        (&FOLDERID_ProgramFiles, r"Electronic Arts\EA Desktop"),
    ] {
        if let Some(d) = known(id) {
            put(&d.join(sub), Cat::Launchers);
        }
    }
    if let Some(root) = crate::scanners::steam::steam_root() {
        put(&root, Cat::Launchers);
        for lib in crate::scanners::steam::library_dirs(&root) {
            put(&lib.join("steamapps"), Cat::Games);
        }
    }
    for t in TARGETS {
        if let How::Old { roots, .. } = t.how {
            for (base, sub) in roots.iter().filter_map(|r| catalog::resolve(*r)) {
                put(&base.join(sub), Cat::Cleanable);
            }
        }
    }
    let top = PathBuf::from(format!(r"{drive}\"));
    put(&top.join("$Recycle.Bin"), Cat::Cleanable);
    for name in ["pagefile.sys", "hiberfil.sys", "swapfile.sys", "System Volume Information", "Windows.old"] {
        put(&top.join(name), Cat::Windows);
    }
    p
}

/// Works out a scan of `drive` (such as `C:`): refused unless it is one of
/// this PC's fixed drives and the game library can be read.
pub fn job(db: &crate::db::Db, drive: &str) -> Result<Job, &'static str> {
    let want = drive.trim_end_matches('\\');
    let (drive, total, free) = crate::procs::fixed_drives().into_iter().find(|d| d.0.eq_ignore_ascii_case(want)).ok_or(NOT_A_DRIVE)?;
    let items = db.list_items().map_err(|_| LIBRARY)?;
    let places = places(&drive);
    let mut dirs: Vec<String> = Vec::new();
    for it in items.into_iter().filter(|i| i.kind == "game") {
        // The install folder when known; the exe's folder only without one,
        // since that can be deep inside the game.
        match it.install_dir {
            Some(d) => dirs.push(d),
            None => dirs.extend(it.path.as_deref().and_then(|p| Path::new(p).parent()).map(|p| p.to_string_lossy().into_owned())),
        }
    }
    if let Some(root) = crate::scanners::steam::steam_root() {
        for lib in crate::scanners::steam::library_dirs(&root) {
            let Ok(rd) = std::fs::read_dir(lib.join("steamapps").join("common")) else { continue };
            dirs.extend(rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path().to_string_lossy().into_owned()));
        }
    }
    let sealed = sealed_set(with_real_paths(dirs), &places);
    Ok(Job { root: PathBuf::from(format!(r"\\?\{drive}\")), drive, sealed, places, used: total.saturating_sub(free) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    struct Scratch(PathBuf);
    impl Scratch {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("fx-map-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Scratch(p)
        }
        fn file(&self, rel: &str, len: usize) {
            let f = self.0.join(rel);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, vec![0u8; len]).unwrap();
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn leak() -> &'static Maps {
        Box::leak(Box::new(Maps::new()))
    }

    fn wait(m: &Maps) -> Status {
        for _ in 0..400 {
            let s = m.status();
            if !matches!(s, Status::Scanning { .. }) {
                return s;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("scan never finished");
    }

    fn job_for(s: &Scratch, used: u64) -> Job {
        let mut places = Places::default();
        places.add("T:\\Docs", Cat::Yours);
        // Sealed folders are matched on the real path; places on the map's names.
        let sealed = sealed_set([s.0.join(r"Games\Quest").to_string_lossy().into_owned()], &places);
        Job { drive: "T:".into(), root: s.0.clone(), sealed, places, used }
    }

    #[test]
    fn a_game_listed_through_a_junction_is_sealed_where_it_really_is() {
        let s = Scratch::new("junction");
        s.file(r"real\Quest\saves\slot1.dat", 10);
        let plain = |p: &Path| p.to_string_lossy().trim_start_matches(r"\\?\").to_string();
        let ok = std::process::Command::new("cmd").args(["/c", "mklink", "/J", &plain(&s.0.join("via")), &plain(&s.0.join("real"))]).output().unwrap();
        assert!(ok.status.success());
        // The library knows the game by the junction's path only.
        let listed = s.0.join(r"via\Quest").to_string_lossy().into_owned();
        let sealed = sealed_set(with_real_paths(vec![listed]), &Places::default());
        let t = scan::scan(&s.0, "root", &sealed, 2, |_| true).unwrap();
        let real = t.nodes[0].children.iter().map(|&c| &t.nodes[c as usize]).find(|n| &*n.name == "real").unwrap();
        let quest = &t.nodes[real.children[0] as usize];
        assert_eq!(&*quest.name, "Quest");
        assert!(quest.sealed && quest.children.is_empty(), "nothing inside the game is named");
        assert_eq!(quest.bytes, 10, "the game's size is still counted");
        std::fs::remove_dir(s.0.join("via")).unwrap();
    }

    #[test]
    fn sealed_folders_never_cover_known_places() {
        let mut p = Places::default();
        p.add(r"C:\Program Files", Cat::Apps);
        p.add(r"C:\Users\me", Cat::Yours);
        let s = sealed_set(
            [
                r"C:\Games\Quest\".to_string(),
                "c:/games/Other".to_string(),
                r"\\?\D:\Lib\Run".to_string(),
                r"C:\Program Files".to_string(),
                r"C:\Users".to_string(),
                "C:".to_string(),
                r"C:\".to_string(),
                r"C:\Program Files\Big Game".to_string(),
            ],
            &p,
        );
        let mut v: Vec<_> = s.into_iter().collect();
        v.sort();
        assert_eq!(v, [r"c:\games\other", r"c:\games\quest", r"c:\program files\big game", r"d:\lib\run"]);
    }

    #[test]
    fn unseen_space_is_explained_without_blaming_admin() {
        let mut t = Tree::default();
        assert!(unseen_hint(&t).starts_with("Used space FX couldn't count: space Windows keeps"));
        t.denied = 1;
        t.truncated = true;
        let s = unseen_hint(&t);
        assert!(s.contains("inside 1 folder,") && s.ends_with("so it stopped early."), "{s}");
        t.denied = 726;
        assert!(unseen_hint(&t).contains("726 folders"));
        assert!(!unseen_hint(&t).to_lowercase().contains("admin"));
    }

    #[test]
    fn a_scan_is_mapped_then_refused_once_stale() {
        let s = Scratch::new("ready");
        s.file(r"Docs\a.txt", 3000);
        s.file(r"Games\Quest\data\pak.bin", 5000);
        s.file(r"Other\b.bin", 1000);
        let m = leak();
        let (tx, rx) = mpsc::channel();
        let id = m.start(job_for(&s, 20_000), move |st| drop(tx.send(st.clone())), || None).unwrap();
        let Status::Ready { id: rid, scanned, used, .. } = wait(m) else { panic!("{:?}", m.status()) };
        assert_eq!((rid, scanned, used), (id, 9000, 20_000));
        let sent: Vec<Status> = rx.try_iter().collect();
        assert!(matches!(sent.first(), Some(Status::Scanning { .. })) && matches!(sent.last(), Some(Status::Ready { .. })));

        let v = m.view(id, 0, 600.0, 400.0).unwrap();
        assert_eq!(v.crumbs.len(), 1);
        assert_eq!(v.crumbs[0].name, "T:");
        let unseen = v.blocks.iter().find(|b| b.kind == layout::BlockKind::Unseen).expect("unseen block");
        assert_eq!(unseen.bytes, 11_000);
        assert!(!unseen.hint.as_deref().unwrap().contains("admin"));
        let game = v.blocks.iter().find(|b| b.name == "Quest").expect("game block");
        assert!(!game.zoom && game.cat == Cat::Games);
        assert_eq!(m.view(id, game.id.unwrap(), 600.0, 400.0).unwrap_err(), NO_INSIDE);
        assert!(v.blocks.iter().all(|b| b.name != "data" && b.name != "pak.bin"), "a game's insides are never named");
        let docs = v.blocks.iter().find(|b| b.name == "Docs" && b.depth == 1).unwrap();
        assert_eq!(docs.cat, Cat::Yours);

        let inner = m.view(id, docs.id.unwrap(), 300.0, 200.0).unwrap();
        assert_eq!(inner.crumbs.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["T:", "Docs"]);
        assert!(inner.blocks.iter().all(|b| b.kind != layout::BlockKind::Unseen), "unseen space shows on the drive only");

        assert_eq!(m.view(id + 1, 0, 600.0, 400.0).unwrap_err(), STALE);
        assert_eq!(m.view(id, 999_999, 600.0, 400.0).unwrap_err(), STALE);
        assert_eq!(m.view(id, 0, f64::NAN, 400.0).unwrap_err(), SIZE);
        assert_eq!(m.view(id, 0, 0.0, 400.0).unwrap_err(), SIZE);

        let id2 = m.start(job_for(&s, 0), |_| {}, || None).unwrap();
        assert!(id2 > id);
        wait(m);
        assert_eq!(m.view(id, 0, 600.0, 400.0).unwrap_err(), STALE, "a new scan makes the old map stale");
        assert!(m.view(id2, 0, 600.0, 400.0).unwrap().blocks.iter().all(|b| b.kind != layout::BlockKind::Unseen));
    }

    #[test]
    fn halts_stop_the_scan_and_one_runs_at_a_time() {
        let s = Scratch::new("halt");
        s.file(r"a\b.bin", 10);
        let m = leak();
        let id = m.start(job_for(&s, 0), |_| {}, || Some(HALT_GAME)).unwrap();
        assert_eq!(wait(m), Status::Stopped { id, drive: "T:".into(), why: HALT_GAME.into() });
        assert_eq!(m.view(id, 0, 10.0, 10.0).unwrap_err(), STALE);

        // Held in its first check, so it is still scanning when the second start comes.
        let (go, gate) = mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        let id = m.start(job_for(&s, 0), |_| {}, move || {
            let _ = gate.lock().unwrap().recv_timeout(Duration::from_secs(5));
            None
        })
        .unwrap();
        assert_eq!(m.start(job_for(&s, 0), |_| {}, || None).unwrap_err(), ALREADY);
        m.cancel();
        go.send(()).unwrap();
        // The cancel lands on the next check: the scan is too short to reach it, or it stops there.
        assert!(matches!(wait(m), Status::Ready { id: r, .. } | Status::Stopped { id: r, .. } if r == id));
    }

    /// Read-only: maps C: with this PC's known places and Steam's game folders.
    /// cargo test --no-default-features map_smoke -- --ignored --nocapture
    #[test]
    #[ignore = "scans this PC's C: drive; run by hand"]
    fn map_smoke() {
        let (drive, total, free) = crate::procs::fixed_drives().into_iter().find(|d| d.0 == "C:").unwrap();
        let places = places(&drive);
        let mut dirs = Vec::new();
        if let Some(root) = crate::scanners::steam::steam_root() {
            for lib in crate::scanners::steam::library_dirs(&root) {
                let Ok(rd) = std::fs::read_dir(lib.join(r"steamapps\common")) else { continue };
                dirs.extend(rd.flatten().map(|e| e.path().to_string_lossy().into_owned()));
            }
        }
        let sealed = sealed_set(dirs, &places);
        println!("sealed game folders: {}", sealed.len());
        let m = leak();
        let job = Job { root: PathBuf::from(r"\\?\C:\"), drive, sealed, places, used: total - free };
        let id = m.start(job, |_| {}, || None).unwrap();
        for _ in 0..1200 {
            if !matches!(m.status(), Status::Scanning { .. }) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        println!("{:?}", m.status());
        let gib = |b: u64| b as f64 / (1u64 << 30) as f64;
        let v = m.view(id, 0, 900.0, 520.0).unwrap();
        for b in v.blocks.iter().filter(|b| b.depth == 1) {
            println!("  {:<34} {:>7.1} GiB {:?} {:?} zoom={}", b.name, gib(b.bytes), b.cat, b.kind, b.zoom);
        }
        let users = v.blocks.iter().find(|b| b.name == "Users").and_then(|b| b.id).unwrap();
        let u = m.view(id, users, 900.0, 520.0).unwrap();
        for b in u.blocks.iter().filter(|b| b.depth == 1).take(6) {
            println!("  Users\\{:<27} {:>7.1} GiB {:?}", b.name, gib(b.bytes), b.cat);
        }
        if let Some(unseen) = v.blocks.iter().find(|b| b.kind == layout::BlockKind::Unseen) {
            println!("unseen: {}", unseen.hint.as_deref().unwrap_or(""));
        }
    }

    #[test]
    fn a_panicking_scan_frees_the_map_for_the_next_one() {
        let s = Scratch::new("panic");
        let m = leak();
        let id = m.start(job_for(&s, 0), |_| {}, || panic!("test: halt check failed")).unwrap();
        assert_eq!(wait(m), Status::Stopped { id, drive: "T:".into(), why: FAILED.into() });
        assert!(m.start(job_for(&s, 0), |_| {}, || None).is_ok());
        wait(m);
    }
}
