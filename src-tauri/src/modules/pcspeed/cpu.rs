//! Processor: a pure Rust work loop that fits in each core's own cache, so it
//! measures the cores, not the memory. One thread for a burst, then every
//! thread for a burst that runs straight on into a full minute. Throughput
//! is counted every second next to Windows' "% Processor Performance" and
//! "% Performance Limit" counters (PDH, no admin), so a slowdown can be told
//! apart: the counters move when cooling or a power limit holds the
//! processor back, and don't when another program took the time.
//! Compared only with itself and its own history: no score database, no
//! temperatures, no power-plan changes.

use std::hint::black_box;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::core::PCWSTR;
use windows::Win32::System::Performance::*;

use super::{Ctl, StopOnDrop, Times};

/// Loop rounds between counter updates: well under a millisecond each.
const CHUNK: u32 = 1 << 15;
const PDH_FMT_NOCAP100: u32 = 0x8000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CpuResult {
    pub threads: u32,
    /// Work per second on one thread (millions of loop rounds).
    pub single: f64,
    /// Work per second on every thread over the first seconds.
    pub burst: f64,
    /// Work per second on every thread, second by second from the start of
    /// the all-thread burst to the end of the minute.
    pub series: Vec<f64>,
    /// "% Processor Performance" each second (100 = rated speed; above 100 is boost).
    pub perf: Vec<Option<f64>>,
    /// How far below rated speed Windows held the processor each second
    /// (100 minus "% Performance Limit"; 0 = not limited).
    pub held: Vec<Option<f64>>,
    /// Seconds of `series` that are the burst.
    pub burst_s: u32,
}

/// The two processor counters, in a query of their own.
struct Counters {
    query: PDH_HQUERY,
    perf: Option<PDH_HCOUNTER>,
    limit: Option<PDH_HCOUNTER>,
}

impl Counters {
    fn open() -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
            return None;
        }
        let add = |path: &str| {
            let w: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
            let mut c = PDH_HCOUNTER::default();
            (unsafe { PdhAddEnglishCounterW(query, PCWSTR(w.as_ptr()), 0, &mut c) } == 0).then_some(c)
        };
        let me = Counters {
            query,
            perf: add(r"\Processor Information(_Total)\% Processor Performance"),
            limit: add(r"\Processor Information(_Total)\% Performance Limit"),
        };
        unsafe { PdhCollectQueryData(query) };
        Some(me)
    }

    fn value(c: Option<PDH_HCOUNTER>) -> Option<f64> {
        let mut v = PDH_FMT_COUNTERVALUE::default();
        let fmt = PDH_FMT(PDH_FMT_DOUBLE.0 | PDH_FMT_NOCAP100);
        let ok = unsafe { PdhGetFormattedCounterValue(c?, fmt, None, &mut v) } == 0 && (v.CStatus == PDH_CSTATUS_VALID_DATA || v.CStatus == PDH_CSTATUS_NEW_DATA);
        if ok {
            Some(unsafe { v.Anonymous.doubleValue })
        } else {
            None
        }
    }

    /// (performance %, held below rated %).
    fn sample(&mut self) -> (Option<f64>, Option<f64>) {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return (None, None);
        }
        (Self::value(self.perf).map(|v| v.max(0.0)), Self::value(self.limit).map(|v| (100.0 - v).clamp(0.0, 100.0)))
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// One worker: integer and floating-point steps that depend on each other,
/// so neither the compiler nor the processor can skip them.
fn spin(seed: u64, stop: &AtomicBool, done: &AtomicU64) {
    let mut x = seed | 1;
    let mut f = 1.0f64 + seed as f64 * 1e-9;
    while !stop.load(Ordering::Relaxed) {
        for _ in 0..CHUNK {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x = x.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(7);
            f = f * 0.999_999_9 + 1e-7;
        }
        black_box((x, f));
        done.fetch_add(u64::from(CHUNK), Ordering::Relaxed);
    }
}

/// Work, "% Processor Performance" and held-below-rated, one entry per second.
type Seconds = (Vec<f64>, Vec<Option<f64>>, Vec<Option<f64>>);

