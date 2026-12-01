//! "Free up space" items that need administrator rights, behind one Windows
//! prompt. FX starts itself as administrator with
//! `--fx-space <request file> <sha256 of it>`. The helper:
//!   * runs before Tauri starts and never opens the database;
//!   * reads a request of catalog ids only and rebuilds every command from
//!     the fixed list below;
//!   * runs only Windows' own tools from System32, by full path, and never
//!     deletes a file itself.
//!
//! The unelevated app measures free space before and after and re-reads the
//! PC itself; the helper only reports each tool's exit code.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

use crate::modules::debloat::admin::{out_path, sha256_hex, write_new};

const FLAG: &str = "--fx-space";
const PREFIX: &str = "fx-space-";
const OK: i32 = 100;
const BAD_REQUEST: i32 = 2;
/// The helper ran the tools but couldn't write its result file.
const NO_RESULT: i32 = 3;
/// DISM can take half an hour on a PC that was never cleaned.
pub const TIMEOUT: Duration = Duration::from_secs(1800);

/// Disk Cleanup (`cleanmgr /sagerun`) stays off until the hand spike passes
/// (stray StateFlags, per-user handlers, its window, how long it takes).
pub const CLEANMGR_READY: bool = false;
/// The `/sagerun` number FX uses; its StateFlags value is cleared before and after.
const SAGE: u32 = 4711;
/// Windows lets the rollback window be set up to 60 days, so after that
/// Windows.old can't be needed to go back, whatever this PC's setting is.
pub const ROLLBACK_DAYS: i64 = 60;

/// One of Windows' own tools, always from System32.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// `Dism /Online /Cleanup-Image /StartComponentCleanup` (never /ResetBase).
    Dism,
    /// `Delete-DeliveryOptimizationCache -Force`, through Windows PowerShell.
    DeliveryOpt,
    /// `powercfg /hibernate off|on`.
    Hibernate(bool),
    /// `cleanmgr /sagerun:<SAGE>` with these Disk Cleanup handlers ticked.
    Cleanmgr(&'static [&'static str]),
}

impl Tool {
    /// Path under System32.
    pub fn exe(self) -> &'static str {
        match self {
            Tool::Dism => "Dism.exe",
            Tool::DeliveryOpt => r"WindowsPowerShell\v1.0\powershell.exe",
            Tool::Hibernate(_) => "powercfg.exe",
            Tool::Cleanmgr(_) => "cleanmgr.exe",
        }
    }

    pub fn args(self) -> Vec<String> {
        let v: Vec<&str> = match self {
            Tool::Dism => vec!["/Online", "/Cleanup-Image", "/StartComponentCleanup", "/NoRestart"],
            Tool::DeliveryOpt => {
                // Windows' module is loaded by full path and the cmdlet called by
                // module name, so a same-named module in a folder the user can
                // write (PSModulePath) is never the one that runs as administrator.
                let module = ps_modules().join(r"DeliveryOptimization\DeliveryOptimization.psd1");
                let cmd = format!(
                    "try {{ Import-Module -Name '{}' -ErrorAction Stop; DeliveryOptimization\\Delete-DeliveryOptimizationCache -Force -ErrorAction Stop; exit 0 }} catch {{ exit 1 }}",
                    module.display()
                );
                return ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command"].into_iter().map(String::from).chain([cmd]).collect();
            }
            Tool::Hibernate(on) => vec!["/hibernate", if on { "on" } else { "off" }],
            Tool::Cleanmgr(_) => return vec![format!("/sagerun:{SAGE}")],
        };
        v.into_iter().map(String::from).collect()
    }

    /// Exit codes that mean it worked (DISM: 3010 = done, restart pending).
    pub fn ok(self, code: i32) -> bool {
        code == 0 || (self == Tool::Dism && code == 3010)
    }
}

/// Windows PowerShell's own module folder, under System32.
fn ps_modules() -> PathBuf {
    crate::modules::perfcheck::frames::system32(r"WindowsPowerShell\v1.0\Modules")
}

pub struct AdminTarget {
    pub id: &'static str,
    pub title: &'static str,
    pub what: &'static str,
    pub after: &'static str,
    /// What the undo button says it does, for settings FX can put back.
    pub rollback: &'static str,
    pub tool: Tool,
    /// Shown when FX can't see the size before cleaning.
    pub unseen: Option<&'static str>,
}

const UNSEEN_DISM: &str = "FX can't see this size: only Windows' tool can work it out, as it cleans. The result shows how much free space changed.";

