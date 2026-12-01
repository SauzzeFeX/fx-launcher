//! PC speed check (PC Health > PC health, "Speed check"): is this PC as fast
//! as its own parts should be? Optional and click-only: nobody has to run it.
//!
//! Four parts, in this order so the processor's minute of heat comes last:
//!   * graphics card link: PCIe lanes in use against the card's maximum
//!     (gpu.rs; read-only, instant);
//!   * memory: a short multi-threaded copy against what the sticks' channels
//!     and speed should carry (mem.rs);
//!   * drives: FX's own self-deleting temp file, never game files (disk.rs);
//!   * processor: a pure Rust work loop, burst against a full minute (cpu.rs).
//!
//! Raw numbers are stored per run (`db.add_speed_run("pc", ..)`); findings
//! are worked out when a run is shown (expect.rs), so history follows any
//! change to the first-guess thresholds. No admin, no drivers, no changes to
//! the PC, no power-plan changes, no temperatures.

pub mod cmds;
mod cpu;
mod disk;
mod expect;
mod gpu;
mod mem;
#[cfg(test)]
mod live;

use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

pub use disk::Target;

/// Version of the stored `Run` layout.
pub const VERSION: u32 = 1;

pub const ALREADY: &str = "The speed check is already running.";
const STOPPED: &str = "Stopped. Nothing was left behind.";
const FAILED: &str = "The speed check didn't finish. FX's test file was removed. Try again.";
pub const HALT_CHECK: &str = "Stopped for the bottleneck check, so it isn't disturbed. Run the speed check again when it's done.";
pub const HALT_GAME: &str = "Stopped because a game started, so it doesn't slow the game down. Run it again when you're done playing.";

/// A drive the check leaves alone, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Skipped {
    pub drive: String,
    pub why: String,
}

/// One finished check: raw numbers only. Never holds a path.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Run {
    pub v: u32,
    pub at: i64,
    /// "ac" | "battery" | "unknown"
    pub power: String,
    /// The PC has a battery (a laptop or a tablet).
    pub battery: bool,
    pub gpu: Vec<gpu::Link>,
    pub mem: Option<mem::MemResult>,
    pub disks: Vec<disk::DiskResult>,
    pub skipped: Vec<Skipped>,
    pub cpu: Option<cpu::CpuResult>,
    /// Parts that couldn't be measured, in plain words.
    pub notes: Vec<String>,
}

/// How long each part runs. `FULL` is what users get; tests shorten it.
#[derive(Debug, Clone, Copy)]
pub struct Times {
    /// The temp file's size per drive.
    pub file_bytes: u64,
    /// A slow drive stops writing after this long and reads what it wrote.
    pub write_cap: Duration,
    /// Each read phase.
    pub disk_phase: Duration,
    pub mem: Duration,
    pub cpu_single: Duration,
    pub cpu_all: Duration,
    pub cpu_sustained: Duration,
}

impl Times {
    pub const FULL: Times = Times {
        file_bytes: 1 << 30,
        write_cap: Duration::from_secs(15),
        disk_phase: Duration::from_secs(5),
        mem: Duration::from_millis(2500),
        cpu_single: Duration::from_secs(5),
        cpu_all: Duration::from_secs(5),
        cpu_sustained: Duration::from_secs(60),
    };
}

/// Everything a check needs, worked out before it starts.
pub struct Plan {
    pub disks: Vec<Target>,
    pub skipped: Vec<Skipped>,
    pub times: Times,
}

impl Plan {
    /// The steps the page lists, in order.
    pub fn steps(&self) -> Vec<String> {
        let mut s = vec!["Graphics card link".to_string(), "Memory".to_string()];
        s.extend(self.disks.iter().map(|d| format!("Drive {}", d.drive)));
        s.push("Processor".into());
        s
    }

    /// About how long the check takes, in seconds.
    pub fn seconds(&self) -> u64 {
        let t = &self.times;
        let disk: u64 = self.disks.iter().map(|d| disk::write_guess_s(d.class, t) + 2 * t.disk_phase.as_secs()).sum();
        1 + t.mem.as_secs().max(1) + 1 + disk + (t.cpu_single + t.cpu_all + t.cpu_sustained).as_secs()
    }
}

/// What the page shows; also sent as the `pcspeed-progress` event.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Status {
    Idle,
    #[serde(rename_all = "camelCase")]
    Running {
        steps: Vec<String>,
        /// Index into `steps`.
        step: usize,
        /// How far the current step is, 0 to 1.
        part: f32,
        /// What the current step is doing, in plain words.
        label: String,
    },
    /// Finished and saved as history row `id`.
    Done { id: i64 },
    Stopped { why: String },
}

struct Inner {
    status: Status,
    cancel: Option<Arc<AtomicBool>>,
}

