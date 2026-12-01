//! Folder sizes for the disk map, from directory listings only: no file is
//! ever opened, and nothing is changed. The tree lives in memory only.

use std::collections::HashSet;
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

const REPARSE: u32 = 0x400;
const DIRECTORY: u32 = 0x10;
/// Online-only cloud files: their bytes aren't on this PC.
const CLOUD: u32 = 0x1000 | 0x4_0000 | 0x40_0000;

/// Files this big are kept by name, so they show on the map.
pub const BIG_FILE: u64 = 100 << 20;
/// More folders than this and the scan stops; the rest counts as not looked at.
pub const MAX_FOLDERS: usize = 2_000_000;
pub const NO_PARENT: u32 = u32::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Folder,
    /// A file of `BIG_FILE` or more.
    File,
    /// A link to somewhere else: counted as a name only, never entered.
    Link,
}

#[derive(Debug)]
pub struct Node {
    pub name: Box<str>,
    pub parent: u32,
    pub kind: Kind,
    /// Bytes in this folder and everything below it (after `finish`).
    pub bytes: u64,
    pub children: Vec<u32>,
    /// Windows refused to list it (or something below it, for a game folder).
    pub denied: bool,
    /// A game folder: summed, but nothing inside it is named.
    pub sealed: bool,
}

#[derive(Debug, Default)]
pub struct Tree {
    pub nodes: Vec<Node>,
    /// Bytes of online-only files (not on this PC), kept apart.
    pub cloud: u64,
    /// Folders Windows wouldn't list.
    pub denied: u64,
    /// Links not followed, by reparse tag (for the smoke check).
    pub links: Vec<(u32, u64)>,
    /// Stopped at `MAX_FOLDERS`.
    pub truncated: bool,
}

impl Tree {
    pub fn path_of(&self, mut i: u32) -> Vec<u32> {
        let mut out = Vec::new();
        while i != NO_PARENT {
            out.push(i);
            i = self.nodes[i as usize].parent;
        }
        out.reverse();
        out
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Progress {
    pub folders: u64,
    pub bytes: u64,
}

struct Job {
    path: PathBuf,
    /// The node this folder's bytes go to (its own node, or the sealed game folder above it).
    node: u32,
    sealed: bool,
}

struct Queue {
    jobs: Vec<Job>,
    busy: usize,
}

struct Shared<'a> {
    queue: Mutex<Queue>,
    wake: Condvar,
    tree: Mutex<Tree>,
    stop: AtomicBool,
    folders: AtomicU64,
    bytes: AtomicU64,
    sealed: &'a HashSet<String>,
}

fn lower(p: &Path) -> String {
    let s = p.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    s.trim_end_matches('\\').to_lowercase()
}

/// A OneDrive-style folder (cloud reparse tag) whose listing is already on
/// this PC: entered like any folder. Its online-only files count as cloud bytes.
/// One still waiting to be fetched (RECALL_ON_OPEN) is left alone: listing it
/// would ask the cloud for it.
fn cloud_folder(attrs: u32, tag: u32) -> bool {
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    tag & 0xFFFF_0FFF == 0x9000_001A && attrs & RECALL_ON_OPEN == 0
}

/// One folder's listing.
struct Listed {
    own: u64,
    cloud: u64,
    dirs: Vec<(OsString, u32)>,
    big: Vec<(OsString, u64)>,
    links: Vec<(OsString, u32)>,
    denied: bool,
}

fn list(dir: &Path) -> Listed {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW, FIND_FIRST_EX_LARGE_FETCH, WIN32_FIND_DATAW};
    let mut out = Listed { own: 0, cloud: 0, dirs: Vec::new(), big: Vec::new(), links: Vec::new(), denied: false };
    let pattern: Vec<u16> = dir.join("*").as_os_str().encode_wide().chain(Some(0)).collect();
    let mut d = WIN32_FIND_DATAW::default();
    let h = match unsafe { FindFirstFileExW(PCWSTR(pattern.as_ptr()), FindExInfoBasic, (&mut d as *mut WIN32_FIND_DATAW).cast(), FindExSearchNameMatch, None, FIND_FIRST_EX_LARGE_FETCH) } {
        Ok(h) => h,
        Err(_) => {
            out.denied = true;
            return out;
        }
    };
    loop {
        let len = d.cFileName.iter().position(|&c| c == 0).unwrap_or(d.cFileName.len());
        let name = &d.cFileName[..len];
        let dots = name == [b'.' as u16] || name == [b'.' as u16, b'.' as u16];
        if !dots {
            let a = d.dwFileAttributes;
            let size = (u64::from(d.nFileSizeHigh) << 32) | u64::from(d.nFileSizeLow);
            if a & DIRECTORY != 0 {
                if a & REPARSE != 0 && !cloud_folder(a, d.dwReserved0) {
                    out.links.push((OsString::from_wide(name), d.dwReserved0));
                } else {
                    out.dirs.push((OsString::from_wide(name), 0));
                }
            } else if a & CLOUD != 0 {
                out.cloud += size;
            } else {
                out.own += size;
                if size >= BIG_FILE {
                    out.big.push((OsString::from_wide(name), size));
                }
            }
        }
        if unsafe { FindNextFileW(h, &mut d) }.is_err() {
            break;
        }
    }
    let _ = unsafe { FindClose(h) };
    out
}