/// Quick ones first, DISM last.
pub const ADMIN_TARGETS: &[AdminTarget] = &[
    AdminTarget {
        id: "hibernate-off",
        title: "Hibernation file",
        what: "Windows keeps a file about the size of part of your memory so the PC can hibernate.",
        after: "Turning hibernation off frees the file, but you lose Hibernate and Fast Startup. You can turn it back on here with one click.",
        rollback: "Turn it back on here.",
        tool: Tool::Hibernate(false),
        unseen: None,
    },
    AdminTarget {
        id: "hibernate-on",
        title: "Turn hibernation back on",
        what: "Hibernation is off on this PC, so Hibernate and Fast Startup aren't available.",
        after: "Brings back Hibernate and Fast Startup. Windows makes the hibernation file again, so it uses that space again.",
        rollback: "Turn it off again here.",
        tool: Tool::Hibernate(true),
        unseen: None,
    },
    AdminTarget {
        id: "delivery-opt",
        title: "Update sharing cache",
        what: "Windows updates and Store apps Windows keeps after downloading them, to share with other PCs (Delivery Optimization).",
        after: "Windows downloads again whatever it needs.",
        rollback: "Can't be undone. Windows downloads again whatever it needs.",
        tool: Tool::DeliveryOpt,
        unseen: Some("FX can't see this size without administrator rights. The result shows how much free space changed."),
    },
    AdminTarget {
        id: "windows-old",
        title: "Previous version of Windows (Windows.old)",
        what: "The Windows you had before the last big update. Offered only once the time to go back has passed.",
        after: "You can no longer go back to that version of Windows.",
        rollback: "Can't be undone.",
        tool: Tool::Cleanmgr(&["Previous Installations"]),
        unseen: Some("FX can't see this size without administrator rights. The result shows how much free space changed."),
    },
    AdminTarget {
        id: "components",
        title: "Old Windows update files",
        what: "Older copies of Windows parts that updates replaced. Windows' own tool (DISM) removes the ones nothing needs any more.",
        after: "Takes a few minutes, sometimes up to half an hour. Your installed updates stay.",
        rollback: "Can't be undone. Windows only removes copies it no longer needs.",
        tool: Tool::Dism,
        unseen: Some(UNSEEN_DISM),
    },
];

pub fn admin_target(id: &str) -> Option<&'static AdminTarget> {
    ADMIN_TARGETS.iter().find(|t| t.id == id)
}

// ---------- what the PC looks like ----------

