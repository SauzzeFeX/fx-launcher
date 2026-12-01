//! Debloat: turns off Windows ads, suggestions, data collection and AI
//! features, manages startup programs and removes preinstalled apps.
//!
//! Rules:
//!   * The scan never changes anything.
//!   * Every value is backed up (value, type or "not set") to the database
//!     before it is written, so undo puts back exactly what was there.
//!   * A value already at its target is left alone and gets no backup, so
//!     FX never claims (or undoes) a change it didn't make.
//!   * Anything outside the user's own settings goes through one Windows
//!     permission prompt per batch (`admin.rs`). All bookkeeping stays in
//!     this unelevated process; the helper only writes and reports.
//!   * Nothing here launches or touches a game.

pub mod admin;
pub mod apps;
pub mod catalog;
pub mod cmds;
mod startup;

use std::collections::BTreeMap;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::Mutex;

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE};
use winreg::RegKey;

use super::health::{is_unsupported, read_val, write_val, RegVal};
use super::perfcheck::frames::system32;
use crate::db::Db;
use crate::models::now_unix;
use catalog::{Act, Hive, Target};

pub use startup::StartupEntry;

const UNDO_KEY: &str = "module.debloat.undo";
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Apply and undo read-modify-write the undo record, so they never overlap.
static LOCK: Mutex<()> = Mutex::new(());

/// Admin changes whose helper outlived the wait, and when. Undo leaves these
/// alone for a while: the helper may still write the change, and the backup
/// must be there when it does.
static STILL_RUNNING: Mutex<Vec<(String, std::time::Instant)>> = Mutex::new(Vec::new());
const STILL_RUNNING_FOR: std::time::Duration = std::time::Duration::from_secs(30 * 60);

fn maybe_running(id: &str) -> bool {
    let mut v = STILL_RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    v.retain(|(_, at)| at.elapsed() < STILL_RUNNING_FOR);
    v.iter().any(|(i, _)| i == id)
}

/// Where "the user" and "the machine" live: HKCU/HKLM normally,
/// `HKEY_USERS\<SID>`/HKLM in the admin helper, scratch keys in tests.
pub struct Roots {
    pub user: RegKey,
    pub machine: RegKey,
}

impl Roots {
    pub fn real() -> Self {
        Roots { user: RegKey::predef(HKEY_CURRENT_USER), machine: RegKey::predef(HKEY_LOCAL_MACHINE) }
    }
    fn of(&self, h: Hive) -> &RegKey {
        match h {
            Hive::User => &self.user,
            Hive::Machine => &self.machine,
        }
    }
}

/// One thing to change. `to: None` deletes the value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Change {
    Reg { hive: Hive, path: String, name: String, to: Option<RegVal> },
    Service { name: String },
    Task { path: String },
}

/// How a changed thing was before FX changed it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Rec {
    Reg { hive: Hive, path: String, name: String, prev: Option<RegVal> },
    /// `start`: 2 automatic, 3 manual, 4 disabled.
    Service { name: String, start: u32, delayed: bool },
    Task { path: String, enabled: bool },
}

/// What is there now.
#[derive(Debug, Clone, PartialEq)]
pub enum Cur {
    Reg(Option<RegVal>),
    Service { start: u32, delayed: bool },
    Task(bool),
}

fn reg_key(hive: Hive, path: &str, name: &str) -> String {
    format!("reg:{hive:?}:{}\\{}", path.to_ascii_lowercase(), name.to_ascii_lowercase())
}

impl Change {
    fn key(&self) -> String {
        match self {
            Change::Reg { hive, path, name, .. } => reg_key(*hive, path, name),
            Change::Service { name } => format!("svc:{}", name.to_ascii_lowercase()),
            Change::Task { path } => format!("task:{}", path.to_ascii_lowercase()),
        }
    }
    fn admin(&self) -> bool {
        match self {
            Change::Reg { hive: Hive::Machine, .. } => true,
            Change::Reg { hive: Hive::User, path, .. } => catalog::is_policy_path(path),
            Change::Service { .. } | Change::Task { .. } => true,
        }
    }
}

impl Rec {
    fn key(&self) -> String {
        match self {
            Rec::Reg { hive, path, name, .. } => reg_key(*hive, path, name),
            Rec::Service { name, .. } => format!("svc:{}", name.to_ascii_lowercase()),
            Rec::Task { path, .. } => format!("task:{}", path.to_ascii_lowercase()),
        }
    }
    fn admin(&self) -> bool {
        match self {
            Rec::Reg { hive: Hive::Machine, .. } => true,
            Rec::Reg { hive: Hive::User, path, .. } => catalog::is_policy_path(path),
            Rec::Service { .. } | Rec::Task { .. } => true,
        }
    }
}

fn change_of(a: &Act) -> Change {
    match *a {
        Act::Reg { hive, path, name, to } => Change::Reg {
            hive,
            path: path.into(),
            name: name.into(),
            to: match to {
                Target::Dword(v) => Some(RegVal::Dword(v)),
                Target::Sz(s) => Some(RegVal::Sz(s.into())),
                Target::Delete => None,
            },
        },
        Act::Service(s) => Change::Service { name: s.into() },
        Act::Task(t) => Change::Task { path: t.into() },
    }
}

