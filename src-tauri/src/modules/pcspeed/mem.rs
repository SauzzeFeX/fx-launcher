//! Memory: a 2–3 s multi-threaded copy, compared with what the sticks should
//! carry: channels × speed (MT/s) × 8 bytes per transfer. The sticks, their
//! speed, type and part numbers come from the firmware's SMBIOS table
//! (`GetSystemFirmwareTable`, no admin), not from the PowerShell probe.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{Ctl, StopOnDrop};

/// The copy's buffers, all threads together (half source, half destination):
/// well past any processor cache.
const TOTAL: usize = 512 << 20;
/// Bytes copied between counter updates, per thread.
const PIECE: usize = 1 << 20;

/// What kind of memory, from SMBIOS type 17.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Ddr3,
    Ddr4,
    Ddr5,
    /// Soldered laptop memory (LPDDR): its channels can't be told from the table.
    Lpddr,
    Other,
}

/// One populated memory slot.
#[derive(Debug, Clone, PartialEq)]
pub struct Stick {
    pub kind: Kind,
    /// Rated speed in MT/s, 0 when unknown.
    pub speed: u32,
    /// Speed it runs at now, 0 when unknown.
    pub configured: u32,
    pub part: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MemResult {
    /// Measured traffic (bytes read plus bytes written), GB/s (10^9).
    pub gbs: f64,
    pub sticks: u32,
    /// The speed the sticks run at now, MT/s; 0 when unknown.
    pub mts: u32,
    pub kind: Option<Kind>,
    /// Channels the sticks should fill: 1 for one stick, 2 for more (most PCs have two).
    pub channels: u32,
    /// channels × MT/s × 8 bytes, GB/s; 0 when the speed is unknown.
    pub expected_gbs: f64,
    /// Rated speed from a part number, when one parses (health.rs already
    /// compares it with the speed it runs at).
    pub rated: Option<u32>,
    pub threads: u32,
}

/// Memory type byte (SMBIOS 3.x, type 17 offset 0x12).
fn kind_of(b: u8) -> Kind {
    match b {
        0x18 => Kind::Ddr3,
        0x1A => Kind::Ddr4,
        0x22 => Kind::Ddr5,
        0x1B..=0x1E | 0x23 => Kind::Lpddr,
        _ => Kind::Other,
    }
}

/// The n-th (1-based) string after a structure's formatted part.
fn string_at(strings: &[u8], n: u8) -> String {
    if n == 0 {
        return String::new();
    }
    strings.split(|&c| c == 0).nth(n as usize - 1).map(|s| String::from_utf8_lossy(s).trim().to_string()).unwrap_or_default()
}

/// The populated memory slots in an SMBIOS structure table (the bytes after
/// the 8-byte `RawSMBIOSData` header).
pub fn parse_sticks(table: &[u8]) -> Vec<Stick> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 4 <= table.len() {
        let (ty, len) = (table[i], table[i + 1] as usize);
        if len < 4 || i + len > table.len() {
            break;
        }
        // Strings run to a double zero.
        let mut end = i + len;
        while end + 1 < table.len() && !(table[end] == 0 && table[end + 1] == 0) {
            end += 1;
        }
        let s = &table[i..i + len];
        let strings = &table[i + len..end.min(table.len())];
        let u16_at = |o: usize| s.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let u32_at = |o: usize| s.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if ty == 17 && len >= 0x1B {
            let size = u16_at(0x0C).unwrap_or(0);
            let populated = match size {
                0 | 0xFFFF => false,
                0x7FFF => u32_at(0x1C).unwrap_or(0) > 0,
                _ => true,
            };
            if populated {
                // 0xFFFF means "see the 32-bit field" (SMBIOS 3.3).
                let speed = match u16_at(0x15) {
                    Some(0xFFFF) => u32_at(0x54).unwrap_or(0),
                    v => u32::from(v.unwrap_or(0)),
                };
                let configured = match u16_at(0x20) {
                    Some(0xFFFF) => u32_at(0x58).unwrap_or(0),
                    v => u32::from(v.unwrap_or(0)),
                };
                out.push(Stick { kind: kind_of(s[0x12]), speed, configured, part: string_at(strings, s[0x1A]) });
            }
        }
        if ty == 127 {
            break;
        }
        i = end + 2;
    }
    out
}