pub struct Runner(Mutex<Inner>);

pub static RUNNER: Runner = Runner::new();

/// Handed to each part: says whether to go on, and reports progress.
pub struct Ctl<'a> {
    runner: &'static Runner,
    cancel: &'a AtomicBool,
    halt: &'a dyn Fn() -> Option<&'static str>,
    emit: &'a dyn Fn(&Status),
    step: usize,
    /// The step and label last sent to the page.
    sent: (usize, String),
    last_halt: Instant,
    last_emit: Instant,
    why: Option<&'static str>,
}

impl Ctl<'_> {
    /// False once the check should stop: Stop was clicked, or `halt` gave a
    /// reason (asked about four times a second). Cheap enough to call per
    /// read: progress goes out when the step or label changes, otherwise at
    /// most four times a second.
    pub fn go(&mut self, part: f32, label: &str) -> bool {
        if self.why.is_some() {
            return false;
        }
        if self.cancel.load(Ordering::Relaxed) {
            self.why = Some(STOPPED);
            return false;
        }
        if self.last_halt.elapsed() >= Duration::from_millis(250) {
            self.last_halt = Instant::now();
            if let Some(w) = (self.halt)() {
                self.why = Some(w);
                return false;
            }
        }
        let fresh = self.sent.0 != self.step || self.sent.1 != label;
        if fresh || self.last_emit.elapsed() >= Duration::from_millis(250) {
            self.last_emit = Instant::now();
            if fresh {
                self.sent = (self.step, label.to_string());
            }
            if let Some(s) = self.runner.progress(self.step, part.clamp(0.0, 1.0), label) {
                (self.emit)(&s);
            }
        }
        true
    }

    fn stopped(&self) -> bool {
        self.why.is_some()
    }
}

#[cfg(test)]
fn no_emit(_: &Status) {}

#[cfg(test)]
impl<'a> Ctl<'a> {
    /// A `Ctl` for running one part on its own in tests.
    pub fn test(cancel: &'a AtomicBool, halt: &'a dyn Fn() -> Option<&'static str>) -> Self {
        static IDLE: Runner = Runner::new();
        Ctl { runner: &IDLE, cancel, halt, emit: &no_emit, step: 0, sent: (usize::MAX, String::new()), last_halt: Instant::now(), last_emit: Instant::now(), why: None }
    }
}

/// Sets a stop flag when dropped, so worker threads end even if the
/// thread that would have stopped them panics.
pub struct StopOnDrop<'a>(pub &'a AtomicBool);

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// AC power, battery, or unknown; and whether the PC has a battery at all.
fn power() -> (String, bool) {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut s) }.is_err() {
        return ("unknown".into(), false);
    }
    let on = match s.ACLineStatus {
        0 => "battery",
        1 => "ac",
        _ => "unknown",
    };
    // 128: no system battery; 255: unknown.
    (on.into(), s.BatteryFlag != 128 && s.BatteryFlag != 255)
}

impl Runner {
    pub const fn new() -> Self {
        Runner(Mutex::new(Inner { status: Status::Idle, cancel: None }))
    }

    // Only plain values are kept under this lock, so a panic elsewhere can't leave it half-changed.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn status(&self) -> Status {
        self.lock().status.clone()
    }

    pub fn running(&self) -> bool {
        matches!(self.lock().status, Status::Running { .. })
    }

    pub fn stop(&self) {
        if let Some(c) = &self.lock().cancel {
            c.store(true, Ordering::Relaxed);
        }
    }

    /// Updates the running step; the new status, or None once the run is over.
    fn progress(&self, step: usize, p: f32, l: &str) -> Option<Status> {
        let mut g = self.lock();
        match &mut g.status {
            Status::Running { step: s, part, label, .. } => {
                (*s, *part) = (step, p);
                if label != l {
                    *label = l.to_string();
                }
                Some(g.status.clone())
            }
            _ => None,
        }
    }

    /// Starts the check on a thread of its own and returns at once. `halt`
    /// is asked about four times a second; a reason stops the check. `save`
    /// stores a finished run and returns its history id.
    pub fn start(
        &'static self,
        plan: Plan,
        emit: impl Fn(&Status) + Send + 'static,
        halt: impl Fn() -> Option<&'static str> + Send + 'static,
        save: impl FnOnce(&Run) -> Result<i64, String> + Send + 'static,
    ) -> Result<(), &'static str> {
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut g = self.lock();
            if matches!(g.status, Status::Running { .. }) {
                return Err(ALREADY);
            }
            g.cancel = Some(cancel.clone());
            g.status = Status::Running { steps: plan.steps(), step: 0, part: 0.0, label: "Starting…".into() };
        }
        emit(&self.status());
        let run = move || {
            let mut ctl = Ctl {
                runner: self,
                cancel: &cancel,
                halt: &halt,
                emit: &emit,
                step: 0,
                sent: (usize::MAX, String::new()),
                last_halt: Instant::now(),
                last_emit: Instant::now(),
                why: None,
            };
            let result = std::panic::catch_unwind(AssertUnwindSafe(|| measure(&plan, &mut ctl)));
            let why = ctl.why;
            drop(ctl);
            let status = match result {
                Ok(_) if cancel.load(Ordering::Relaxed) => Status::Stopped { why: STOPPED.into() },
                Ok(_) if why.is_some() => Status::Stopped { why: why.unwrap_or(STOPPED).into() },
                Ok(run) => match std::panic::catch_unwind(AssertUnwindSafe(|| save(&run))) {
                    Ok(Ok(id)) => Status::Done { id },
                    Ok(Err(e)) => Status::Stopped { why: format!("The check finished, but FX couldn't save the result: {e}") },
                    Err(_) => Status::Stopped { why: "The check finished, but FX couldn't save the result. Try again.".into() },
                },
                Err(_) => Status::Stopped { why: FAILED.into() },
            };
            // `halt` holds the caller's job claim: free it before the page hears the check is over.
            drop(halt);
            let mut g = self.lock();
            g.status = status.clone();
            g.cancel = None;
            drop(g);
            emit(&status);
        };
        if std::thread::Builder::new().name("pc-speed-check".into()).spawn(run).is_err() {
            let mut g = self.lock();
            g.status = Status::Stopped { why: FAILED.into() };
            g.cancel = None;
            return Err(FAILED);
        }
        Ok(())
    }
}