/// The changes behind an id: a catalog item, or `startup-off:<loc>:<name>` /
/// `startup-on:<loc>:<name>`. With `check`, a startup entry must still exist.
pub fn changes(id: &str, check: bool) -> Result<Vec<Change>> {
    if let Some(it) = catalog::item(id) {
        let w = win_info();
        if w.build < it.min_build {
            return Err(anyhow!("this setting isn't in your version of Windows"));
        }
        return Ok(it.acts.iter().map(change_of).collect());
    }
    if let Some(rest) = id.strip_prefix("startup-") {
        return startup::changes(rest, check);
    }
    Err(anyhow!("FX doesn't know this change"))
}

pub fn is_admin(id: &str) -> Result<bool> {
    Ok(changes(id, false)?.iter().any(Change::admin))
}

// ---------- reading ----------

pub fn current(roots: &Roots, c: &Change) -> Option<Cur> {
    match c {
        Change::Reg { hive, path, name, .. } => {
            let v = read_val(roots.of(*hive), path, name);
            if v.as_ref().is_some_and(is_unsupported) {
                return None; // a type FX doesn't model: leave it alone
            }
            Some(Cur::Reg(v))
        }
        Change::Service { name } => service_state(&roots.machine, name),
        Change::Task { path } => task_enabled(path).map(Cur::Task),
    }
}

fn current_of_rec(roots: &Roots, r: &Rec) -> Option<Cur> {
    let c = match r {
        Rec::Reg { hive, path, name, .. } => Change::Reg { hive: *hive, path: path.clone(), name: name.clone(), to: None },
        Rec::Service { name, .. } => Change::Service { name: name.clone() },
        Rec::Task { path, .. } => Change::Task { path: path.clone() },
    };
    current(roots, &c)
}

/// Startup switches (12-byte REG_BINARY) count as on/off by the low bit of
/// the first byte; a missing switch means on.
fn startup_bit(v: &Option<RegVal>) -> u8 {
    match v {
        Some(RegVal::Binary(b)) if !b.is_empty() => b[0] & 1,
        _ => 0,
    }
}

pub fn at_target(c: &Change, cur: &Cur) -> bool {
    match (c, cur) {
        (Change::Reg { to: Some(RegVal::Binary(t)), .. }, Cur::Reg(v)) => !t.is_empty() && t[0] & 1 == startup_bit(v),
        (Change::Reg { to, .. }, Cur::Reg(v)) => to == v,
        (Change::Service { .. }, Cur::Service { start, .. }) => *start == 4,
        (Change::Task { .. }, Cur::Task(enabled)) => !enabled,
        _ => false,
    }
}

fn rec_of(c: &Change, cur: &Cur) -> Option<Rec> {
    Some(match (c, cur) {
        (Change::Reg { hive, path, name, .. }, Cur::Reg(v)) => Rec::Reg { hive: *hive, path: path.clone(), name: name.clone(), prev: v.clone() },
        (Change::Service { name }, Cur::Service { start, delayed }) => Rec::Service { name: name.clone(), start: *start, delayed: *delayed },
        (Change::Task { path }, Cur::Task(e)) => Rec::Task { path: path.clone(), enabled: *e },
        _ => return None,
    })
}

/// The thing is back the way it was before FX.
fn matches_prev(r: &Rec, cur: &Cur) -> bool {
    match (r, cur) {
        (Rec::Reg { prev, .. }, Cur::Reg(v)) => prev == v,
        (Rec::Service { start, delayed, .. }, Cur::Service { start: s, delayed: d }) => start == s && (*start != 2 || delayed == d),
        (Rec::Task { enabled, .. }, Cur::Task(e)) => enabled == e,
        _ => false,
    }
}