/// The sticks in this PC, from the firmware.
pub fn sticks() -> Vec<Stick> {
    use windows::Win32::System::SystemInformation::{GetSystemFirmwareTable, FIRMWARE_TABLE_PROVIDER};
    let rsmb = FIRMWARE_TABLE_PROVIDER(u32::from_be_bytes(*b"RSMB"));
    let n = unsafe { GetSystemFirmwareTable(rsmb, 0, None) } as usize;
    if n <= 8 {
        return Vec::new();
    }
    let mut buf = vec![0u8; n];
    let got = unsafe { GetSystemFirmwareTable(rsmb, 0, Some(&mut buf)) } as usize;
    if got <= 8 || got > n {
        return Vec::new();
    }
    let len = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]) as usize;
    parse_sticks(&buf[8..(8 + len).min(got)])
}

/// What the sticks should carry. `mts` is the speed they run at now.
pub fn expected(sticks: &[Stick]) -> (u32, u32, f64) {
    let mts = sticks.iter().map(|s| if s.configured > 0 { s.configured } else { s.speed }).filter(|v| *v > 0).min().unwrap_or(0);
    let channels = if sticks.len() <= 1 { 1 } else { 2 };
    (mts, channels, f64::from(channels) * f64::from(mts) * 8.0 / 1000.0)
}

const NO_MEMORY: &str = "Not enough free memory to test without slowing the PC. Close some programs and try again.";
const NO_THREADS: &str = "Windows didn't let FX start the memory test this time. Try again in a minute.";

/// Copies between per-thread buffers for `dur`; GB/s of traffic (read plus
/// write). Ok(None) when `ctl` said stop; Err with a plain reason when the
/// memory or the threads couldn't be had.
fn copy_speed(threads: usize, total: usize, dur: Duration, ctl: &mut Ctl) -> Result<Option<f64>, &'static str> {
    let half = (total / 2 / threads).max(PIECE) / PIECE * PIECE;
    // Source full of non-zero data, destination written once: pages that were
    // never touched would give nonsense numbers.
    let mut bufs: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    for i in 0..threads {
        let mut src = Vec::new();
        let mut dst = Vec::new();
        if src.try_reserve_exact(half).is_err() || dst.try_reserve_exact(half).is_err() {
            return Err(NO_MEMORY);
        }
        src.resize(half, (i as u8) | 0x5A);
        dst.resize(half, 0xA5);
        bufs.push((src, dst));
    }
    let stop = AtomicBool::new(false);
    let done = AtomicU64::new(0);
    // Workers wait for `go` so they all start together; `stop` releases them too.
    let go = AtomicBool::new(false);
    let (mut stopped, mut no_threads) = (false, false);
    let mut took = Duration::ZERO;
    std::thread::scope(|s| {
        let _stop = StopOnDrop(&stop);
        for (src, dst) in bufs.iter_mut() {
            let (stop, done, go) = (&stop, &done, &go);
            let spawned = std::thread::Builder::new().name("pc-speed-mem".into()).spawn_scoped(s, move || {
                while !go.load(Ordering::Acquire) {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::yield_now();
                }
                let mut at = 0;
                while !stop.load(Ordering::Relaxed) {
                    dst[at..at + PIECE].copy_from_slice(&src[at..at + PIECE]);
                    done.fetch_add(PIECE as u64, Ordering::Relaxed);
                    at = (at + PIECE) % src.len();
                }
            });
            if spawned.is_err() {
                no_threads = true;
                return;
            }
        }
        go.store(true, Ordering::Release);
        let start = Instant::now();
        while start.elapsed() < dur {
            std::thread::sleep(Duration::from_millis(50));
            if !ctl.go(start.elapsed().as_secs_f32() / dur.as_secs_f32(), "Copying memory") {
                stopped = true;
                break;
            }
        }
        took = start.elapsed();
        stop.store(true, Ordering::Relaxed);
    });
    if no_threads {
        return Err(NO_THREADS);
    }
    Ok((!stopped).then(|| 2.0 * done.load(Ordering::Relaxed) as f64 / 1e9 / took.as_secs_f64()))
}