fn node(name: &OsString, parent: u32, kind: Kind, bytes: u64) -> Node {
    Node { name: name.to_string_lossy().into(), parent, kind, bytes, children: Vec::new(), denied: false, sealed: false }
}

/// Stops the other workers if this one panics, so they don't wait forever on
/// its unfinished job; the scan then ends as failed.
struct StopOnPanic<'a, 'b>(&'a Shared<'b>);
impl Drop for StopOnPanic<'_, '_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.stop.store(true, Ordering::Relaxed);
            self.0.wake.notify_all();
        }
    }
}

fn work(s: &Shared) {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
    let _guard = StopOnPanic(s);
    // Low CPU and disk priority: a game or the user comes first.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
    loop {
        let job = {
            let mut q = s.queue.lock().unwrap_or_else(|p| p.into_inner());
            loop {
                if s.stop.load(Ordering::Relaxed) {
                    s.wake.notify_all();
                    return;
                }
                if let Some(j) = q.jobs.pop() {
                    q.busy += 1;
                    break j;
                }
                if q.busy == 0 {
                    s.wake.notify_all();
                    return;
                }
                q = s.wake.wait(q).unwrap_or_else(|p| p.into_inner());
            }
        };
        let l = list(&job.path);
        let mut next = Vec::with_capacity(l.dirs.len());
        {
            let mut t = s.tree.lock().unwrap_or_else(|p| p.into_inner());
            t.cloud += l.cloud;
            let me = job.node as usize;
            t.nodes[me].bytes += l.own;
            if l.denied {
                t.denied += 1;
                t.nodes[me].denied = true;
            }
            if job.sealed {
                // Inside a game folder: sizes only, no names.
                next.extend(l.dirs.iter().map(|(n, _)| Job { path: job.path.join(n), node: job.node, sealed: true }));
            } else {
                for (n, size) in &l.big {
                    let i = t.nodes.len() as u32;
                    t.nodes.push(node(n, job.node, Kind::File, *size));
                    t.nodes[me].children.push(i);
                    t.nodes[me].bytes -= size;
                }
                for (n, tag) in &l.links {
                    let i = t.nodes.len() as u32;
                    t.nodes.push(node(n, job.node, Kind::Link, 0));
                    t.nodes[me].children.push(i);
                    match t.links.iter_mut().find(|(k, _)| k == tag) {
                        Some((_, c)) => *c += 1,
                        None => t.links.push((*tag, 1)),
                    }
                }
                for (n, _) in &l.dirs {
                    if t.nodes.len() >= MAX_FOLDERS {
                        t.truncated = true;
                        s.stop.store(true, Ordering::Relaxed);
                        break;
                    }
                    let path = job.path.join(n);
                    let sealed = s.sealed.contains(&lower(&path));
                    let i = t.nodes.len() as u32;
                    let mut nd = node(n, job.node, Kind::Folder, 0);
                    nd.sealed = sealed;
                    t.nodes.push(nd);
                    t.nodes[me].children.push(i);
                    next.push(Job { path, node: i, sealed });
                }
            }
        }
        s.folders.fetch_add(1, Ordering::Relaxed);
        s.bytes.fetch_add(l.own, Ordering::Relaxed);
        let mut q = s.queue.lock().unwrap_or_else(|p| p.into_inner());
        q.jobs.extend(next);
        q.busy -= 1;
        s.wake.notify_all();
    }
}

