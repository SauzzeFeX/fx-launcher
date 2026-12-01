//! The elevated half of debloat. FX starts itself as administrator with
//! `--fx-admin <request file> <sha256 of it>`; Windows shows its permission
//! prompt first. The helper:
//!   * runs before Tauri starts and never opens the database;
//!   * reads a request of catalog ids only, never raw registry paths, and
//!     rebuilds every change from the built-in list itself;
//!   * checks each undo backup against what that id is allowed to touch;
//!   * writes the signed-in user's settings under `HKEY_USERS\<SID>`, so a
//!     different administrator account typing its password changes nothing
//!     of its own.
//!
//! The unelevated app keeps every backup and checks the result itself.

use std::collections::BTreeMap;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use winreg::enums::{HKEY_LOCAL_MACHINE, HKEY_USERS, KEY_READ, KEY_WRITE};
use winreg::RegKey;

use super::{at_target, changes, current, is_admin, restore, write, Change, Rec, Roots, CREATE_NO_WINDOW};
use crate::modules::health::RegVal;
use crate::modules::perfcheck::frames::{system32, user_sid, valid_sid};

const FLAG: &str = "--fx-admin";
const PREFIX: &str = "fx-debloat-";
/// Exit codes: 200 + restore point result (0 not asked, 1 made, 2 reused, 3 failed).
const OK_BASE: i32 = 200;
const BAD_REQUEST: i32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UndoReq {
    pub id: String,
    pub recs: Vec<Rec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    pub sid: String,
    pub apply: Vec<String>,
    pub undo: Vec<UndoReq>,
    pub restore_point: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Outcome {
    pub restore_point: u32,
    pub errors: BTreeMap<String, String>,
}

pub(crate) fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

// ---------- unelevated side ----------

/// Writes the request, starts the helper behind the Windows prompt, and
/// returns what it reported. A "no" at the prompt is an error.
pub fn run(mut req: Request) -> Result<Outcome> {
    req.sid = user_sid().ok_or_else(|| anyhow!("couldn't tell which Windows account you're signed in to"))?;
    let exe = std::env::current_exe()?;
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let path = std::env::temp_dir().join(format!("{PREFIX}{}-{nonce}.json", std::process::id()));
    let bytes = serde_json::to_vec(&req)?;
    std::fs::write(&path, &bytes)?;
    let out_path = out_path(&path);
    let _ = std::fs::remove_file(&out_path);
    let args = format!("{FLAG} \"{}\" {}", path.display(), sha256_hex(&bytes));
    let r = crate::win::run_elevated(&exe.to_string_lossy(), &args, Duration::from_secs(600));
    let out: Option<Outcome> = std::fs::read(&out_path).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&out_path);
    let code = r?;
    if code as i32 == BAD_REQUEST {
        return Err(anyhow!("the administrator step refused the request, so nothing was changed"));
    }
    Ok(out.unwrap_or(Outcome { restore_point: code.saturating_sub(OK_BASE as u32).min(3), errors: BTreeMap::new() }))
}

pub(crate) fn out_path(req: &Path) -> PathBuf {
    req.with_extension("out.json")
}

// ---------- elevated side ----------

/// Call first thing in `run()`: Some(exit code) when this process is the
/// admin helper.
pub fn entry() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some(FLAG) {
        return None;
    }
    // A copy in the user's own folders never runs as administrator, however
    // it was started.
    if !crate::win::admin_allowed() {
        return Some(BAD_REQUEST);
    }
    Some(helper(&args).unwrap_or(BAD_REQUEST))
}

fn helper(args: &[String]) -> Result<i32> {
    let (Some(path), Some(hash)) = (args.get(2), args.get(3)) else { return Err(anyhow!("missing arguments")) };
    let path = PathBuf::from(path);
    let file = path.file_name().and_then(|f| f.to_str()).unwrap_or_default();
    if !file.starts_with(PREFIX) || !file.ends_with(".json") || file.ends_with(".out.json") {
        return Err(anyhow!("not a request file"));
    }
    let bytes = std::fs::read(&path)?;
    if !sha256_hex(&bytes).eq_ignore_ascii_case(hash) {
        return Err(anyhow!("request changed after it was made"));
    }
    let req: Request = serde_json::from_slice(&bytes)?;
    if !valid_sid(&req.sid) {
        return Err(anyhow!("bad account id"));
    }
    let user = RegKey::predef(HKEY_USERS).open_subkey_with_flags(&req.sid, KEY_READ | KEY_WRITE)?;
    let roots = Roots { user, machine: RegKey::predef(HKEY_LOCAL_MACHINE) };
    let mut out = Outcome::default();
    if req.restore_point && !req.apply.is_empty() {
        out.restore_point = restore_point();
    }
    for id in &req.apply {
        if let Err(e) = apply_one(&roots, id) {
            out.errors.insert(id.clone(), format!("{e:#}"));
        }
    }
    for u in &req.undo {
        if let Err(e) = undo_one(&roots, u) {
            out.errors.insert(u.id.clone(), format!("{e:#}"));
        }
    }
    write_new(&out_path(&path), &serde_json::to_vec(&out).unwrap_or_default());
    Ok(OK_BASE + out.restore_point as i32)
}