/// The memory part. Ok(None) when `ctl` said stop; Err with a plain reason
/// when it was skipped.
pub fn measure(dur: Duration, ctl: &mut Ctl) -> Result<Option<MemResult>, String> {
    let avail = crate::procs::memory().map_or(0, |m| m.1) as usize;
    // Never take more than a quarter of what's free.
    let total = TOTAL.min(avail / 4);
    if total < (128 << 20) {
        return Err(NO_MEMORY.into());
    }
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 8);
    let sticks = sticks();
    let (mts, channels, expected_gbs) = expected(&sticks);
    let Some(gbs) = copy_speed(threads, total, dur, ctl)? else {
        return Ok(None);
    };
    let kind = sticks.first().map(|s| s.kind);
    let rated = sticks.iter().filter_map(|s| crate::modules::health::rated_ram_speed(&s.part)).min();
    Ok(Some(MemResult { gbs, sticks: sticks.len() as u32, mts, kind, channels, expected_gbs, rated, threads: threads as u32 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_while_copying_still_ends_the_workers() {
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let boom = || -> Option<&'static str> { panic!("invented") };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| copy_speed(2, 4 * PIECE, Duration::from_secs(5), &mut Ctl::test(&cancel, &boom))));
        assert!(r.is_err(), "the panic comes back instead of hanging on the workers");
    }

    /// An invented type 17 structure (SMBIOS 3.2 layout, 0x28 bytes).
    fn stick(size_mb: u16, kind: u8, speed: u16, configured: u16, part: &str) -> Vec<u8> {
        let mut s = vec![0u8; 0x28];
        s[0] = 17;
        s[1] = 0x28;
        s[0x0C..0x0E].copy_from_slice(&size_mb.to_le_bytes());
        s[0x10] = 1; // device locator
        s[0x12] = kind;
        s[0x15..0x17].copy_from_slice(&speed.to_le_bytes());
        s[0x1A] = if part.is_empty() { 0 } else { 2 }; // part number
        s[0x20..0x22].copy_from_slice(&configured.to_le_bytes());
        s.extend_from_slice(b"SLOT-X\0");
        if !part.is_empty() {
            s.extend_from_slice(part.as_bytes());
            s.push(0);
        }
        s.push(0);
        s
    }

    #[test]
    fn parses_populated_sticks_only() {
        let mut t = vec![0u8, 4, 0, 0, 0, 0]; // a type 0 structure with no strings
        t.extend(stick(16384, 0x1A, 3600, 2133, "INVENTED-3600C18 "));
        t.extend(stick(0, 0x1A, 0, 0, "")); // empty slot
        t.extend(stick(16384, 0x1A, 3600, 2133, "INVENTED-3600C18"));
        t.extend([127, 4, 0, 0, 0, 0]);
        let s = parse_sticks(&t);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0], Stick { kind: Kind::Ddr4, speed: 3600, configured: 2133, part: "INVENTED-3600C18".into() });
    }

    #[test]
    fn truncated_tables_dont_panic() {
        let t = stick(8192, 0x22, 4800, 4800, "X");
        for n in 0..t.len() {
            let _ = parse_sticks(&t[..n]);
        }
        assert_eq!(parse_sticks(&t)[0].kind, Kind::Ddr5);
    }

    #[test]
    fn expected_bandwidth() {
        let s = |c| Stick { kind: Kind::Ddr4, speed: 3200, configured: c, part: String::new() };
        assert_eq!(expected(&[s(3200)]), (3200, 1, 25.6));
        let (mts, ch, gbs) = expected(&[s(3200), s(3000)]);
        assert_eq!((mts, ch), (3000, 2));
        assert!((gbs - 48.0).abs() < 1e-9);
        assert_eq!(expected(&[]), (0, 1, 0.0));
        assert_eq!(kind_of(0x23), Kind::Lpddr);
    }
}