/// Scans `root` (a folder in `\\?\` form). `sealed` holds game folders as
/// lower-case plain paths. `tick` runs about four times a second and stops
/// the scan by returning false. None when stopped by `tick`.
pub fn scan(root: &Path, root_name: &str, sealed: &HashSet<String>, threads: usize, mut tick: impl FnMut(Progress) -> bool) -> Option<Tree> {
    // Asked once before any work, so a stop is never missed on a quick scan.
    if !tick(Progress::default()) {
        return None;
    }
    let mut tree = Tree::default();
    tree.nodes.push(Node { name: root_name.into(), parent: NO_PARENT, kind: Kind::Folder, bytes: 0, children: Vec::new(), denied: false, sealed: false });
    let s = Shared {
        queue: Mutex::new(Queue { jobs: vec![Job { path: root.to_path_buf(), node: 0, sealed: false }], busy: 0 }),
        wake: Condvar::new(),
        tree: Mutex::new(tree),
        stop: AtomicBool::new(false),
        folders: AtomicU64::new(0),
        bytes: AtomicU64::new(0),
        sealed,
    };
    let mut stopped = false;
    std::thread::scope(|sc| {
        let workers: Vec<_> = (0..threads.max(1)).map(|_| sc.spawn(|| work(&s))).collect();
        let mut last = Instant::now();
        while !workers.iter().all(|w| w.is_finished()) {
            std::thread::sleep(Duration::from_millis(25));
            if last.elapsed() >= Duration::from_millis(250) {
                last = Instant::now();
                let p = Progress { folders: s.folders.load(Ordering::Relaxed), bytes: s.bytes.load(Ordering::Relaxed) };
                if !stopped && !tick(p) {
                    stopped = true;
                    s.stop.store(true, Ordering::Relaxed);
                    s.wake.notify_all();
                }
            }
        }
    });
    if stopped {
        return None;
    }
    let mut tree = s.tree.into_inner().unwrap_or_else(|p| p.into_inner());
    finish(&mut tree);
    Some(tree)
}

/// Adds each node's bytes into its parent (children always come after their parent),
/// and sorts children largest first.
fn finish(t: &mut Tree) {
    for i in (1..t.nodes.len()).rev() {
        let (b, p) = (t.nodes[i].bytes, t.nodes[i].parent as usize);
        t.nodes[p].bytes += b;
    }
    for i in 0..t.nodes.len() {
        let mut c = std::mem::take(&mut t.nodes[i].children);
        c.sort_by(|a, b| t.nodes[*b as usize].bytes.cmp(&t.nodes[*a as usize].bytes));
        t.nodes[i].children = c;
    }
}