fn valid_service(name: &str) -> bool {
    !name.is_empty() && name.len() < 80 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn service_state(machine: &RegKey, name: &str) -> Option<Cur> {
    if !valid_service(name) {
        return None;
    }
    let k = machine.open_subkey(format!(r"SYSTEM\CurrentControlSet\Services\{name}")).ok()?;
    let start: u32 = k.get_value("Start").ok()?;
    let delayed = k.get_value::<u32, _>("DelayedAutostart").unwrap_or(0) == 1;
    Some(Cur::Service { start, delayed })
}

fn valid_task(path: &str) -> bool {
    path.starts_with('\\') && path.len() < 260 && !path.contains('"') && !path.chars().any(char::is_control)
}

/// `Some(enabled)`, or None when this Windows doesn't have the task.
fn task_enabled(path: &str) -> Option<bool> {
    if !valid_task(path) {
        return None;
    }
    let out = Command::new(system32("schtasks.exe"))
        .args(["/Query", "/TN", path, "/XML"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(task_xml_enabled(&String::from_utf8_lossy(&out.stdout)))
}

/// Only `<Settings><Enabled>` counts: triggers have their own `<Enabled>`.
fn task_xml_enabled(xml: &str) -> bool {
    let xml: String = xml.chars().filter(|c| *c != '\0').collect();
    let settings = match (xml.find("<Settings>"), xml.find("</Settings>")) {
        (Some(a), Some(b)) if b > a => &xml[a..b],
        _ => return true,
    };
    !settings.contains("<Enabled>false</Enabled>")
}

// ---------- writing ----------

fn delete_value(base: &RegKey, path: &str, name: &str) -> Result<()> {
    match base.open_subkey_with_flags(path, KEY_SET_VALUE) {
        Ok(k) => match k.delete_value(name) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        },
        Err(_) => Ok(()), // key is gone, so the value is too
    }
}

fn run_tool(exe: &str, args: &[&str]) -> Result<()> {
    let out = Command::new(system32(exe))
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .output()?;
    if out.status.success() {
        Ok(())
    } else {
        let msg = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Err(anyhow!("{exe} failed ({}): {}", out.status.code().unwrap_or(-1), msg.chars().take(200).collect::<String>()))
    }
}

pub fn write(roots: &Roots, c: &Change) -> Result<()> {
    match c {
        Change::Reg { hive, path, name, to: Some(v) } => write_val(roots.of(*hive), path, name, v),
        Change::Reg { hive, path, name, to: None } => delete_value(roots.of(*hive), path, name),
        Change::Service { name } => {
            if !valid_service(name) {
                return Err(anyhow!("bad service name"));
            }
            run_tool("sc.exe", &["config", name, "start=", "disabled"])?;
            let _ = run_tool("sc.exe", &["stop", name]); // may already be stopped
            Ok(())
        }
        Change::Task { path } => {
            if !valid_task(path) {
                return Err(anyhow!("bad task name"));
            }
            run_tool("schtasks.exe", &["/Change", "/TN", path, "/DISABLE"])
        }
    }
}

pub fn restore(roots: &Roots, r: &Rec) -> Result<()> {
    match r {
        Rec::Reg { hive, path, name, prev: Some(v) } => write_val(roots.of(*hive), path, name, v),
        Rec::Reg { hive, path, name, prev: None } => delete_value(roots.of(*hive), path, name),
        Rec::Service { name, start, delayed } => {
            if !valid_service(name) {
                return Err(anyhow!("bad service name"));
            }
            let mode = match (start, delayed) {
                (2, true) => "delayed-auto",
                (2, false) => "auto",
                (3, _) => "demand",
                (4, _) => "disabled",
                _ => return Err(anyhow!("unknown service start type")),
            };
            run_tool("sc.exe", &["config", name, "start=", mode])?;
            if *start == 2 {
                let _ = run_tool("sc.exe", &["start", name]);
            }
            Ok(())
        }
        Rec::Task { path, enabled } => {
            if !valid_task(path) {
                return Err(anyhow!("bad task name"));
            }
            match task_enabled(path) {
                None => Ok(()), // the task is gone
                Some(_) => run_tool("schtasks.exe", &["/Change", "/TN", path, if *enabled { "/ENABLE" } else { "/DISABLE" }]),
            }
        }
    }
}

// ---------- undo records ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Applied {
    pub recs: Vec<Rec>,
    /// Windows build and update (e.g. "26200.7840") when FX made the change.
    pub build: String,
    pub at: i64,
}

type UndoMap = BTreeMap<String, Applied>;

/// The saved backups. An error here stops a change rather than saving over
/// backups FX couldn't read.
fn load(db: &Db) -> Result<UndoMap> {
    match db.get_setting(UNDO_KEY)? {
        None => Ok(UndoMap::new()),
        Some(s) => serde_json::from_str(&s).map_err(|e| anyhow!("FX's list of things to undo can't be read ({e})")),
    }
}

/// For read-only views: what can be read, or nothing.
fn load_or_empty(db: &Db) -> UndoMap {
    load(db).unwrap_or_default()
}

/// The list exists but can't be read (a database error doesn't count).
fn undo_is_broken(db: &Db) -> bool {
    matches!(db.get_setting(UNDO_KEY), Ok(Some(_))) && load(db).is_err()
}

/// The saved lists FX can't read: "undo" (settings and startup) and/or "apps".
pub fn unreadable_lists(db: &Db) -> Vec<&'static str> {
    let mut v = Vec::new();
    if undo_is_broken(db) {
        v.push("undo");
    }
    if apps::load_is_broken(db) {
        v.push("apps");
    }
    v
}

/// Starts a new list in place of one FX can't read. The old text is kept
/// aside in the settings (`<key>.unreadable.<time>`), never deleted, and a
/// list that reads fine is never touched. Returns which lists were reset.
pub fn start_fresh(db: &Db) -> Result<Vec<&'static str>> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut done = Vec::new();
    for (which, key, broken) in [("undo", UNDO_KEY, undo_is_broken(db)), ("apps", apps::REMOVED_KEY, apps::load_is_broken(db))] {
        if !broken {
            continue;
        }
        if let Some(raw) = db.get_setting(key)? {
            db.set_setting(&format!("{key}.unreadable.{}", crate::models::now_unix()), &raw)?;
        }
        db.delete_setting(key)?;
        done.push(which);
    }
    Ok(done)
}

fn save(db: &Db, m: &UndoMap) -> Result<()> {
    if m.is_empty() {
        db.delete_setting(UNDO_KEY)
    } else {
        db.set_setting(UNDO_KEY, &serde_json::to_string(m)?)
    }
}

/// What has to change for `id`, with the backups; values already at their
/// target and things this Windows doesn't have are left out.
fn plan(roots: &Roots, id: &str) -> Result<Vec<(Change, Rec)>> {
    Ok(pending(roots, changes(id, true)?))
}

fn pending(roots: &Roots, cs: Vec<Change>) -> Vec<(Change, Rec)> {
    let mut out = Vec::new();
    for c in cs {
        let Some(cur) = current(roots, &c) else { continue };
        if at_target(&c, &cur) {
            continue;
        }
        if let Some(r) = rec_of(&c, &cur) {
            out.push((c, r));
        }
    }
    out
}

/// Asks Windows for permission only when something that still has to change
/// needs it: turning a startup program back on may only need the user's switch.
fn needs_admin(roots: &Roots, id: &str) -> Result<bool> {
    Ok(plan(roots, id)?.iter().any(|(c, _)| c.admin()))
}

