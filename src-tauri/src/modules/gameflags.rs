//! Per-game Windows compatibility flags. One for now: fullscreen
//! optimizations off, the same as the box in the game's Properties
//! (a `DISABLEDXMAXIMIZEDWINDOWEDMODE` token in the user's AppCompatFlags
//! Layers value for the game's program file).
//!
//! The game's files are never touched or read: only the user's registry
//! value named after its path. Undo gives back exactly what was there, and
//! leaves alone any other flag the user or Windows set.

use std::collections::BTreeMap;

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE};
use winreg::RegKey;

use crate::db::Db;
use crate::models::{now_unix, Item};
use crate::modules::health::{is_unsupported, read_val, write_val, RegVal};

const LAYERS: &str = r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";
const TOKEN: &str = "DISABLEDXMAXIMIZEDWINDOWEDMODE";
const UNDO_KEY: &str = "module.gameflags.undo";

static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Record {
    /// The value's name: the game's program path when FX changed it.
    name: String,
    /// What was there before (None: no value).
    prev: Option<String>,
    /// What FX wrote.
    wrote: String,
    at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FsoState {
    /// FX knows the game's program file, so the switch can be offered.
    pub eligible: bool,
    /// Fullscreen optimizations are off for this game (by anyone).
    pub off: bool,
    /// FX turned them off and can turn them back on.
    pub by_fx: bool,
}

fn load(db: &Db) -> Result<BTreeMap<String, Record>> {
    match db.get_setting(UNDO_KEY)? {
        None => Ok(BTreeMap::new()),
        Some(s) => serde_json::from_str(&s).map_err(|e| anyhow!("FX's list of game settings to undo can't be read ({e})")),
    }
}

fn save(db: &Db, m: &BTreeMap<String, Record>) -> Result<()> {
    if m.is_empty() {
        db.delete_setting(UNDO_KEY)
    } else {
        db.set_setting(UNDO_KEY, &serde_json::to_string(m)?)
    }
}

fn key(item_id: i64) -> String {
    format!("fso:{item_id}")
}

/// The game's program file, when FX knows it: a game whose path ends in .exe
/// and exists. Windows names the value with backslashes.
pub fn exe_of(item: &Item) -> Option<String> {
    (item.kind == "game")
        .then(|| item.path.as_ref().map(|p| p.replace('/', "\\")))
        .flatten()
        .filter(|p| p.to_ascii_lowercase().ends_with(".exe") && std::path::Path::new(p).is_file())
}

fn has_token(v: &str) -> bool {
    v.split_whitespace().any(|t| t.eq_ignore_ascii_case(TOKEN))
}

/// The value with the token added, or None when it's already there.
fn merge(prev: Option<&str>) -> Option<String> {
    match prev.map(str::trim) {
        Some(p) if has_token(p) => None,
        None | Some("") => Some(format!("~ {TOKEN}")),
        Some(p) => Some(format!("{p} {TOKEN}")),
    }
}

/// The value with every copy of the token taken out.
fn strip(cur: &str) -> String {
    cur.split_whitespace().filter(|t| !t.eq_ignore_ascii_case(TOKEN)).collect::<Vec<_>>().join(" ")
}

/// Reads the Layers value. Err: a value FX won't touch (not a string).
fn read(base: &RegKey, name: &str) -> Result<Option<String>> {
    match read_val(base, LAYERS, name) {
        None => Ok(None),
        Some(v) if is_unsupported(&v) => Err(anyhow!("Windows keeps this game's compatibility settings in a form FX doesn't change")),
        Some(RegVal::Sz(s)) => Ok(Some(s)),
        Some(_) => Err(anyhow!("Windows keeps this game's compatibility settings in a form FX doesn't change")),
    }
}

fn delete(base: &RegKey, name: &str) -> Result<()> {
    match base.open_subkey_with_flags(LAYERS, KEY_SET_VALUE) {
        Ok(k) => match k.delete_value(name) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        },
        Err(_) => Ok(()),
    }
}