/// Writes a file that must not exist yet, and never through a link: the
/// temp folder is the user's, and this process is elevated. If it can't,
/// the app reads the result from the PC instead. True when it was written.
pub(crate) fn write_new(path: &Path, bytes: &[u8]) -> bool {
    use std::io::Write;
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    match std::fs::OpenOptions::new().write(true).create_new(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path) {
        Ok(mut f) => f.write_all(bytes).is_ok(),
        Err(_) => false,
    }
}

fn apply_one(roots: &Roots, id: &str) -> Result<()> {
    if !is_admin(id)? {
        return Err(anyhow!("this change doesn't need administrator rights"));
    }
    let mut errs = Vec::new();
    for c in changes(id, true)? {
        let Some(cur) = current(roots, &c) else { continue };
        if !at_target(&c, &cur) {
            if let Err(e) = write(roots, &c) {
                errs.push(format!("{e:#}"));
            }
        }
    }
    if errs.is_empty() { Ok(()) } else { Err(anyhow!(errs.join("; "))) }
}

fn undo_one(roots: &Roots, u: &UndoReq) -> Result<()> {
    if !is_admin(&u.id)? {
        return Err(anyhow!("this change doesn't need administrator rights"));
    }
    let allowed = changes(&u.id, false)?;
    for r in &u.recs {
        check_rec(r, &allowed)?;
    }
    let mut errs = Vec::new();
    for r in u.recs.iter().rev() {
        if let Err(e) = restore(roots, r) {
            errs.push(format!("{e:#}"));
        }
    }
    if errs.is_empty() { Ok(()) } else { Err(anyhow!(errs.join("; "))) }
}

/// A backup may only put back something its id is allowed to change, with
/// a value of the kind that was there.
fn check_rec(r: &Rec, allowed: &[Change]) -> Result<()> {
    let target = allowed.iter().find(|c| c.key() == r.key()).ok_or_else(|| anyhow!("backup doesn't belong to this change"))?;
    let ok = match (r, target) {
        (Rec::Reg { prev: None, .. }, Change::Reg { .. }) => true,
        (Rec::Reg { prev: Some(p), .. }, Change::Reg { to, .. }) => match (p, to) {
            (RegVal::Binary(b), Some(RegVal::Binary(_))) => b.len() == 12 && b[0] < 8,
            // A value may have been of the other kind before FX wrote it.
            (RegVal::Dword(_), Some(RegVal::Dword(_) | RegVal::Sz(_)) | None) => true,
            (RegVal::Sz(s), Some(RegVal::Dword(_) | RegVal::Sz(_)) | None) => s.len() < 1024 && !s.contains('\0'),
            _ => false,
        },
        (Rec::Service { start, .. }, Change::Service { .. }) => (2..=4).contains(start),
        (Rec::Task { .. }, Change::Task { .. }) => true,
        _ => false,
    };
    if ok { Ok(()) } else { Err(anyhow!("backup doesn't fit this change")) }
}