/// Saves the backups before anything is written. An existing record keeps
/// its first backup of each value (that is the true original). Returns the
/// keys added now, so a failed write can take exactly those back out.
fn record(db: &Db, id: &str, pending: &[(Change, Rec)], build: &str) -> Result<Vec<String>> {
    let mut m = load(db)?;
    let e = m.entry(id.to_string()).or_insert_with(|| Applied { recs: Vec::new(), build: build.to_string(), at: now_unix() });
    let mut added = Vec::new();
    for (_, r) in pending {
        let k = r.key();
        if !e.recs.iter().any(|x| x.key() == k) {
            e.recs.push(r.clone());
            added.push(k);
        }
    }
    e.build = build.to_string();
    save(db, &m)?;
    Ok(added)
}

fn unrecord(db: &Db, id: &str, added: &[String]) {
    let Ok(mut m) = load(db) else { return };
    if let Some(e) = m.get_mut(id) {
        e.recs.retain(|r| !added.contains(&r.key()));
        if e.recs.is_empty() {
            m.remove(id);
        }
        let _ = save(db, &m);
    }
}

// ---------- apply / undo ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub id: String,
    pub error: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchResult {
    pub done: Vec<String>,
    /// Already the way you asked: nothing changed, nothing to undo.
    pub already: Vec<String>,
    pub failed: Vec<Failure>,
    /// What happened with the restore point, when one was involved.
    pub restore_point: Option<String>,
    /// Ids that went through Windows' permission prompt (and so the restore point step).
    #[serde(skip)]
    pub by_admin: Vec<String>,
}

impl BatchResult {
    fn fail(&mut self, id: &str, e: impl std::fmt::Display) {
        self.failed.push(Failure { id: id.to_string(), error: e.to_string() });
    }
}

/// Applies per-user changes in this process, against `roots`.
fn apply_local(roots: &Roots, db: &Db, ids: &[String], build: &str, res: &mut BatchResult) {
    for id in ids {
        let pending = match plan(roots, id) {
            Ok(p) => p,
            Err(e) => {
                res.fail(id, e);
                continue;
            }
        };
        if pending.is_empty() {
            res.already.push(id.clone());
            continue;
        }
        let added = match record(db, id, &pending, build) {
            Ok(a) => a,
            Err(e) => {
                res.fail(id, format!("couldn't save the backup, so nothing was changed: {e}"));
                continue;
            }
        };
        let mut wrote: Vec<&Rec> = Vec::new();
        let mut err = None;
        for (c, r) in &pending {
            match write(roots, c) {
                Ok(()) => wrote.push(r),
                Err(e) => {
                    err = Some(e);
                    break;
                }
            }
        }
        match err {
            None => res.done.push(id.clone()),
            Some(e) => {
                for r in wrote.iter().rev() {
                    let _ = restore(roots, r);
                }
                unrecord(db, id, &added);
                res.fail(id, format!("{e:#}. Anything already changed was put back."));
            }
        }
    }
}

fn undo_local(roots: &Roots, db: &Db, ids: &[String], res: &mut BatchResult) {
    for id in ids {
        let m = match load(db) {
            Ok(m) => m,
            Err(e) => {
                res.fail(id, e);
                continue;
            }
        };
        let Some(a) = m.get(id) else {
            res.already.push(id.clone());
            continue;
        };
        let mut errs = Vec::new();
        for r in a.recs.iter().rev() {
            if let Err(e) = restore(roots, r) {
                errs.push(format!("{e:#}"));
            }
        }
        let back = a.recs.iter().all(|r| current_of_rec(roots, r).is_none_or(|c| matches_prev(r, &c)));
        if errs.is_empty() && back {
            if let Ok(mut m) = load(db) {
                m.remove(id);
                let _ = save(db, &m);
            }
            res.done.push(id.clone());
        } else {
            res.fail(id, if errs.is_empty() { "Windows didn't take the old setting back".to_string() } else { errs.join("; ") });
        }
    }
}

/// System Protection is on for the system drive (so a restore point can be made).
pub fn restore_points_on() -> bool {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore")
        .and_then(|k| k.get_value::<u32, _>("RPSessionInterval"))
        .is_ok_and(|v| v != 0)
}

fn rp_text(asked: bool, code: Option<u32>) -> Option<String> {
    if !asked {
        return Some("No restore point: System Protection is off on this PC. Every change still has its own undo.".into());
    }
    Some(
        match code {
            Some(1) => "Windows made a restore point first.",
            Some(2) => "Windows made a restore point in the last day, so it kept that one instead of making another.",
            Some(0) | None => "No restore point was made.",
            _ => "Windows couldn't make a restore point. Every change still has its own undo.",
        }
        .into(),
    )
}

/// Refuses whole-PC changes when FX isn't installed for all users.
fn admin_refused(ids: &[String], res: &mut BatchResult) -> bool {
    if crate::win::admin_allowed() {
        return false;
    }
    for id in ids {
        res.fail(id, crate::win::ADMIN_BLOCKED);
    }
    true
}