fn off_in(base: &RegKey, name: &str) -> bool {
    read(base, name).ok().flatten().is_some_and(|v| has_token(&v))
}

pub fn state(db: &Db, item: &Item) -> FsoState {
    let by_fx = load(db).is_ok_and(|m| m.contains_key(&key(item.id)));
    let Some(exe) = exe_of(item) else {
        return FsoState { eligible: false, off: false, by_fx };
    };
    let off = off_in(&RegKey::predef(HKEY_CURRENT_USER), &exe) || off_in(&RegKey::predef(HKEY_LOCAL_MACHINE), &exe);
    FsoState { eligible: true, off, by_fx }
}

/// FX turned fullscreen optimizations off for this game and hasn't undone it.
pub fn in_effect(db: &Db, item_id: i64) -> bool {
    load(db).is_ok_and(|m| m.contains_key(&key(item_id)))
}

/// What turning it off did.
#[derive(Debug, PartialEq)]
pub enum Applied {
    Done,
    /// Already off, and not by FX: nothing changed, nothing to undo.
    Already,
}

pub fn turn_off(db: &Db, item: &Item) -> Result<Applied> {
    turn_off_in(&RegKey::predef(HKEY_CURRENT_USER), &RegKey::predef(HKEY_LOCAL_MACHINE), db, item.id, exe_of(item).as_deref())
}

fn turn_off_in(user: &RegKey, machine: &RegKey, db: &Db, item_id: i64, exe: Option<&str>) -> Result<Applied> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let exe = exe.ok_or_else(|| anyhow!("FX doesn't know this game's program file"))?;
    let mut m = load(db)?;
    // The game's program file changed since (another version): put the old
    // one back first, so no flag is left behind without an Undo.
    if m.get(&key(item_id)).is_some_and(|r| !r.name.eq_ignore_ascii_case(exe)) {
        undo_locked(user, db, item_id)?;
        m = load(db)?;
    }
    let prev = read(user, exe)?;
    if m.contains_key(&key(item_id)) {
        if prev.as_deref().is_some_and(has_token) {
            return Ok(Applied::Done);
        }
        // Turned back on outside FX since: what's there now is the new "before".
        m.remove(&key(item_id));
        save(db, &m)?;
    }
    let Some(wrote) = merge(prev.as_deref()).filter(|_| !off_in(machine, exe)) else {
        return Ok(Applied::Already);
    };
    // Save the backup before anything is written.
    m.insert(key(item_id), Record { name: exe.to_string(), prev: prev.clone(), wrote: wrote.clone(), at: now_unix() });
    save(db, &m)?;
    if let Err(e) = write_val(user, LAYERS, exe, &RegVal::Sz(wrote)) {
        m.remove(&key(item_id));
        let _ = save(db, &m);
        return Err(e);
    }
    Ok(Applied::Done)
}

/// Puts back what was there before FX. Ok(false): FX had nothing to undo.
pub fn undo(db: &Db, item_id: i64) -> Result<bool> {
    undo_in(&RegKey::predef(HKEY_CURRENT_USER), db, item_id)
}

fn undo_in(user: &RegKey, db: &Db, item_id: i64) -> Result<bool> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    undo_locked(user, db, item_id)
}