/// Runs every part in order. Returns early (with what it has) once `ctl` says stop.
fn measure(plan: &Plan, ctl: &mut Ctl) -> Run {
    let (power, battery) = power();
    let mut run = Run { v: VERSION, at: crate::models::now_unix(), power, battery, skipped: plan.skipped.clone(), ..Default::default() };
    let t = plan.times;

    ctl.step = 0;
    if !ctl.go(0.0, "Reading the graphics card's link") {
        return run;
    }
    run.gpu = gpu::links();

    ctl.step = 1;
    match mem::measure(t.mem, ctl) {
        Ok(Some(m)) => run.mem = Some(m),
        Ok(None) => return run,
        Err(why) => run.notes.push(format!("Memory: {why}")),
    }

    for (i, d) in plan.disks.iter().enumerate() {
        ctl.step = 2 + i;
        match disk::run(d, &t, ctl) {
            Ok(Some(r)) => run.disks.push(r),
            Ok(None) => return run,
            Err(why) => run.skipped.push(Skipped { drive: d.drive.clone(), why }),
        }
    }

    ctl.step = 2 + plan.disks.len();
    if let Some(c) = cpu::measure(&t, ctl) {
        run.cpu = Some(c);
    }
    if !ctl.stopped() {
        ctl.go(1.0, "Done");
    }
    run
}

/// A stored run with its findings, for the page.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PastRun {
    pub id: i64,
    pub at: i64,
    pub run: Run,
    pub findings: Vec<crate::modules::health::HealthCheck>,
}

/// History rows (newest first) turned into runs with findings. Rows that
/// don't parse are left out.
pub fn past_runs(rows: Vec<(i64, i64, String, String)>) -> Vec<PastRun> {
    let runs: Vec<(i64, i64, Run)> = rows.into_iter().filter_map(|(id, at, _, data)| Some((id, at, serde_json::from_str::<Run>(&data).ok()?))).collect();
    (0..runs.len())
        .map(|i| {
            let (id, at, run) = &runs[i];
            let older: Vec<&Run> = runs[i + 1..].iter().map(|r| &r.2).collect();
            PastRun { id: *id, at: *at, run: run.clone(), findings: expect::findings(run, &older) }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_and_time_follow_the_plan() {
        let plan = Plan {
            disks: vec![Target::test("C:", disk::Class::Nvme), Target::test("D:", disk::Class::Hdd)],
            skipped: vec![],
            times: Times::FULL,
        };
        assert_eq!(plan.steps(), ["Graphics card link", "Memory", "Drive C:", "Drive D:", "Processor"]);
        let s = plan.seconds();
        assert!((90..=150).contains(&s), "about two minutes, got {s}");
    }

    #[test]
    fn history_rows_parse_and_skip_junk() {
        let run = Run { v: VERSION, at: 5, power: "ac".into(), ..Default::default() };
        let rows = vec![(2, 5, String::new(), serde_json::to_string(&run).unwrap()), (1, 4, String::new(), "not json".into())];
        let past = past_runs(rows);
        assert_eq!(past.len(), 1);
        assert_eq!(past[0].id, 2);
    }
}