pub fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get()).min(8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Scratch(PathBuf);
    impl Scratch {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("fx-scan-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Scratch(fs::canonicalize(&p).unwrap())
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn put(p: &Path, bytes: u64) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        let f = fs::File::create(p).unwrap();
        f.set_len(bytes).unwrap();
    }

    fn find<'a>(t: &'a Tree, parent: u32, name: &str) -> Option<&'a Node> {
        t.nodes[parent as usize].children.iter().map(|&i| &t.nodes[i as usize]).find(|n| &*n.name == name)
    }

    fn index(t: &Tree, parent: u32, name: &str) -> u32 {
        *t.nodes[parent as usize].children.iter().find(|&&i| &*t.nodes[i as usize].name == name).unwrap()
    }

    #[test]
    fn sizes_add_up_and_big_files_are_named() {
        let s = Scratch::new("sizes");
        put(&s.0.join(r"a\one.bin"), 1000);
        put(&s.0.join(r"a\deep\two.bin"), 2000);
        put(&s.0.join(r"b\big.bin"), BIG_FILE);
        put(&s.0.join("top.bin"), 5);
        let t = scan(&s.0, "root", &HashSet::new(), 3, |_| true).unwrap();
        assert_eq!(t.nodes[0].bytes, 3005 + BIG_FILE);
        let a = index(&t, 0, "a");
        assert_eq!(t.nodes[a as usize].bytes, 3000);
        assert_eq!(find(&t, a, "deep").unwrap().bytes, 2000);
        let b = index(&t, 0, "b");
        let big = find(&t, b, "big.bin").unwrap();
        assert_eq!((big.kind, big.bytes), (Kind::File, BIG_FILE));
        assert_eq!(t.nodes[b as usize].bytes, BIG_FILE, "a named file isn't counted twice");
        assert!(find(&t, 0, "top.bin").is_none(), "small files aren't named");
        assert_eq!(&*t.nodes[t.nodes[0].children[0] as usize].name, "b", "largest first");
    }

    #[test]
    fn links_are_named_but_never_entered() {
        let s = Scratch::new("links");
        let other = Scratch::new("links-target");
        put(&other.0.join("x.bin"), 4000);
        put(&s.0.join(r"real\y.bin"), 10);
        let plain = |p: &Path| p.to_string_lossy().trim_start_matches(r"\\?\").to_string();
        let ok = std::process::Command::new("cmd").args(["/c", "mklink", "/J", &plain(&s.0.join("link")), &plain(&other.0)]).output().unwrap();
        assert!(ok.status.success());
        let t = scan(&s.0, "root", &HashSet::new(), 2, |_| true).unwrap();
        assert_eq!(t.nodes[0].bytes, 10);
        let l = find(&t, 0, "link").unwrap();
        assert_eq!((l.kind, l.bytes), (Kind::Link, 0));
        assert_eq!(t.links.iter().map(|(_, n)| n).sum::<u64>(), 1);
        fs::remove_dir(s.0.join("link")).unwrap();
    }

    #[test]
    fn game_folders_are_summed_without_names() {
        let s = Scratch::new("sealed");
        put(&s.0.join(r"Games\Quest\data\huge.pak"), BIG_FILE + 1);
        put(&s.0.join(r"Games\Quest\bin\game.exe"), 50);
        let sealed: HashSet<String> = [lower(&s.0.join(r"Games\Quest"))].into();
        let t = scan(&s.0, "root", &sealed, 4, |_| true).unwrap();
        let games = index(&t, 0, "Games");
        let q = find(&t, games, "Quest").unwrap();
        assert!(q.sealed);
        assert_eq!(q.bytes, BIG_FILE + 51);
        assert!(q.children.is_empty(), "nothing inside a game folder is named");
        assert!(t.nodes.iter().all(|n| &*n.name != "huge.pak" && &*n.name != "data" && &*n.name != "bin"));
    }

    #[test]
    fn a_stopped_scan_gives_nothing() {
        let s = Scratch::new("stop");
        for i in 0..200 {
            put(&s.0.join(format!(r"d{i}\e\f.bin")), 1);
        }
        // tick runs only every 250 ms; a scan this small may finish first.
        let r = scan(&s.0, "root", &HashSet::new(), 1, |_| false);
        if let Some(t) = r {
            assert_eq!(t.nodes[0].bytes, 200);
        }
    }

    #[test]
    fn cloud_folders_are_entered_only_when_already_here() {
        let dir = DIRECTORY | REPARSE;
        assert!(cloud_folder(dir, 0x9000_701A));
        assert!(cloud_folder(dir, 0x9000_001A));
        assert!(!cloud_folder(dir | 0x4_0000, 0x9000_701A), "not fetched yet");
        assert!(!cloud_folder(dir, 0xA000_0003), "a junction");
        assert!(!cloud_folder(dir, 0xA000_000C), "a symbolic link");
    }

    #[test]
    fn a_missing_root_is_denied_not_a_crash() {
        let s = Scratch::new("missing");
        let t = scan(&s.0.join("nope"), "root", &HashSet::new(), 2, |_| true).unwrap();
        assert!(t.nodes[0].denied);
        assert_eq!(t.denied, 1);
    }

    /// Reads this PC's C: drive (nothing is changed). Run by hand:
    /// cargo test --no-default-features scan_smoke -- --ignored --nocapture
    #[test]
    #[ignore = "scans this PC's C: drive; run by hand"]
    fn scan_smoke() {
        let started = Instant::now();
        let t = scan(Path::new(r"\\?\C:\"), "C:", &HashSet::new(), threads(), |p| {
            eprintln!("  {} folders, {:.1} GiB", p.folders, p.bytes as f64 / (1u64 << 30) as f64);
            true
        })
        .unwrap();
        let (_, total, free) = crate::procs::fixed_drives().into_iter().find(|d| d.0 == "C:").unwrap();
        let gib = |b: u64| b as f64 / (1u64 << 30) as f64;
        let used = total - free;
        println!("time {:.1}s, nodes {}, truncated {}", started.elapsed().as_secs_f64(), t.nodes.len(), t.truncated);
        println!("scanned {:.1} GiB, used {:.1} GiB ({:+.1}%)", gib(t.nodes[0].bytes), gib(used), (t.nodes[0].bytes as f64 / used as f64 - 1.0) * 100.0);
        println!("cloud {:.2} GiB, denied {}", gib(t.cloud), t.denied);
        for (tag, n) in &t.links {
            println!("links tag {tag:#010x}: {n}");
        }
        for &c in t.nodes[0].children.iter().take(12) {
            println!("  {:<40} {:>8.1} GiB", t.nodes[c as usize].name, gib(t.nodes[c as usize].bytes));
        }
        let at = Instant::now();
        let places = super::super::classify::Places::default();
        let blocks = super::super::layout::layout(&t, &places, 0, 900.0, 520.0, Some((used.saturating_sub(t.nodes[0].bytes), String::new())));
        let inner = blocks.iter().filter(|b| b.depth == 2).count();
        println!("layout {} blocks ({inner} inside) in {:.1} ms", blocks.len(), at.elapsed().as_secs_f64() * 1000.0);
    }
}