fn undo_locked(user: &RegKey, db: &Db, item_id: i64) -> Result<bool> {
    let mut m = load(db)?;
    let Some(r) = m.get(&key(item_id)).cloned() else { return Ok(false) };
    // A value that's no longer a string isn't the one FX wrote: leave it.
    let cur = read(user, &r.name).unwrap_or(None);
    match cur {
        // Gone, or someone already took FX's flag out: nothing to put back.
        None => {}
        Some(c) if !has_token(&c) => {}
        // Untouched since: exactly what was there.
        Some(c) if c == r.wrote => match &r.prev {
            Some(p) => write_val(user, LAYERS, &r.name, &RegVal::Sz(p.clone()))?,
            None => delete(user, &r.name)?,
        },
        // Changed since (another flag added): take out only FX's flag.
        Some(c) => {
            let left = strip(&c);
            if r.prev.is_none() && (left.is_empty() || left == "~") {
                delete(user, &r.name)?;
            } else {
                write_val(user, LAYERS, &r.name, &RegVal::Sz(left))?;
            }
        }
    }
    m.remove(&key(item_id));
    save(db, &m)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_adds_the_flag_once() {
        assert_eq!(merge(None).as_deref(), Some("~ DISABLEDXMAXIMIZEDWINDOWEDMODE"));
        assert_eq!(merge(Some("")).as_deref(), Some("~ DISABLEDXMAXIMIZEDWINDOWEDMODE"));
        assert_eq!(merge(Some("~ RUNASADMIN")).as_deref(), Some("~ RUNASADMIN DISABLEDXMAXIMIZEDWINDOWEDMODE"));
        assert_eq!(merge(Some("~ disabledxmaximizedwindowedmode")), None);
    }

    #[test]
    fn strip_takes_out_only_the_flag() {
        assert_eq!(strip("~ RUNASADMIN DISABLEDXMAXIMIZEDWINDOWEDMODE HIGHDPIAWARE"), "~ RUNASADMIN HIGHDPIAWARE");
        assert_eq!(strip("~ DISABLEDXMAXIMIZEDWINDOWEDMODE"), "~");
    }

    struct Scratch {
        path: String,
        user: RegKey,
        machine: RegKey,
    }

    impl Scratch {
        fn new() -> Self {
            let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos();
            let path = format!(r"Software\FXLauncherTest\gameflags-{}-{nonce}", std::process::id());
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            let (user, _) = hkcu.create_subkey(format!(r"{path}\U")).unwrap();
            let (machine, _) = hkcu.create_subkey(format!(r"{path}\M")).unwrap();
            Scratch { path, user, machine }
        }
        fn get(&self) -> Option<String> {
            read(&self.user, EXE).unwrap()
        }
        fn set(&self, v: &str) {
            write_val(&self.user, LAYERS, EXE, &RegVal::Sz(v.into())).unwrap();
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.path);
        }
    }

    const EXE: &str = r"C:\Games\Old Game\game.exe";

    #[test]
    fn no_value_before_means_none_after() {
        let s = Scratch::new();
        let db = Db::open_in_memory().unwrap();
        assert_eq!(turn_off_in(&s.user, &s.machine, &db, 1, Some(EXE)).unwrap(), Applied::Done);
        assert_eq!(s.get().as_deref(), Some("~ DISABLEDXMAXIMIZEDWINDOWEDMODE"));
        assert!(in_effect(&db, 1));
        assert!(undo_in(&s.user, &db, 1).unwrap());
        assert_eq!(s.get(), None);
        assert!(!in_effect(&db, 1));
        assert!(!undo_in(&s.user, &db, 1).unwrap(), "nothing left to undo");
    }

    #[test]
    fn other_flags_are_kept_and_an_empty_value_stays_empty() {
        let s = Scratch::new();
        let db = Db::open_in_memory().unwrap();
        s.set("~ RUNASADMIN");
        turn_off_in(&s.user, &s.machine, &db, 1, Some(EXE)).unwrap();
        assert_eq!(s.get().as_deref(), Some("~ RUNASADMIN DISABLEDXMAXIMIZEDWINDOWEDMODE"));
        undo_in(&s.user, &db, 1).unwrap();
        assert_eq!(s.get().as_deref(), Some("~ RUNASADMIN"));

        s.set("");
        turn_off_in(&s.user, &s.machine, &db, 1, Some(EXE)).unwrap();
        undo_in(&s.user, &db, 1).unwrap();
        assert_eq!(s.get().as_deref(), Some(""), "an empty value is put back, not deleted");
    }

    #[test]
    fn a_flag_added_since_survives_undo() {
        let s = Scratch::new();
        let db = Db::open_in_memory().unwrap();
        turn_off_in(&s.user, &s.machine, &db, 1, Some(EXE)).unwrap();
        s.set("~ DISABLEDXMAXIMIZEDWINDOWEDMODE HIGHDPIAWARE");
        undo_in(&s.user, &db, 1).unwrap();
        assert_eq!(s.get().as_deref(), Some("~ HIGHDPIAWARE"));
    }

    #[test]
    fn already_off_is_left_alone_and_not_recorded() {
        let s = Scratch::new();
        let db = Db::open_in_memory().unwrap();
        s.set("~ DISABLEDXMAXIMIZEDWINDOWEDMODE");
        assert_eq!(turn_off_in(&s.user, &s.machine, &db, 1, Some(EXE)).unwrap(), Applied::Already);
        assert!(!in_effect(&db, 1));
        // Off for every account counts too.
        let s = Scratch::new();
        write_val(&s.machine, LAYERS, EXE, &RegVal::Sz("~ DISABLEDXMAXIMIZEDWINDOWEDMODE".into())).unwrap();
        assert_eq!(turn_off_in(&s.user, &s.machine, &db, 1, Some(EXE)).unwrap(), Applied::Already);
        assert_eq!(s.get(), None);
    }

    #[test]
    fn turned_back_on_outside_fx_then_off_again_backs_up_the_new_value() {
        let s = Scratch::new();
        let db = Db::open_in_memory().unwrap();
        turn_off_in(&s.user, &s.machine, &db, 1, Some(EXE)).unwrap();
        s.set("~ RUNASADMIN");
        assert_eq!(turn_off_in(&s.user, &s.machine, &db, 1, Some(EXE)).unwrap(), Applied::Done);
        undo_in(&s.user, &db, 1).unwrap();
        assert_eq!(s.get().as_deref(), Some("~ RUNASADMIN"));
    }

    #[test]
    fn a_new_program_file_puts_the_old_one_back_first() {
        let s = Scratch::new();
        let db = Db::open_in_memory().unwrap();
        let other = r"C:\Games\Old Game\classic\game.exe";
        turn_off_in(&s.user, &s.machine, &db, 1, Some(EXE)).unwrap();
        turn_off_in(&s.user, &s.machine, &db, 1, Some(other)).unwrap();
        assert_eq!(s.get(), None, "the old program file is back as it was");
        assert_eq!(read(&s.user, other).unwrap().as_deref(), Some("~ DISABLEDXMAXIMIZEDWINDOWEDMODE"));
        undo_in(&s.user, &db, 1).unwrap();
        assert_eq!(read(&s.user, other).unwrap(), None);
    }

    #[test]
    fn a_value_changed_to_another_type_drops_the_record() {
        let s = Scratch::new();
        let db = Db::open_in_memory().unwrap();
        turn_off_in(&s.user, &s.machine, &db, 1, Some(EXE)).unwrap();
        write_val(&s.user, LAYERS, EXE, &RegVal::Dword(1)).unwrap();
        assert!(undo_in(&s.user, &db, 1).unwrap());
        assert!(!in_effect(&db, 1));
        assert_eq!(read_val(&s.user, LAYERS, EXE), Some(RegVal::Dword(1)), "left alone");
    }

    #[test]
    fn removed_by_someone_else_just_drops_the_record() {
        let s = Scratch::new();
        let db = Db::open_in_memory().unwrap();
        turn_off_in(&s.user, &s.machine, &db, 1, Some(EXE)).unwrap();
        delete(&s.user, EXE).unwrap();
        assert!(undo_in(&s.user, &db, 1).unwrap());
        assert_eq!(s.get(), None);
        assert!(!in_effect(&db, 1));
    }

    #[test]
    fn non_string_values_and_unknown_programs_are_refused() {
        let s = Scratch::new();
        let db = Db::open_in_memory().unwrap();
        write_val(&s.user, LAYERS, EXE, &RegVal::Dword(1)).unwrap();
        assert!(turn_off_in(&s.user, &s.machine, &db, 1, Some(EXE)).is_err());
        assert!(!in_effect(&db, 1));
        assert!(turn_off_in(&s.user, &s.machine, &db, 2, None).is_err());
    }
}