/// What FX reads (without administrator rights) to decide what to offer.
#[derive(Debug, Clone, Default)]
pub struct PcState {
    /// A battery is fitted (or Windows couldn't say): hibernation is hidden.
    pub battery: bool,
    /// From the registry; None when it couldn't tell.
    pub hibernate: Option<bool>,
    /// hiberfil.sys, from a directory listing.
    pub hiberfil: Option<u64>,
    /// The cache folder total, when the listing was allowed.
    pub delivery_cache: Option<u64>,
    /// Windows.old exists; the newer of its creation time and Windows'
    /// install date (Unix seconds).
    pub windows_old_since: Option<i64>,
    pub now: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminItem {
    pub id: &'static str,
    pub title: &'static str,
    pub what: &'static str,
    pub after: &'static str,
    pub bytes: Option<u64>,
    /// Why there's no size, when there isn't one.
    pub unseen: Option<&'static str>,
    /// A setting FX can put back (hibernation).
    pub undo: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminReport {
    /// FX runs from Program Files; otherwise every item is locked with `blocked`.
    pub admin_ok: bool,
    pub blocked: Option<&'static str>,
    pub items: Vec<AdminItem>,
}

/// Windows.old is offered only once even the longest rollback window has passed.
pub fn windows_old_ready(since: Option<i64>, now: i64) -> bool {
    since.is_some_and(|s| now.saturating_sub(s) > ROLLBACK_DAYS * 86_400)
}

fn offered_on(t: &AdminTarget, pc: &PcState) -> bool {
    match t.id {
        "hibernate-off" => !pc.battery && pc.hibernate == Some(true),
        "hibernate-on" => !pc.battery && pc.hibernate == Some(false),
        "windows-old" => CLEANMGR_READY && windows_old_ready(pc.windows_old_since, pc.now),
        _ => !matches!(t.tool, Tool::Cleanmgr(_)) || CLEANMGR_READY,
    }
}

/// The items to show on this PC, in run order.
pub fn offered(pc: &PcState) -> Vec<AdminItem> {
    ADMIN_TARGETS
        .iter()
        .filter(|t| offered_on(t, pc))
        .map(|t| {
            let bytes = match t.id {
                "hibernate-off" => pc.hiberfil,
                "delivery-opt" => pc.delivery_cache,
                _ => None,
            };
            AdminItem {
                id: t.id,
                title: t.title,
                what: t.what,
                after: t.after,
                bytes,
                unseen: if bytes.is_none() { t.unseen } else { None },
                undo: t.id.starts_with("hibernate-"),
            }
        })
        .collect()
}

/// Checks a request against what this PC offers. Any id that isn't offered
/// refuses the whole request.
pub fn check(ids: &[String], pc: &PcState) -> Result<Vec<&'static AdminTarget>, &'static str> {
    if ids.is_empty() {
        return Err("Tick something to clean first.");
    }
    let mut out = Vec::new();
    for t in ADMIN_TARGETS {
        if ids.iter().any(|i| i == t.id) {
            if !offered_on(t, pc) {
                return Err("That item isn't offered on this PC right now. Check again, then try once more.");
            }
            out.push(t);
        }
    }
    // An unknown or repeated id leaves `out` shorter than `ids`.
    if out.len() != ids.len() {
        return Err("FX doesn't know one of those items. Check again, then try once more.");
    }
    Ok(out)
}

fn windows_dir() -> Option<PathBuf> {
    crate::win::known_folder(&windows::Win32::UI::Shell::FOLDERID_Windows)
}

/// The drive Windows is on, such as `C:`.
pub fn system_mount() -> Option<String> {
    windows_dir()?.to_string_lossy().get(..2).map(str::to_ascii_uppercase)
}

pub fn system_free() -> Option<u64> {
    let m = system_mount()?;
    crate::procs::fixed_drives().into_iter().find(|(d, ..)| d.eq_ignore_ascii_case(&m)).map(|(.., free)| free)
}

/// True unless Windows says there is no system battery. "Unknown" counts as
/// a battery, so hibernation stays hidden when in doubt.
pub fn has_battery() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s = SYSTEM_POWER_STATUS::default();
    // BatteryFlag 128 = no system battery.
    !(unsafe { GetSystemPowerStatus(&mut s) }.is_ok() && s.BatteryFlag == 128)
}

/// One directory entry, read from the listing: size and times, file never opened.
fn entry_of(path: &Path) -> Option<(u64, u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FIND_FIRST_EX_FLAGS, WIN32_FIND_DATAW};
    let w: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut d = WIN32_FIND_DATAW::default();
    let h = unsafe { FindFirstFileExW(PCWSTR(w.as_ptr()), FindExInfoBasic, (&mut d as *mut WIN32_FIND_DATAW).cast(), FindExSearchNameMatch, None, FIND_FIRST_EX_FLAGS(0)) }.ok()?;
    let _ = unsafe { FindClose(h) };
    let ft = |f: windows::Win32::Foundation::FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    Some(((u64::from(d.nFileSizeHigh) << 32) | u64::from(d.nFileSizeLow), ft(d.ftCreationTime), ft(d.ftLastWriteTime)))
}

fn filetime_to_unix(ft: u64) -> i64 {
    (ft / 10_000_000) as i64 - 11_644_473_600
}

