//! Drives: FX's own temp file, never game files.
//!
//! The file (`FILE_NAME`) is opened unbuffered and write-through with
//! delete-on-close, and nobody else may open it while it exists: Windows
//! removes it when FX closes it, stops, crashes or is killed. Only a power
//! cut can leave it, so each check first sweeps that exact name from the
//! places it uses. Where: FX's own folder in `%LOCALAPPDATA%` on the drive
//! that holds it (Windows' drive root needs admin), the drive root on other
//! drives that hold games in the library.
//!
//! Phases: one sequential write of the whole file (never repeated: the page
//! promises 1 GB per drive), then sequential and 4K random reads of what was
//! written, about 5 s each, all at queue depth 1 with sector-aligned buffers.

use std::alloc::{alloc, dealloc, Layout};
use std::collections::BTreeSet;
use std::fs::{File, OpenOptions};
use std::io::ErrorKind;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{Ctl, Skipped, Times};

pub const FILE_NAME: &str = "fx-speed-check.tmp";
/// Sequential reads and writes.
const BLOCK: usize = 4 << 20;
/// Random reads.
const SMALL: usize = 4096;
/// Buffers and offsets line up to this; a multiple of every common sector size.
const ALIGN: usize = 4096;
const MIN_FREE: u64 = 10 << 30;
/// Always read at least this much back, even from a drive that wrote slowly.
const MIN_WRITTEN: u64 = 64 << 20;

/// What kind of drive Windows says it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Class {
    Nvme,
    SataSsd,
    Hdd,
    /// A USB drive: numbers only, no floor.
    Usb,
    /// RAID, Storage Spaces, a virtual disk or one Windows won't describe: numbers only.
    Unknown,
}

/// A drive to test.
#[derive(Debug, Clone)]
pub struct Target {
    pub drive: String,
    pub class: Class,
    /// FX's temp file on this drive.
    pub file: PathBuf,
}

#[cfg(test)]
impl Target {
    pub fn test(drive: &str, class: Class) -> Self {
        Target { drive: drive.into(), class, file: PathBuf::from(format!(r"{drive}\{FILE_NAME}")) }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskResult {
    pub drive: String,
    pub class: Class,
    /// MB/s (10^6 bytes).
    pub write_mbs: f64,
    pub read_mbs: f64,
    pub random_mbs: f64,
    /// MB written; less than the plan when a slow drive hit the time cap.
    pub written_mb: f64,
}

/// A rough guess of the write phase's length, for the time shown before start.
pub fn write_guess_s(class: Class, t: &Times) -> u64 {
    let mbs = match class {
        Class::Nvme => 1000.0,
        Class::SataSsd => 300.0,
        _ => 100.0,
    };
    ((t.file_bytes as f64 / 1e6 / mbs).ceil() as u64).min(t.write_cap.as_secs().max(1))
}

// ---------- the file ----------

/// A heap buffer aligned for unbuffered I/O.
struct Aligned {
    ptr: *mut u8,
    layout: Layout,
}

impl Aligned {
    fn new(len: usize) -> Option<Self> {
        let layout = Layout::from_size_align(len, ALIGN).ok()?;
        let ptr = unsafe { alloc(layout) };
        (!ptr.is_null()).then_some(Aligned { ptr, layout })
    }
    fn bytes(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.layout.size()) }
    }
}

impl Drop for Aligned {
    fn drop(&mut self) {
        unsafe { dealloc(self.ptr, self.layout) };
    }
}

/// Creates FX's temp file: unbuffered, write-through, deleted when closed,
/// and closed to every other program while open. Fails if it already exists.
fn create(path: &Path) -> std::io::Result<File> {
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_NO_BUFFERING, FILE_FLAG_WRITE_THROUGH};
    const DELETE: u32 = 0x0001_0000;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    // `write(true)` only satisfies std's check for `create_new`; `access_mode` sets the real access.
    OpenOptions::new()
        .read(true)
        .write(true)
        .access_mode(GENERIC_READ | GENERIC_WRITE | DELETE)
        .create_new(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_NO_BUFFERING.0 | FILE_FLAG_WRITE_THROUGH.0 | FILE_FLAG_DELETE_ON_CLOSE.0)
        .open(path)
}