/// Runs `threads` workers for `dur`, sampling every second. Calls `tick`
/// about ten times a second with the share of `dur` done; stops early when it
/// says so (then returns None).
fn phase(
    threads: u32,
    dur: Duration,
    counters: &mut Option<Counters>,
    mut tick: impl FnMut(f32) -> bool,
) -> Option<Seconds> {
    let stop = AtomicBool::new(false);
    let done = AtomicU64::new(0);
    let (mut series, mut perf, mut held) = (Vec::new(), Vec::new(), Vec::new());
    let ok = std::thread::scope(|s| {
        let _stop = StopOnDrop(&stop);
        for i in 0..threads {
            let (stop, done) = (&stop, &done);
            let spawned = std::thread::Builder::new()
                .name("pc-speed-cpu".into())
                .spawn_scoped(s, move || spin(0x2545_F491_4F6C_DD1D ^ (u64::from(i) << 32), stop, done));
            if spawned.is_err() {
                stop.store(true, Ordering::Relaxed);
                return false;
            }
        }
        let start = Instant::now();
        let (mut last_t, mut last_n) = (start, 0u64);
        let mut ok = true;
        while start.elapsed() < dur {
            std::thread::sleep(Duration::from_millis(100));
            if !tick(start.elapsed().as_secs_f32() / dur.as_secs_f32()) {
                ok = false;
                break;
            }
            if last_t.elapsed() >= Duration::from_secs(1) {
                let (now, n) = (Instant::now(), done.load(Ordering::Relaxed));
                series.push((n - last_n) as f64 / 1e6 / (now - last_t).as_secs_f64());
                let (p, h) = counters.as_mut().map_or((None, None), |c| c.sample());
                perf.push(p);
                held.push(h);
                (last_t, last_n) = (now, n);
            }
        }
        stop.store(true, Ordering::Relaxed);
        ok
    });
    ok.then_some((series, perf, held))
}

fn mean(v: &[f64]) -> f64 {
    if v.is_empty() {
        0.0
    } else {
        v.iter().sum::<f64>() / v.len() as f64
    }
}

/// Burst: the all-thread seconds after the first (threads still starting).
pub fn burst_of(series: &[f64], burst_s: u32) -> f64 {
    let end = (burst_s as usize).min(series.len());
    let from = usize::from(end > 1);
    mean(&series[from..end])
}

/// The whole processor part. None when `ctl` said stop.
pub fn measure(t: &Times, ctl: &mut Ctl) -> Option<CpuResult> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
    let mut counters = Counters::open();

    let (one, _, _) = phase(1, t.cpu_single, &mut counters, |p| ctl.go(p * 0.08, "One core"))?;
    let single = mean(one.get(1..).filter(|s| !s.is_empty()).unwrap_or(&one));

    let total = t.cpu_all + t.cpu_sustained;
    let burst_part = t.cpu_all.as_secs_f32() / total.as_secs_f32();
    let (series, perf, held) = phase(threads, total, &mut counters, |p| {
        let label = if p < burst_part { "All cores" } else { "All cores for a full minute" };
        ctl.go(0.08 + 0.92 * p, label)
    })?;
    let burst_s = t.cpu_all.as_secs().max(1) as u32;
    Some(CpuResult { threads, single, burst: burst_of(&series, burst_s), series, perf, held, burst_s })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burst_skips_the_first_second() {
        assert_eq!(burst_of(&[10.0, 100.0, 100.0, 100.0, 100.0, 50.0], 5), 100.0);
        assert_eq!(burst_of(&[80.0], 5), 80.0);
        assert_eq!(burst_of(&[], 5), 0.0);
    }

    #[test]
    fn a_short_phase_counts_work_and_stops_on_request() {
        let mut none = None;
        let (s, p, h) = phase(2, Duration::from_millis(1300), &mut none, |_| true).unwrap();
        assert_eq!(s.len(), 1);
        assert!(s[0] > 0.0);
        assert_eq!((p.len(), h.len()), (1, 1));
        let mut calls = 0;
        assert!(phase(2, Duration::from_secs(5), &mut none, |_| {
            calls += 1;
            calls < 3
        })
        .is_none());
    }

    #[test]
    fn a_panic_in_tick_still_ends_the_workers() {
        let mut none = None;
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| phase(2, Duration::from_secs(5), &mut none, |_| panic!("invented"))));
        assert!(r.is_err(), "the panic comes back instead of hanging on the workers");
    }
}