fn apply_admin(db: &Db, ids: &[String], build: &str, res: &mut BatchResult) {
    if admin_refused(ids, res) {
        return;
    }
    let roots = Roots::real();
    // (id, what changes with its backup, backup keys added now)
    type Planned = (String, Vec<(Change, Rec)>, Vec<String>);
    let mut planned: Vec<Planned> = Vec::new();
    for id in ids {
        match plan(&roots, id) {
            Err(e) => res.fail(id, e),
            Ok(p) if p.is_empty() => res.already.push(id.clone()),
            Ok(p) => match record(db, id, &p, build) {
                Ok(added) => planned.push((id.clone(), p, added)),
                Err(e) => res.fail(id, format!("couldn't save the backup, so nothing was changed: {e}")),
            },
        }
    }
    if planned.is_empty() {
        return;
    }
    let want_rp = restore_points_on();
    let req = admin::Request {
        sid: String::new(),
        apply: planned.iter().map(|(id, ..)| id.clone()).collect(),
        undo: Vec::new(),
        restore_point: want_rp,
    };
    let out = admin::run(req);
    // Still running after the wait (a restore point can take minutes): it may
    // yet make the changes, so the backups stay.
    let still_running = out.as_ref().err().is_some_and(|e| e.is::<crate::win::StillRunning>());
    if still_running {
        let now = std::time::Instant::now();
        STILL_RUNNING.lock().unwrap_or_else(|e| e.into_inner()).extend(planned.iter().map(|(id, ..)| (id.clone(), now)));
    }
    res.restore_point = if still_running && want_rp {
        Some("Windows may still be making a restore point.".into())
    } else {
        rp_text(want_rp, out.as_ref().ok().map(|o| o.restore_point))
    };
    // Re-read everything: the helper's word isn't the record, the PC is.
    for (id, pending, added) in planned {
        let now: Vec<Option<Cur>> = pending.iter().map(|(c, _)| current(&roots, c)).collect();
        let all_set = pending.iter().zip(&now).all(|((c, _), cur)| cur.as_ref().is_none_or(|cur| at_target(c, cur)));
        let untouched = pending.iter().zip(&now).all(|((_, r), cur)| cur.as_ref().is_none_or(|cur| matches_prev(r, cur)));
        if untouched && !still_running {
            unrecord(db, &id, &added);
        }
        if all_set {
            res.done.push(id);
        } else {
            let why = match &out {
                _ if still_running => {
                    "Windows is still working on it (a restore point can take a few minutes). Check again in a few minutes; the backup is kept, so Undo works once it's done.".into()
                }
                Err(e) => format!("{e:#}"),
                Ok(o) => o.errors.get(&id).cloned().unwrap_or_else(|| "Windows didn't accept the change".into()),
            };
            res.fail(&id, if untouched || still_running { why } else { format!("{why}. Part of it went through; Undo puts that back.") });
        }
    }
}

fn undo_admin(db: &Db, ids: &[String], res: &mut BatchResult) {
    if admin_refused(ids, res) {
        return;
    }
    let (busy, ids): (Vec<String>, Vec<String>) = ids.iter().cloned().partition(|id| maybe_running(id));
    for id in &busy {
        res.fail(id, "Windows may still be finishing this change. Try Undo again in a few minutes.");
    }
    let ids = &ids[..];
    let m = match load(db) {
        Ok(m) => m,
        Err(e) => {
            for id in ids {
                res.fail(id, &e);
            }
            return;
        }
    };
    let undo: Vec<admin::UndoReq> = ids.iter().filter_map(|id| m.get(id).map(|a| admin::UndoReq { id: id.clone(), recs: a.recs.clone() })).collect();
    if undo.is_empty() {
        return;
    }
    let req = admin::Request { sid: String::new(), apply: Vec::new(), undo, restore_point: false };
    let out = admin::run(req);
    let roots = Roots::real();
    let mut m = match load(db) {
        Ok(m) => m,
        Err(e) => {
            for id in ids {
                res.fail(id, format!("couldn't check the result: {e}"));
            }
            return;
        }
    };
    for id in ids {
        let Some(a) = m.get(id) else { continue };
        let back = a.recs.iter().all(|r| current_of_rec(&roots, r).is_none_or(|c| matches_prev(r, &c)));
        if back {
            m.remove(id);
            res.done.push(id.clone());
        } else {
            let why = match &out {
                Err(e) => format!("{e:#}"),
                Ok(o) => o.errors.get(id).cloned().unwrap_or_else(|| "Windows didn't take the old setting back".into()),
            };
            res.fail(id, why);
        }
    }
    let _ = save(db, &m);
}

fn split(ids: &[String], admin_of: impl Fn(&str) -> Result<bool>, res: &mut BatchResult) -> (Vec<String>, Vec<String>) {
    let (mut local, mut admin) = (Vec::new(), Vec::new());
    for id in ids {
        match admin_of(id) {
            Ok(true) => admin.push(id.clone()),
            Ok(false) => local.push(id.clone()),
            Err(e) => res.fail(id, e),
        }
    }
    (local, admin)
}

pub fn apply(db: &Db, ids: &[String]) -> BatchResult {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut res = BatchResult::default();
    let build = win_info().build_str();
    let roots = Roots::real();
    let (local, admin) = split(ids, |id| needs_admin(&roots, id), &mut res);
    apply_local(&Roots::real(), db, &local, &build, &mut res);
    if !admin.is_empty() {
        apply_admin(db, &admin, &build, &mut res);
        res.by_admin = admin;
    }
    res
}

pub fn undo(db: &Db, ids: &[String]) -> BatchResult {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut res = BatchResult::default();
    let m = load_or_empty(db);
    let rec_admin = |id: &str| -> Result<bool> { Ok(m.get(id).is_some_and(|a| a.recs.iter().any(Rec::admin))) };
    let (local, admin) = split(ids, rec_admin, &mut res);
    undo_local(&Roots::real(), db, &local, &mut res);
    if !admin.is_empty() {
        undo_admin(db, &admin, &mut res);
    }
    res
}