/// Asks Windows for a restore point. Windows makes at most one a day, so a
/// recent one is reused. 1 made, 2 reused, 3 failed.
fn restore_point() -> u32 {
    const SCRIPT: &str = "try { Checkpoint-Computer -Description 'FX Launcher: before debloat changes' -RestorePointType MODIFY_SETTINGS -ErrorAction Stop -WarningAction SilentlyContinue } catch {}; \
        $p = Get-ComputerRestorePoint -ErrorAction SilentlyContinue | Sort-Object SequenceNumber | Select-Object -Last 1; \
        if (-not $p) { exit 3 }; \
        $age = (Get-Date) - $p.ConvertToDateTime($p.CreationTime); \
        if ($age.TotalMinutes -lt 10) { exit 1 } elseif ($age.TotalHours -lt 24) { exit 2 } else { exit 3 }";
    Command::new(system32(r"WindowsPowerShell\v1.0\powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", SCRIPT])
        // Elevated: only Windows' own modules may load, never one from a folder
        // the user can write. Checked 2026-12-01: PowerShell then adds back only
        // the admin-only Program Files module folder, not Documents.
        .env("PSModulePath", system32(r"WindowsPowerShell\v1.0\Modules"))
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()
        .and_then(|s| s.code())
        .filter(|c| (1..=3).contains(c))
        .map_or(3, |c| c as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::debloat::catalog::Hive;

    #[test]
    fn backups_must_belong_to_the_change() {
        let allowed = changes("privacy.activity", false).unwrap();
        let path = r"SOFTWARE\Policies\Microsoft\Windows\System".to_string();
        let good = Rec::Reg { hive: Hive::Machine, path: path.clone(), name: "PublishUserActivities".into(), prev: Some(RegVal::Dword(1)) };
        assert!(check_rec(&good, &allowed).is_ok());
        let missing = Rec::Reg { hive: Hive::Machine, path: path.clone(), name: "PublishUserActivities".into(), prev: None };
        assert!(check_rec(&missing, &allowed).is_ok());
        // The value may have been a string before FX wrote a number.
        let was_text = Rec::Reg { hive: Hive::Machine, path: path.clone(), name: "PublishUserActivities".into(), prev: Some(RegVal::Sz("1".into())) };
        assert!(check_rec(&was_text, &allowed).is_ok());
        let too_long = Rec::Reg { hive: Hive::Machine, path: path.clone(), name: "PublishUserActivities".into(), prev: Some(RegVal::Sz("x".repeat(2000))) };
        assert!(check_rec(&too_long, &allowed).is_err());
        let binary = Rec::Reg { hive: Hive::Machine, path: path.clone(), name: "PublishUserActivities".into(), prev: Some(RegVal::Binary(vec![2; 12])) };
        assert!(check_rec(&binary, &allowed).is_err());
        let elsewhere = Rec::Reg { hive: Hive::Machine, path: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run".into(), name: "x".into(), prev: Some(RegVal::Sz("evil.exe".into())) };
        assert!(check_rec(&elsewhere, &allowed).is_err());
    }

    #[test]
    fn service_backups_only_restore_known_start_types() {
        let allowed = changes("privacy.telemetry", false).unwrap();
        let ok = Rec::Service { name: "DiagTrack".into(), start: 2, delayed: false };
        assert!(check_rec(&ok, &allowed).is_ok());
        let boot = Rec::Service { name: "DiagTrack".into(), start: 0, delayed: false };
        assert!(check_rec(&boot, &allowed).is_err());
        let other = Rec::Service { name: "XblAuthManager".into(), start: 3, delayed: false };
        assert!(check_rec(&other, &allowed).is_err());
    }

    #[test]
    fn startup_backups_must_be_a_switch() {
        let allowed = changes("startup-off:m-run:Thing", false).unwrap();
        let path = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run".to_string();
        let ok = Rec::Reg { hive: Hive::Machine, path: path.clone(), name: "Thing".into(), prev: Some(RegVal::Binary(vec![2; 12])) };
        assert!(check_rec(&ok, &allowed).is_ok());
        let big = Rec::Reg { hive: Hive::Machine, path, name: "Thing".into(), prev: Some(RegVal::Binary(vec![2; 400])) };
        assert!(check_rec(&big, &allowed).is_err());
    }

    #[test]
    fn helper_refuses_tampered_or_foreign_files() {
        let dir = std::env::temp_dir();
        let p = dir.join(format!("{PREFIX}test-{}.json", std::process::id()));
        let req = Request { sid: "S-1-5-21-1-2-3-1001".into(), apply: vec![], undo: vec![], restore_point: false };
        let bytes = serde_json::to_vec(&req).unwrap();
        std::fs::write(&p, &bytes).unwrap();
        let args = |path: &Path, h: &str| vec!["fx".to_string(), FLAG.to_string(), path.display().to_string(), h.to_string()];
        assert!(helper(&args(&p, "00")).is_err(), "wrong hash");
        let other = dir.join("notes.json");
        assert!(helper(&args(&other, &sha256_hex(&bytes))).is_err(), "not a request file");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn result_file_never_overwrites() {
        let p = std::env::temp_dir().join(format!("{PREFIX}test-{}-x.out.json", std::process::id()));
        std::fs::write(&p, b"theirs").unwrap();
        write_new(&p, b"ours");
        assert_eq!(std::fs::read(&p).unwrap(), b"theirs");
        std::fs::remove_file(&p).unwrap();
        write_new(&p, b"ours");
        assert_eq!(std::fs::read(&p).unwrap(), b"ours");
        let _ = std::fs::remove_file(&p);
    }
}