/// Removes a leftover of FX's own file (only after a power cut). Never
/// follows a link: a link with that name is removed, not what it points to.
pub fn sweep(path: &Path) {
    if path.file_name().and_then(|n| n.to_str()) != Some(FILE_NAME) {
        return;
    }
    if let Ok(m) = std::fs::symlink_metadata(path) {
        if m.is_file() || m.file_type().is_symlink() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Fills `b` with bytes no drive can compress or skip.
fn fill(b: &mut [u8], mut x: u64) {
    for c in b.as_chunks_mut::<8>().0 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *c = x.to_le_bytes();
    }
}

fn mbs(bytes: u64, d: Duration) -> f64 {
    bytes as f64 / 1e6 / d.as_secs_f64().max(1e-6)
}

fn plain_error(e: &std::io::Error) -> String {
    match e.kind() {
        ErrorKind::PermissionDenied => "Windows wouldn't let FX write its test file there without admin rights.".into(),
        ErrorKind::StorageFull => "The drive ran out of room for the test file.".into(),
        _ => "The drive refused FX's test file partway through.".into(),
    }
}

/// Tests one drive. Ok(None) when `ctl` said stop; Err with a plain reason
/// when the drive couldn't be tested (it goes in the skipped list). The file
/// is gone when this returns, whatever happened.
pub fn run(t: &Target, times: &Times, ctl: &mut Ctl) -> Result<Option<DiskResult>, String> {
    sweep(&t.file);
    let size = (times.file_bytes / BLOCK as u64).max(1) * BLOCK as u64;
    let mut big = Aligned::new(BLOCK).ok_or("Not enough free memory for the test.")?;
    let mut small = Aligned::new(SMALL).ok_or("Not enough free memory for the test.")?;
    fill(big.bytes(), 0x9E37_79B9_7F4A_7C15 ^ size);
    let f = create(&t.file).map_err(|e| plain_error(&e))?;

    // Write once, front to back.
    let start = Instant::now();
    let mut written = 0u64;
    while written < size {
        if !ctl.go(0.4 * written as f32 / size as f32, "Writing FX's test file") {
            return Ok(None);
        }
        // A new first word per block, so no two blocks are the same.
        big.bytes()[..8].copy_from_slice(&written.to_le_bytes());
        write_all_at(&f, big.bytes(), written).map_err(|e| plain_error(&e))?;
        written += BLOCK as u64;
        if start.elapsed() >= times.write_cap && written >= MIN_WRITTEN {
            break;
        }
    }
    let write_mbs = mbs(written, start.elapsed());

    // Sequential reads, wrapping round what was written.
    let start = Instant::now();
    let (mut pos, mut read) = (0u64, 0u64);
    while start.elapsed() < times.disk_phase {
        let p = start.elapsed().as_secs_f32() / times.disk_phase.as_secs_f32();
        if !ctl.go(0.4 + 0.3 * p, "Reading it back") {
            return Ok(None);
        }
        read_all_at(&f, big.bytes(), pos).map_err(|e| plain_error(&e))?;
        read += BLOCK as u64;
        pos = (pos + BLOCK as u64) % written;
    }
    let read_mbs = mbs(read, start.elapsed());

    // 4K reads at random places.
    let pages = written / SMALL as u64;
    let mut x = 0x2545_F491_4F6C_DD1Du64 ^ written;
    let start = Instant::now();
    let mut read = 0u64;
    while start.elapsed() < times.disk_phase {
        let p = start.elapsed().as_secs_f32() / times.disk_phase.as_secs_f32();
        if !ctl.go(0.7 + 0.3 * p, "Reading small pieces at random") {
            return Ok(None);
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        read_all_at(&f, small.bytes(), (x % pages) * SMALL as u64).map_err(|e| plain_error(&e))?;
        read += SMALL as u64;
    }
    let random_mbs = mbs(read, start.elapsed());
    drop(f); // deletes the file

    Ok(Some(DiskResult { drive: t.drive.clone(), class: t.class, write_mbs, read_mbs, random_mbs, written_mb: written as f64 / 1e6 }))
}

fn write_all_at(f: &File, b: &[u8], at: u64) -> std::io::Result<()> {
    let mut done = 0;
    while done < b.len() {
        match f.seek_write(&b[done..], at + done as u64)? {
            0 => return Err(ErrorKind::WriteZero.into()),
            n => done += n,
        }
    }
    Ok(())
}

fn read_all_at(f: &File, b: &mut [u8], at: u64) -> std::io::Result<()> {
    let mut done = 0;
    while done < b.len() {
        match f.seek_read(&mut b[done..], at + done as u64)? {
            0 => return Err(ErrorKind::UnexpectedEof.into()),
            n => done += n,
        }
    }
    Ok(())
}

// ---------- which drives ----------

/// The drive letter a path starts with, upper case.
fn letter(p: &str) -> Option<char> {
    let mut c = p.chars();
    let l = c.next().filter(|c| c.is_ascii_alphabetic())?;
    (c.next() == Some(':')).then(|| l.to_ascii_uppercase())
}

/// A game installed right at the top of a drive (`D:\`).
fn is_root(dir: &str) -> bool {
    let d = dir.trim_end_matches(['\\', '/']);
    d.len() <= 2 && letter(d).is_some()
}

/// Library facts the plan needs: drives with games, and drives with a game
/// installed right at their top.
#[derive(Debug, Default)]
pub struct Library {
    pub game_drives: BTreeSet<char>,
    pub root_games: BTreeSet<char>,
}

impl Library {
    pub fn from_dirs<'a>(dirs: impl IntoIterator<Item = &'a str>) -> Self {
        let mut l = Library::default();
        for d in dirs {
            if let Some(c) = letter(d) {
                l.game_drives.insert(c);
                if is_root(d) {
                    l.root_games.insert(c);
                }
            }
        }
        l
    }
}

/// Why a drive is left alone, before trying to write to it.
fn skip_reason(drive: &str, total: u64, free: u64, root_game: bool, own_folder: bool) -> Option<String> {
    if free < MIN_FREE || free.saturating_mul(10) < total {
        let gb = free / (1 << 30);
        return Some(format!("{drive} has only {gb} GB free. The check needs at least 10 GB and 10% free, so it leaves this drive alone."));
    }
    if root_game && !own_folder {
        return Some(format!("A game is installed right at the top of {drive}, so FX doesn't put its test file there."));
    }
    None
}

/// The drives to test: the one holding FX's local folder (`local`) and every
/// fixed drive holding a library game, each with a reason when skipped.
/// With `probe` (only when the check starts) it also sweeps a leftover and
/// tries to create (and at once remove) the test file on each, so a drive
/// that needs admin is skipped; without it nothing is written.
pub fn plan(local: &Path, lib: &Library, probe: bool) -> (Vec<Target>, Vec<Skipped>) {
    let own = local.to_str().and_then(letter);
    let mut want: BTreeSet<char> = lib.game_drives.clone();
    want.extend(own);
    let fixed = crate::procs::fixed_drives();
    let (mut go, mut skipped) = (Vec::new(), Vec::new());
    for c in want {
        let drive = format!("{c}:");
        let Some((_, total, free)) = fixed.iter().find(|d| d.0.eq_ignore_ascii_case(&drive)) else {
            skipped.push(Skipped { why: format!("{drive} isn't a fixed drive in this PC (it may be removable or on the network), so it's left alone."), drive });
            continue;
        };
        let own_folder = own == Some(c);
        if let Some(why) = skip_reason(&drive, *total, *free, lib.root_games.contains(&c), own_folder) {
            skipped.push(Skipped { drive, why });
            continue;
        }
        let file = if own_folder { local.join(FILE_NAME) } else { PathBuf::from(format!(r"{drive}\{FILE_NAME}")) };
        if !probe {
            go.push(Target { class: class_of(c), drive, file });
            continue;
        }
        if own_folder {
            let _ = std::fs::create_dir_all(local);
        }
        sweep(&file);
        match create(&file) {
            Ok(f) => drop(f), // gone again at once
            Err(e) if e.kind() == ErrorKind::PermissionDenied => {
                skipped.push(Skipped { why: format!("Windows doesn't let FX write to {drive} without admin rights, so it's left alone."), drive });
                continue;
            }
            Err(_) => {
                skipped.push(Skipped { why: format!("FX couldn't create its test file on {drive}, so it's left alone."), drive });
                continue;
            }
        }
        go.push(Target { class: class_of(c), drive, file });
    }
    (go, skipped)
}

/// What Windows says the drive is, from the volume (no admin needed).
pub(super) fn class_of(letter: char) -> Class {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows::Win32::System::Ioctl::*;
    use windows::Win32::System::IO::DeviceIoControl;

    let path: Vec<u16> = format!(r"\\.\{letter}:").encode_utf16().chain(Some(0)).collect();
    // Access 0: asks only for the drive's description, never for its data.
    let Ok(h) = (unsafe { CreateFileW(PCWSTR(path.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }) else {
        return Class::Unknown;
    };
    let query = |id: STORAGE_PROPERTY_ID, out: &mut [u8]| -> bool {
        let q = STORAGE_PROPERTY_QUERY { PropertyId: id, QueryType: PropertyStandardQuery, AdditionalParameters: [0] };
        let mut n = 0u32;
        unsafe {
            DeviceIoControl(
                h,
                IOCTL_STORAGE_QUERY_PROPERTY,
                Some(&q as *const _ as *const _),
                std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                Some(out.as_mut_ptr() as *mut _),
                out.len() as u32,
                Some(&mut n),
                None,
            )
        }
        .is_ok()
    };
    let mut dev = [0u8; 1024];
    let bus = query(StorageDeviceProperty, &mut dev).then(|| unsafe { std::ptr::read_unaligned(dev.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR).BusType });
    let mut seek = [0u8; std::mem::size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>()];
    let spins = query(StorageDeviceSeekPenaltyProperty, &mut seek).then(|| unsafe { std::ptr::read_unaligned(seek.as_ptr() as *const DEVICE_SEEK_PENALTY_DESCRIPTOR).IncursSeekPenalty });
    unsafe {
        let _ = CloseHandle(h);
    }
    classify(bus.map(|b| b.0), spins)
}

/// From the bus type (`STORAGE_BUS_TYPE`) and seek penalty.
fn classify(bus: Option<i32>, spins: Option<bool>) -> Class {
    const ATA: i32 = 3;
    const USB: i32 = 7;
    const SATA: i32 = 11;
    const NVME: i32 = 17;
    match (bus, spins) {
        (Some(NVME), _) => Class::Nvme,
        (Some(USB), _) => Class::Usb,
        (Some(ATA | SATA), Some(false)) => Class::SataSsd,
        (Some(ATA | SATA), Some(true)) => Class::Hdd,
        _ => Class::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_drives_and_root_games() {
        let l = Library::from_dirs([r"D:\Games\Ember Road", r"e:\", "relative", r"D:\"]);
        assert_eq!(l.game_drives.iter().collect::<String>(), "DE");
        assert_eq!(l.root_games.iter().collect::<String>(), "DE");
    }

    #[test]
    fn skip_rules() {
        const G: u64 = 1 << 30;
        assert!(skip_reason("D:", 1000 * G, 9 * G, false, false).unwrap().contains("10 GB"));
        assert!(skip_reason("D:", 1000 * G, 90 * G, false, false).is_some(), "under 10% free");
        assert!(skip_reason("D:", 1000 * G, 200 * G, false, false).is_none());
        assert!(skip_reason("D:", 1000 * G, 200 * G, true, false).unwrap().contains("top of D:"));
        assert!(skip_reason("C:", 1000 * G, 200 * G, true, true).is_none(), "FX's own folder isn't the drive root");
    }

    #[test]
    fn drive_classes() {
        assert_eq!(classify(Some(17), None), Class::Nvme);
        assert_eq!(classify(Some(11), Some(false)), Class::SataSsd);
        assert_eq!(classify(Some(11), Some(true)), Class::Hdd);
        assert_eq!(classify(Some(11), None), Class::Unknown);
        assert_eq!(classify(Some(7), Some(false)), Class::Usb);
        assert_eq!(classify(Some(8), Some(false)), Class::Unknown, "RAID gets numbers only");
        assert_eq!(classify(None, None), Class::Unknown);
    }

    #[test]
    fn sweep_only_touches_fx_file_name() {
        let dir = std::env::temp_dir().join(format!("fx-pcspeed-sweep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let other = dir.join("keep.tmp");
        std::fs::write(&other, b"x").unwrap();
        sweep(&other);
        assert!(other.exists(), "another name is never removed");
        let ours = dir.join(FILE_NAME);
        std::fs::write(&ours, b"x").unwrap();
        sweep(&ours);
        assert!(!ours.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn write_guess_is_capped() {
        assert_eq!(write_guess_s(Class::Nvme, &Times::FULL), 2);
        assert_eq!(write_guess_s(Class::Hdd, &Times::FULL), 11);
        let slow = Times { file_bytes: 100 << 30, ..Times::FULL };
        assert_eq!(write_guess_s(Class::Hdd, &slow), 15);
    }
}