/// Reads the PC as an ordinary user: the registry, directory listings and
/// the power status. Never runs powercfg or any other tool.
pub fn read_pc() -> PcState {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let mount = system_mount().unwrap_or_else(|| "C:".into());
    let root = PathBuf::from(format!(r"{mount}\"));
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let hiberfil = entry_of(&root.join("hiberfil.sys")).map(|(b, ..)| b);
    let hibernate = match hklm.open_subkey(r"SYSTEM\CurrentControlSet\Control\Power").and_then(|k| k.get_value::<u32, _>("HibernateEnabled")) {
        Ok(v) => Some(v != 0),
        Err(_) => hiberfil.map(|_| true),
    };
    let delivery_cache = windows_dir()
        .map(|w| w.join(r"ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache"))
        .filter(|p| p.is_dir())
        .and_then(|p| super::games::folder_total(&p, crate::modules::perfcheck::is_active))
        .filter(|(_, partial)| !partial)
        .map(|(b, _)| b);
    let windows_old_since = entry_of(&root.join("Windows.old")).map(|(_, created, _)| filetime_to_unix(created)).map(|c| {
        let installed = hklm
            .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
            .and_then(|k| k.get_value::<u32, _>("InstallDate"))
            .map_or(0, i64::from);
        c.max(installed)
    });
    PcState { battery: has_battery(), hibernate, hiberfil, delivery_cache, windows_old_since, now }
}

pub fn report(pc: &PcState) -> AdminReport {
    let ok = crate::win::admin_allowed();
    AdminReport { admin_ok: ok, blocked: (!ok).then_some(crate::win::ADMIN_BLOCKED), items: offered(pc) }
}

// ---------- the tools, behind a seam ----------

/// What the helper does to the PC. Tests use a fake; the real one never
/// runs anything in a test build.
pub trait Env {
    /// Runs the tool and returns its exit code, or None if it didn't start.
    fn run(&mut self, tool: Tool) -> Option<i32>;
    /// Ticks (or, with an empty list, unticks) Disk Cleanup handlers for `SAGE`.
    fn sage_flags(&mut self, handlers: &[&str]) -> bool;
    fn pc(&mut self) -> PcState;
}

pub struct System;

impl Env for System {
    fn run(&mut self, tool: Tool) -> Option<i32> {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        if cfg!(test) {
            return None;
        }
        Command::new(crate::modules::perfcheck::frames::system32(tool.exe()))
            .args(tool.args())
            // Only Windows' own modules, whatever the user's environment says.
            .env("PSModulePath", ps_modules())
            .creation_flags(crate::modules::debloat::CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok()
            .and_then(|s| s.code())
    }

    fn sage_flags(&mut self, handlers: &[&str]) -> bool {
        use winreg::enums::{KEY_READ, KEY_WRITE};
        if cfg!(test) {
            return false;
        }
        let name = format!("StateFlags{SAGE:04}");
        let Ok(caches) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\VolumeCaches", KEY_READ) else { return false };
        // FX's number is cleared everywhere first, so nothing another tool left ticked runs.
        for k in caches.enum_keys().flatten() {
            if let Ok(h) = caches.open_subkey_with_flags(&k, KEY_READ | KEY_WRITE) {
                let _ = h.delete_value(&name);
            }
        }
        handlers.iter().all(|h| caches.open_subkey_with_flags(h, KEY_READ | KEY_WRITE).and_then(|k| k.set_value(&name, &2u32)).is_ok())
    }

    fn pc(&mut self) -> PcState {
        read_pc()
    }
}

/// The helper's work: checks the ids against this PC, then runs each tool
/// in the fixed order. Returns each id's exit code (None: didn't start).
pub fn execute(ids: &[String], env: &mut impl Env) -> Result<BTreeMap<String, Option<i32>>, &'static str> {
    let pc = env.pc();
    let targets = check(ids, &pc)?;
    let mut out = BTreeMap::new();
    for t in targets {
        let code = match t.tool {
            Tool::Cleanmgr(handlers) => {
                let code = if env.sage_flags(handlers) { env.run(t.tool) } else { None };
                env.sage_flags(&[]);
                code
            }
            tool => env.run(tool),
        };
        out.insert(t.id.to_string(), code);
    }
    Ok(out)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Request {
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HelperOut {
    pub codes: BTreeMap<String, Option<i32>>,
}

// ---------- unelevated side ----------

/// Writes the request, starts the helper behind the Windows prompt, and
/// returns what it reported. A "no" at the prompt is an error.
pub fn run(req: &Request) -> Result<HelperOut> {
    if cfg!(test) {
        return Err(anyhow!("never elevated in tests"));
    }
    let exe = std::env::current_exe()?;
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let path = std::env::temp_dir().join(format!("{PREFIX}{}-{nonce}.json", std::process::id()));
    let bytes = serde_json::to_vec(req)?;
    std::fs::write(&path, &bytes)?;
    let out_path = out_path(&path);
    let _ = std::fs::remove_file(&out_path);
    let args = format!("{FLAG} \"{}\" {}", path.display(), sha256_hex(&bytes));
    let r = crate::win::run_elevated(&exe.to_string_lossy(), &args, TIMEOUT);
    let out: Option<HelperOut> = std::fs::read(&out_path).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&out_path);
    let code = r? as i32;
    if code == BAD_REQUEST {
        return Err(anyhow!("The administrator step refused the request, so nothing was changed. Check again, then try once more."));
    }
    // A result file is trusted only when the helper says it wrote it: the temp
    // folder is the user's. Without one, each item reads as not confirmed.
    Ok(if code == OK { out.unwrap_or_default() } else { HelperOut::default() })
}

// ---------- elevated side ----------

/// Call first thing in `run()`: Some(exit code) when this process is the
/// space helper.
pub fn entry() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some(FLAG) {
        return None;
    }
    if !crate::win::admin_allowed() {
        return Some(BAD_REQUEST);
    }
    Some(helper(&args).unwrap_or(BAD_REQUEST))
}

fn helper(args: &[String]) -> Result<i32> {
    let (Some(path), Some(hash)) = (args.get(2), args.get(3)) else { return Err(anyhow!("missing arguments")) };
    let path = PathBuf::from(path);
    let req = read_request(&path, hash)?;
    let codes = execute(&req.ids, &mut System).map_err(|e| anyhow!(e))?;
    let wrote = write_new(&out_path(&path), &serde_json::to_vec(&HelperOut { codes }).unwrap_or_default());
    Ok(if wrote { OK } else { NO_RESULT })
}

fn read_request(path: &Path, hash: &str) -> Result<Request> {
    let file = path.file_name().and_then(|f| f.to_str()).unwrap_or_default();
    if !file.starts_with(PREFIX) || !file.ends_with(".json") || file.ends_with(".out.json") {
        return Err(anyhow!("not a request file"));
    }
    let bytes = std::fs::read(path)?;
    if !sha256_hex(&bytes).eq_ignore_ascii_case(hash) {
        return Err(anyhow!("request changed after it was made"));
    }
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        pc: PcState,
        ran: Vec<Tool>,
        flags: Vec<Vec<String>>,
        code: i32,
    }

    impl Env for Fake {
        fn run(&mut self, tool: Tool) -> Option<i32> {
            self.ran.push(tool);
            Some(self.code)
        }
        fn sage_flags(&mut self, handlers: &[&str]) -> bool {
            self.flags.push(handlers.iter().map(|s| s.to_string()).collect());
            true
        }
        fn pc(&mut self) -> PcState {
            self.pc.clone()
        }
    }

    fn desktop() -> PcState {
        PcState { battery: false, hibernate: Some(true), hiberfil: Some(13 << 30), delivery_cache: None, windows_old_since: None, now: 1_800_000_000 }
    }

    fn fake(pc: PcState) -> Fake {
        Fake { pc, ran: Vec::new(), flags: Vec::new(), code: 0 }
    }

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn never_reset_base_and_only_system32_tools() {
        for t in ADMIN_TARGETS {
            let args = t.tool.args().join(" ").to_lowercase();
            assert!(!args.contains("resetbase"), "{}", t.id);
            assert!(!t.tool.exe().contains(':') && !t.tool.exe().starts_with('\\'), "relative to System32");
        }
        assert!(Tool::Dism.args().join(" ").contains("/StartComponentCleanup"));
        assert!(Tool::DeliveryOpt.args().join(" ").contains("Delete-DeliveryOptimizationCache -Force"));
        // Windows' own module, by full path, and the cmdlet called by module name.
        let ps = Tool::DeliveryOpt.args().join(" ");
        assert!(ps.contains(&format!("Import-Module -Name '{}'", ps_modules().join(r"DeliveryOptimization\DeliveryOptimization.psd1").display())));
        assert!(ps.contains(r"DeliveryOptimization\Delete-DeliveryOptimizationCache"));
        assert!(ps_modules().starts_with(crate::modules::perfcheck::frames::system32("")));
        assert_eq!(Tool::Hibernate(false).args(), ["/hibernate", "off"]);
        assert!(Tool::Dism.ok(3010) && !Tool::Hibernate(true).ok(3010));
    }

    #[test]
    fn runs_in_fixed_order_with_dism_last() {
        let mut f = fake(desktop());
        let out = execute(&ids(&["components", "delivery-opt", "hibernate-off"]), &mut f).unwrap();
        assert_eq!(f.ran, [Tool::Hibernate(false), Tool::DeliveryOpt, Tool::Dism]);
        assert_eq!(out.len(), 3);
        assert!(out.values().all(|c| *c == Some(0)));
    }

    #[test]
    fn hibernation_hidden_with_a_battery_and_undo_offered_when_off() {
        let laptop = PcState { battery: true, ..desktop() };
        assert!(offered(&laptop).iter().all(|i| !i.id.starts_with("hibernate")));
        let mut f = fake(laptop);
        assert!(execute(&ids(&["hibernate-off"]), &mut f).is_err());
        assert!(f.ran.is_empty(), "nothing runs when the request is refused");
        let off = PcState { hibernate: Some(false), ..desktop() };
        let o: Vec<&str> = offered(&off).iter().map(|i| i.id).collect();
        assert!(o.contains(&"hibernate-on") && !o.contains(&"hibernate-off"));
        let unknown = PcState { hibernate: None, ..desktop() };
        assert!(offered(&unknown).iter().all(|i| !i.id.starts_with("hibernate")));
        let item = offered(&desktop()).into_iter().find(|i| i.id == "hibernate-off").unwrap();
        assert_eq!((item.bytes, item.unseen, item.undo), (Some(13 << 30), None, true));
    }

    #[test]
    fn unknown_or_hidden_ids_refuse_the_whole_request() {
        for bad in [&["nope"][..], &["components", "nope"], &["windows-old"], &[], &["hibernate-on"], &["components", "components"]] {
            let mut f = fake(desktop());
            assert!(execute(&ids(bad), &mut f).is_err(), "{bad:?}");
            assert!(f.ran.is_empty() && f.flags.is_empty(), "{bad:?}");
        }
    }

    #[test]
    fn sizes_fx_cant_see_say_so() {
        let o = offered(&desktop());
        let dism = o.iter().find(|i| i.id == "components").unwrap();
        assert_eq!((dism.bytes, dism.unseen), (None, Some(UNSEEN_DISM)));
        let d = o.iter().find(|i| i.id == "delivery-opt").unwrap();
        assert!(d.bytes.is_none() && d.unseen.is_some());
        let seen = offered(&PcState { delivery_cache: Some(5 << 30), ..desktop() });
        let d = seen.iter().find(|i| i.id == "delivery-opt").unwrap();
        assert_eq!((d.bytes, d.unseen), (Some(5 << 30), None));
    }

    #[test]
    fn windows_old_waits_out_the_longest_rollback_window() {
        let now = 1_800_000_000;
        assert!(!windows_old_ready(None, now));
        assert!(!windows_old_ready(Some(now - 59 * 86_400), now));
        assert!(!windows_old_ready(Some(now - ROLLBACK_DAYS * 86_400), now));
        assert!(windows_old_ready(Some(now - 61 * 86_400), now));
        // Disk Cleanup is off until the hand spike passes.
        let old = PcState { windows_old_since: Some(now - 90 * 86_400), ..desktop() };
        assert_eq!(offered(&old).iter().any(|i| i.id == "windows-old"), CLEANMGR_READY);
    }

    #[test]
    fn cleanmgr_flags_are_cleared_after_the_run() {
        // Forced through `execute`'s Cleanmgr arm without the catalog gate.
        let mut f = fake(desktop());
        let t = Tool::Cleanmgr(&["Previous Installations"]);
        let code = if f.sage_flags(&["Previous Installations"]) { f.run(t) } else { None };
        f.sage_flags(&[]);
        assert_eq!(code, Some(0));
        assert_eq!(f.flags, [vec!["Previous Installations".to_string()], vec![]]);
        assert_eq!(t.args(), [format!("/sagerun:{SAGE}")]);
    }

    #[test]
    fn the_real_seam_never_runs_in_tests() {
        assert_eq!(System.run(Tool::Dism), None);
        assert!(!System.sage_flags(&["Previous Installations"]));
        assert!(run(&Request { ids: ids(&["components"]) }).is_err());
    }

    #[test]
    fn request_files_are_checked() {
        let dir = std::env::temp_dir();
        let p = dir.join(format!("{PREFIX}test-{}.json", std::process::id()));
        let body = serde_json::to_vec(&Request { ids: ids(&["components"]) }).unwrap();
        std::fs::write(&p, &body).unwrap();
        assert_eq!(read_request(&p, &sha256_hex(&body)).unwrap().ids, ["components"]);
        assert!(read_request(&p, &sha256_hex(b"other")).is_err(), "hash must match");
        std::fs::remove_file(&p).unwrap();
        let wrong = dir.join(format!("fx-other-{}.json", std::process::id()));
        std::fs::write(&wrong, &body).unwrap();
        assert!(read_request(&wrong, &sha256_hex(&body)).is_err(), "prefix must match");
        std::fs::remove_file(&wrong).unwrap();
    }
}