// ---------- scan ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WinInfo {
    pub build: u32,
    pub ubr: u32,
    /// EditionID: "Core" is Home, "Professional" is Pro.
    pub edition: String,
    pub version: String,
}

impl WinInfo {
    pub fn build_str(&self) -> String {
        format!("{}.{}", self.build, self.ubr)
    }
    pub fn home(&self) -> bool {
        self.edition.starts_with("Core")
    }
    pub fn name(&self) -> String {
        let os = if self.build >= catalog::WIN11 { "Windows 11" } else { "Windows 10" };
        let ed = match self.edition.as_str() {
            e if e.starts_with("Core") => "Home",
            "Professional" | "ProfessionalN" => "Pro",
            "ProfessionalWorkstation" => "Pro for Workstations",
            "Education" | "ProfessionalEducation" => "Education",
            "Enterprise" | "EnterpriseS" => "Enterprise",
            e => e,
        };
        format!("{os} {ed} {}", self.version).trim().to_string()
    }
}

pub fn win_info() -> WinInfo {
    let k = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion").ok();
    let s = |n: &str| k.as_ref().and_then(|k| k.get_value::<String, _>(n).ok()).unwrap_or_default();
    WinInfo {
        build: s("CurrentBuild").trim().parse().unwrap_or(0),
        ubr: k.as_ref().and_then(|k| k.get_value::<u32, _>("UBR").ok()).unwrap_or(0),
        edition: s("EditionID"),
        version: s("DisplayVersion"),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemState {
    pub id: &'static str,
    pub group: catalog::Group,
    pub title: &'static str,
    pub what: &'static str,
    pub notice: &'static str,
    pub breaks: Option<&'static str>,
    pub note: Option<&'static str>,
    pub admin: bool,
    pub lossless: bool,
    /// Windows Home may ignore this policy.
    pub home_policy: bool,
    /// "windows" (as Windows ships it), "done", "partial", "missing".
    pub state: &'static str,
    /// FX made this change and can undo it.
    pub by_fx: bool,
    /// FX made it, but something has changed it back since.
    pub drift: bool,
    /// Windows has updated since FX made the change.
    pub updated_since: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scan {
    pub windows: WinInfo,
    pub windows_name: String,
    pub items: Vec<ItemState>,
    pub startup: Vec<StartupEntry>,
    /// Suggestion switches Windows added that this list doesn't know yet.
    pub new_suggestions: usize,
    pub restore_points: bool,
    /// Whole-PC changes are allowed (FX is installed for all users).
    pub admin_ok: bool,
    /// Saved lists FX can't read ("undo", "apps"): changes stop until the user starts fresh.
    pub unreadable_lists: Vec<&'static str>,
    pub myths: &'static [catalog::Myth],
}

fn item_state(roots: &Roots, it: &catalog::Item) -> &'static str {
    let (mut avail, mut set) = (0, 0);
    for a in it.acts {
        let c = change_of(a);
        if let Some(cur) = current(roots, &c) {
            avail += 1;
            if at_target(&c, &cur) {
                set += 1;
            }
        }
    }
    match (avail, set) {
        (0, _) => "missing",
        (a, s) if a == s => "done",
        (_, 0) => "windows",
        _ => "partial",
    }
}

fn new_suggestions(roots: &Roots) -> usize {
    let known = catalog::known_suggestion_ids();
    let Ok(k) = roots.user.open_subkey(catalog::CDM_PATH) else { return 0 };
    k.enum_values()
        .flatten()
        .filter(|(n, _)| n.starts_with("SubscribedContent-") && n.ends_with("Enabled") && !known.iter().any(|x| x.eq_ignore_ascii_case(n)))
        .filter(|(n, _)| k.get_value::<u32, _>(n).is_ok_and(|v| v == 1))
        .count()
}

fn scan_with(roots: &Roots, db: &Db) -> Scan {
    let w = win_info();
    let m = load_or_empty(db);
    let build = w.build_str();
    let items = catalog::ITEMS
        .iter()
        .filter(|it| w.build >= it.min_build)
        .map(|it| {
            let state = item_state(roots, it);
            let rec = m.get(it.id);
            ItemState {
                id: it.id,
                group: it.group,
                title: it.title,
                what: it.what,
                notice: it.notice,
                breaks: it.breaks,
                note: it.note,
                admin: it.admin(),
                lossless: it.lossless,
                home_policy: w.home() && it.policy(),
                state,
                by_fx: rec.is_some(),
                drift: rec.is_some() && state != "done" && state != "missing",
                updated_since: rec.is_some_and(|r| r.build != build),
            }
        })
        .collect();
    Scan {
        windows_name: w.name(),
        startup: startup::list(&m),
        new_suggestions: new_suggestions(roots),
        restore_points: restore_points_on(),
        admin_ok: crate::win::admin_allowed(),
        unreadable_lists: unreadable_lists(db),
        myths: catalog::MYTHS,
        items,
        windows: w,
    }
}

pub fn scan(db: &Db) -> Scan {
    scan_with(&Roots::real(), db)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch {
        roots: Roots,
        path: String,
    }

    impl Scratch {
        fn new() -> Self {
            let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos();
            let path = format!(r"Software\FXLauncherTest\debloat-{}-{nonce}", std::process::id());
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            let (user, _) = hkcu.create_subkey(format!(r"{path}\U")).unwrap();
            let (machine, _) = hkcu.create_subkey(format!(r"{path}\M")).unwrap();
            Scratch { roots: Roots { user, machine }, path }
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.path);
        }
    }

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn unreadable_backups_stop_changes_instead_of_being_replaced() {
        let s = Scratch::new();
        let db = Db::open_in_memory().unwrap();
        db.set_setting(UNDO_KEY, "{not json").unwrap();
        let mut res = BatchResult::default();
        apply_local(&s.roots, &db, &ids(&["ads.tips"]), "1.1", &mut res);
        assert!(res.done.is_empty() && res.failed.len() == 1, "{res:?}");
        assert_eq!(db.get_setting(UNDO_KEY).unwrap().as_deref(), Some("{not json"));
        assert_eq!(item_state(&s.roots, catalog::item("ads.tips").unwrap()), "windows", "nothing was written");
    }

    #[test]
    fn start_fresh_keeps_the_old_text_and_leaves_good_lists_alone() {
        let db = Db::open_in_memory().unwrap();
        let good = r#"{"Microsoft.BingNews":{"family":"Microsoft.BingNews_8wekyb3d8bbwe","at":1}}"#;
        db.set_setting(apps::REMOVED_KEY, good).unwrap();
        assert!(unreadable_lists(&db).is_empty());
        assert!(start_fresh(&db).unwrap().is_empty(), "nothing to fix, nothing touched");
        assert_eq!(db.get_setting(apps::REMOVED_KEY).unwrap().as_deref(), Some(good));

        db.set_setting(UNDO_KEY, "{not json").unwrap();
        assert_eq!(unreadable_lists(&db), vec!["undo"]);
        let t = crate::models::now_unix();
        assert_eq!(start_fresh(&db).unwrap(), vec!["undo"]);
        assert_eq!(db.get_setting(UNDO_KEY).unwrap(), None);
        let kept = (t..=t + 2).find_map(|s| db.get_setting(&format!("{UNDO_KEY}.unreadable.{s}")).unwrap());
        assert_eq!(kept.as_deref(), Some("{not json"), "old text kept aside");
        assert_eq!(db.get_setting(apps::REMOVED_KEY).unwrap().as_deref(), Some(good), "readable list untouched");
        assert!(unreadable_lists(&db).is_empty());
    }

    #[test]
    fn apply_then_undo_restores_exactly() {
        let s = Scratch::new();
        let db = Db::open_in_memory().unwrap();
        let cdm = catalog::CDM_PATH;
        // One value set to something else, one at target already, the rest missing.
        write_val(&s.roots.user, cdm, "SoftLandingEnabled", &RegVal::Dword(1)).unwrap();
        write_val(&s.roots.user, cdm, "SystemPaneSuggestionsEnabled", &RegVal::Dword(0)).unwrap();
        let mut res = BatchResult::default();
        apply_local(&s.roots, &db, &ids(&["ads.tips"]), "1.1", &mut res);
        assert_eq!(res.done, vec!["ads.tips"], "{res:?}");
        assert_eq!(item_state(&s.roots, catalog::item("ads.tips").unwrap()), "done");
        let rec = load(&db).unwrap();
        let recs = &rec["ads.tips"].recs;
        assert!(!recs.iter().any(|r| r.key().contains("systempanesuggestionsenabled")), "a value already at target gets no backup");
        assert_eq!(recs.len(), catalog::item("ads.tips").unwrap().acts.len() - 1);

        let mut res = BatchResult::default();
        apply_local(&s.roots, &db, &ids(&["ads.tips"]), "1.1", &mut res);
        assert_eq!(res.already, vec!["ads.tips"]);

        let mut res = BatchResult::default();
        undo_local(&s.roots, &db, &ids(&["ads.tips"]), &mut res);
        assert_eq!(res.done, vec!["ads.tips"], "{res:?}");
        assert_eq!(read_val(&s.roots.user, cdm, "SoftLandingEnabled"), Some(RegVal::Dword(1)));
        assert_eq!(read_val(&s.roots.user, cdm, "SystemPaneSuggestionsEnabled"), Some(RegVal::Dword(0)));
        assert_eq!(read_val(&s.roots.user, cdm, "SubscribedContent-338388Enabled"), None, "missing before, deleted again");
        assert!(load(&db).unwrap().is_empty());
    }

    #[test]
    fn delete_and_string_targets_round_trip() {
        let s = Scratch::new();
        let db = Db::open_in_memory().unwrap();
        write_val(&s.roots.user, r"Software\Microsoft\Siuf\Rules", "PeriodInNanoSeconds", &RegVal::Dword(77)).unwrap();
        let loc = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location";
        write_val(&s.roots.user, loc, "Value", &RegVal::Sz("Allow".into())).unwrap();
        let mut res = BatchResult::default();
        apply_local(&s.roots, &db, &ids(&["privacy.feedback", "privacy.location"]), "1.1", &mut res);
        assert_eq!(res.done.len(), 2, "{res:?}");
        assert_eq!(read_val(&s.roots.user, r"Software\Microsoft\Siuf\Rules", "PeriodInNanoSeconds"), None);
        assert_eq!(read_val(&s.roots.user, loc, "Value"), Some(RegVal::Sz("Deny".into())));
        let mut res = BatchResult::default();
        undo_local(&s.roots, &db, &ids(&["privacy.feedback", "privacy.location"]), &mut res);
        assert_eq!(res.done.len(), 2, "{res:?}");
        assert_eq!(read_val(&s.roots.user, r"Software\Microsoft\Siuf\Rules", "PeriodInNanoSeconds"), Some(RegVal::Dword(77)));
        assert_eq!(read_val(&s.roots.user, loc, "Value"), Some(RegVal::Sz("Allow".into())));
    }

    #[test]
    fn drift_keeps_the_first_backup() {
        let s = Scratch::new();
        let db = Db::open_in_memory().unwrap();
        let adv = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
        write_val(&s.roots.user, adv, "ShowSyncProviderNotifications", &RegVal::Dword(1)).unwrap();
        let mut res = BatchResult::default();
        apply_local(&s.roots, &db, &ids(&["ads.explorer"]), "1.1", &mut res);
        // Windows turns it back on with a different value.
        write_val(&s.roots.user, adv, "ShowSyncProviderNotifications", &RegVal::Dword(5)).unwrap();
        assert_eq!(item_state(&s.roots, catalog::item("ads.explorer").unwrap()), "windows");
        let mut res = BatchResult::default();
        apply_local(&s.roots, &db, &ids(&["ads.explorer"]), "1.2", &mut res);
        assert_eq!(res.done, vec!["ads.explorer"]);
        let m = load(&db).unwrap();
        assert_eq!(m["ads.explorer"].build, "1.2");
        let mut res = BatchResult::default();
        undo_local(&s.roots, &db, &ids(&["ads.explorer"]), &mut res);
        assert_eq!(read_val(&s.roots.user, adv, "ShowSyncProviderNotifications"), Some(RegVal::Dword(1)), "the original, not the drifted value");
    }

    #[test]
    fn undo_without_a_record_changes_nothing() {
        let s = Scratch::new();
        let db = Db::open_in_memory().unwrap();
        let mut res = BatchResult::default();
        undo_local(&s.roots, &db, &ids(&["ads.tips"]), &mut res);
        assert_eq!(res.already, vec!["ads.tips"]);
    }

    #[test]
    fn startup_switch_compares_the_low_bit() {
        let c = Change::Reg {
            hive: Hive::User,
            path: "x".into(),
            name: "y".into(),
            to: Some(RegVal::Binary(vec![3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8])),
        };
        assert!(!at_target(&c, &Cur::Reg(None)), "missing means enabled");
        assert!(!at_target(&c, &Cur::Reg(Some(RegVal::Binary(vec![2; 12])))));
        assert!(at_target(&c, &Cur::Reg(Some(RegVal::Binary(vec![7; 12])))));
    }

    #[test]
    fn task_xml_reads_only_the_settings_switch() {
        let on = "<Task><Triggers><BootTrigger><Enabled>false</Enabled></BootTrigger></Triggers><Settings><Enabled>true</Enabled></Settings></Task>";
        let off = "<Task><Settings><MultipleInstancesPolicy>x</MultipleInstancesPolicy><Enabled>false</Enabled></Settings></Task>";
        assert!(task_xml_enabled(on));
        assert!(!task_xml_enabled(off));
        assert!(task_xml_enabled("<Task><Settings></Settings></Task>"), "no Enabled element means enabled");
    }

    /// Read-only: the real scan. `cargo test debloat_scan_smoke -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn debloat_scan_smoke() {
        let db = Db::open_in_memory().unwrap();
        let s = scan(&db);
        println!("{} ({}), restore points {}, new suggestions {}", s.windows_name, s.windows.build_str(), s.restore_points, s.new_suggestions);
        for i in &s.items {
            println!("{:<22} {:<8} admin={} {}", i.id, i.state, i.admin, i.title);
        }
        for e in &s.startup {
            println!("startup {:<8} on={} {} -> {}", e.loc, e.enabled, e.name, e.apply_id);
        }
        for a in apps::list(&db).unwrap() {
            println!("app {} installed={} copy={}", a.name, a.installed, a.copy_on_pc);
        }
    }

    #[test]
    fn unknown_ids_are_refused() {
        assert!(changes("rm -rf", false).is_err());
        assert!(changes("startup-off:nowhere:x", false).is_err());
    }

    #[test]
    fn records_say_when_they_need_admin() {
        let r = Rec::Reg { hive: Hive::User, path: r"Software\Policies\Microsoft\Windows\Explorer".into(), name: "x".into(), prev: None };
        assert!(r.admin());
        let r = Rec::Reg { hive: Hive::User, path: r"Software\Microsoft\Siuf\Rules".into(), name: "x".into(), prev: None };
        assert!(!r.admin());
    }

    #[test]
    fn startup_on_asks_for_admin_only_when_the_machine_switch_is_off() {
        let s = Scratch::new();
        let path = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
        let admin = |s: &Scratch| pending(&s.roots, changes("startup-on:m-run:Some App", false).unwrap()).iter().any(|(c, _)| c.admin());
        // Machine switch on, the user's switch off: only the user's switch changes.
        write_val(&s.roots.machine, path, "Some App", &RegVal::Binary(vec![2; 12])).unwrap();
        write_val(&s.roots.user, path, "Some App", &RegVal::Binary(vec![3; 12])).unwrap();
        assert!(!admin(&s));
        // Machine switch off: that one needs permission.
        write_val(&s.roots.machine, path, "Some App", &RegVal::Binary(vec![3; 12])).unwrap();
        assert!(admin(&s));
    }
}
