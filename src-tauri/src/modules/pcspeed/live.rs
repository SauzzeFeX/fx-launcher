//! Shortened live runs on the PC running the tests. All `#[ignore]`: run
//! each by exact name, for example
//! `cargo test --no-default-features -- --ignored --exact modules::pcspeed::live::disk_short`.
//! Never the full 1 GB / 60 s check. Numbers go to the console only.

use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::disk::{self, Target, FILE_NAME};
use super::*;

const SHORT: Times = Times {
    file_bytes: 100 << 20,
    write_cap: Duration::from_secs(3),
    disk_phase: Duration::from_secs(2),
    mem: Duration::from_secs(1),
    cpu_single: Duration::from_secs(2),
    cpu_all: Duration::from_secs(2),
    cpu_sustained: Duration::from_secs(2),
};

fn no_halt() -> Option<&'static str> {
    None
}

/// A folder of its own under %TEMP% (on C:), and the test file's place in it.
fn place(tag: &str) -> (PathBuf, Target) {
    let dir = std::env::temp_dir().join(format!("fx-pcspeed-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(FILE_NAME);
    (dir, Target { drive: "C:".into(), class: disk::class_of('C'), file })
}

fn gone(dir: PathBuf, t: &Target) {
    assert!(!t.file.exists(), "the test file must be gone");
    std::fs::remove_dir(&dir).expect("the folder is empty again");
}

#[test]
#[ignore]
fn disk_short() {
    let (dir, t) = place("disk");
    let cancel = AtomicBool::new(false);
    let r = disk::run(&t, &SHORT, &mut Ctl::test(&cancel, &no_halt)).unwrap().unwrap();
    println!("class {:?}: write {:.0} MB/s, read {:.0} MB/s, random {:.1} MB/s, {:.0} MB written", t.class, r.write_mbs, r.read_mbs, r.random_mbs, r.written_mb);
    assert!(r.write_mbs > 0.0 && r.read_mbs > 0.0 && r.random_mbs > 0.0);
    assert!(r.written_mb > 60.0 && r.written_mb <= 105.0);
    gone(dir, &t);
}

#[test]
#[ignore]
fn disk_stop_mid_write() {
    let (dir, t) = place("stop");
    let cancel = AtomicBool::new(false);
    let r = std::thread::scope(|s| {
        // Stop as soon as the file exists.
        s.spawn(|| {
            let start = Instant::now();
            while !t.file.exists() && start.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(t.file.exists(), "the file was made");
            cancel.store(true, Ordering::Relaxed);
        });
        disk::run(&t, &SHORT, &mut Ctl::test(&cancel, &no_halt))
    });
    assert_eq!(r, Ok(None));
    gone(dir, &t);
}

#[test]
#[ignore]
fn disk_panic_leaves_nothing() {
    let (dir, t) = place("panic");
    let cancel = AtomicBool::new(false);
    let boom = || -> Option<&'static str> { panic!("a part went wrong") };
    let r = std::panic::catch_unwind(AssertUnwindSafe(|| disk::run(&t, &SHORT, &mut Ctl::test(&cancel, &boom))));
    assert!(r.is_err());
    gone(dir, &t);
}

#[test]
#[ignore]
fn memory_short() {
    let cancel = AtomicBool::new(false);
    let m = mem::measure(SHORT.mem, &mut Ctl::test(&cancel, &no_halt)).unwrap().unwrap();
    println!("{:.1} GB/s; {} sticks, {} MT/s, {:?}, expected {:.1} GB/s, rated known: {}", m.gbs, m.sticks, m.mts, m.kind, m.expected_gbs, m.rated.is_some());
    assert!(m.gbs > 0.5);
    for f in expect::findings(&Run { mem: Some(m), ..Default::default() }, &[]) {
        println!("{} | {} | {}", f.status, f.title, f.value);
    }
}

#[test]
#[ignore]
fn processor_short() {
    let cancel = AtomicBool::new(false);
    let c = cpu::measure(&SHORT, &mut Ctl::test(&cancel, &no_halt)).unwrap();
    let counted = c.perf.iter().filter(|p| p.is_some()).count();
    println!("{} threads, single {:.0}, burst {:.0}, {} seconds, perf counter read {} times", c.threads, c.single, c.burst, c.series.len(), counted);
    assert!(c.single > 0.0 && c.burst > c.single);
    assert!((3..=4).contains(&c.series.len()));
}

#[test]
#[ignore]
fn graphics_link() {
    for l in gpu::links() {
        println!("x{} of x{}, gen {} of {}", l.width, l.max_width, l.speed, l.max_speed);
        assert!(l.width <= 32 && l.max_width <= 32);
    }
    println!("C: is {:?}", disk::class_of('C'));
}

#[test]
#[ignore]
fn whole_check_short() {
    static R: Runner = Runner::new();
    static SEEN: Mutex<Vec<Status>> = Mutex::new(Vec::new());
    let (dir, t) = place("whole");
    let plan = Plan { disks: vec![t.clone()], skipped: vec![Skipped { drive: "Z:".into(), why: "invented".into() }], times: SHORT };
    R.start(plan, |s| SEEN.lock().unwrap().push(s.clone()), no_halt, |run| {
        assert_eq!(run.disks.len(), 1);
        assert!(run.mem.is_some() && run.cpu.is_some());
        let json = serde_json::to_string(run).unwrap();
        assert!(!json.contains("fx-pcspeed"), "no paths in the stored run");
        let back = past_runs(vec![(7, run.at, String::new(), json)]);
        for f in &back[0].findings {
            println!("{} | {} | {}", f.status, f.title, f.value);
        }
        Ok(7)
    })
    .unwrap();
    let start = Instant::now();
    while R.running() && start.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(R.status(), Status::Done { id: 7 });
    let seen = SEEN.lock().unwrap();
    assert!(seen.len() > 5, "progress was sent");
    assert!(seen.iter().any(|s| matches!(s, Status::Running { step: 2, .. })));
    gone(dir, &t);
}

/// A panic while saving ends as Stopped (not stuck on Running), and the
/// job claim, which `halt` owns, is gone before the page hears it ended.
#[test]
#[ignore]
fn save_panic_ends_stopped_after_the_claim_is_freed() {
    static R: Runner = Runner::new();
    static FREED: AtomicBool = AtomicBool::new(false);
    static FREED_AT_END: Mutex<Option<bool>> = Mutex::new(None);
    struct Claim;
    impl Drop for Claim {
        fn drop(&mut self) {
            FREED.store(true, Ordering::SeqCst);
        }
    }
    let claim = Claim;
    let halt = move || {
        let _held = &claim;
        None
    };
    let emit = |s: &Status| {
        if !matches!(s, Status::Running { .. }) {
            *FREED_AT_END.lock().unwrap() = Some(FREED.load(Ordering::SeqCst));
        }
    };
    let plan = Plan { disks: vec![], skipped: vec![], times: SHORT };
    R.start(plan, emit, halt, |_| panic!("invented")).unwrap();
    let start = Instant::now();
    while R.running() && start.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(matches!(R.status(), Status::Stopped { .. }), "{:?}", R.status());
    assert_eq!(*FREED_AT_END.lock().unwrap(), Some(true), "claim freed before the final event");
}
