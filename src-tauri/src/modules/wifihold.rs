//! W4: the Wi-Fi scan hold. When the player turns it on, and a boosted
//! Standard game starts while internet traffic goes over Wi-Fi, FX asks
//! Windows to pause background network searches on that adapter until the
//! game closes. No admin. Never for Strict games (user decision, 2026-11-30).
//!
//! Windows undoes the hold by itself when FX's handle closes (FX exits or
//! crashes) and when Wi-Fi disconnects. FX also lets go when the last game
//! holding it closes, a Strict game starts (boosted or not), internet traffic moves off that
//! adapter, the read-back shows searches back on, or the player turns the
//! setting off. Once FX lets go it doesn't hold again until the next launch.
//! It never reads the network name.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use anyhow::Result;
use serde_json::{json, Value};
use windows::core::GUID;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WiFi::{
    wlan_intf_opcode_background_scan_enabled, WlanCloseHandle, WlanFreeMemory, WlanOpenHandle, WlanQueryInterface, WlanSetInterface,
};

use super::LaunchHook;
use crate::db::Db;
use crate::interventions::{self, Authorization, Entry, Event, Scope};
use crate::models::{now_unix, Item};

const ACTION: &str = "wifi_scan_hold";
const CHECK_EVERY: Duration = Duration::from_secs(1);

const WHY: (&str, &str, &str) = (
    "You turned on the Wi-Fi scan hold, and this game plays over Wi-Fi.",
    "Windows pauses background network searches while you play. On some Wi-Fi adapters those searches cause regular lag spikes.",
    "Ends when the game closes, a Strict game starts, Wi-Fi disconnects or you turn it off. If FX closes, Windows ends it by itself.",
);
const SKIP_EXPECTED: &str = "Wi-Fi searches carry on as usual.";
const NOTHING: &str = "Nothing to undo.";

/// A WLAN client handle. Closing it ends the hold.
struct Handle(HANDLE);
// SAFETY: a WLAN client handle is a plain value Windows accepts from any thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { WlanCloseHandle(self.0, None) };
    }
}

struct Held {
    /// Shared with the watcher so it can check without holding the lock.
    handle: Arc<Handle>,
    guid: GUID,
    /// Games sharing the hold; it ends when the last one closes.
    items: Vec<i64>,
    gen: u64,
}

struct State {
    held: Option<Held>,
    gen: u64,
    /// Strict games launched from FX that may still be running. One FX can't
    /// follow stays here until FX restarts.
    strict: Vec<i64>,
    /// Games FX couldn't follow after launch (their exit step came at once).
    untracked: Vec<i64>,
    /// Holds FX let go of mid-game: (item, when, why). Logged when the game
    /// closes, with the time it happened.
    lapsed: Vec<(i64, i64, &'static str)>,
}

static STATE: Mutex<State> = Mutex::new(State { held: None, gen: 0, strict: Vec::new(), untracked: Vec::new(), lapsed: Vec::new() });
/// The hold is on and was read back within the last second or so.
static HELD: AtomicBool = AtomicBool::new(false);
/// Windows refused the hold: don't try again until FX restarts.
static REFUSED: AtomicBool = AtomicBool::new(false);
/// FX is closing: reverts now are FX's exit, not the game's.
static EXITING: AtomicBool = AtomicBool::new(false);
/// One launch at a time decides and applies, so two launches never open two
/// handles. Never taken while STATE is locked.
static LAUNCH: Mutex<()> = Mutex::new(());

// Rule: no Wi-Fi call runs while STATE is locked (they can stall), and a
// handle taken out of STATE is dropped only after the lock is released.
fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// This run of FX, so a revert replayed after a crash can tell its hold is gone.
fn run_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| format!("{}-{}", std::process::id(), now_unix()))
}

/// Whether the hold is on right now for this game (session record, live card).
pub fn held_for(item: i64) -> bool {
    HELD.load(Ordering::Relaxed) && state().held.as_ref().is_some_and(|h| h.items.contains(&item))
}

/// FX is closing; called before the exit-time reverts.
pub fn fx_exiting() {
    EXITING.store(true, Ordering::Relaxed);
}

/// Every launch from FX, boosted or not, before the launch hooks run. A Strict
/// game is remembered until it closes, and ends any hold at once.
pub fn game_starting(item: &Item) {
    if crate::compat::assess(item).allows_user_commands() {
        return;
    }
    let ended = {
        let mut st = state();
        st.strict.push(item.id);
        let h = st.held.take();
        if let Some(h) = &h {
            HELD.store(false, Ordering::Relaxed);
            let at = now_unix();
            st.lapsed.extend(h.items.iter().map(|&i| (i, at, "A Strict game started, so FX let go.")));
        }
        h
    };
    drop(ended);
}

/// Every launch from FX, once the game closed (`tracked`) or FX lost track of
/// it. Runs before the launch hooks' exit step. A Strict game FX lost track of
/// stays counted as running until FX restarts.
pub fn game_ended(item: i64, tracked: bool) {
    let mut st = state();
    st.untracked.retain(|&i| i != item);
    if tracked {
        if let Some(p) = st.strict.iter().position(|&i| i == item) {
            st.strict.remove(p);
        }
    } else {
        st.untracked.push(item);
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Plan {
    /// The setting is off, or the game isn't boosted.
    Off,
    /// A Strict game: skipped by policy.
    SkipStrict,
    Skip(&'static str),
    /// Already held for another game: share it.
    Join,
    /// Try to hold (if internet traffic goes over Wi-Fi).
    Apply,
}

struct Facts {
    setting: bool,
    boosted: bool,
    strict: bool,
    strict_running: bool,
    refused: bool,
    held: bool,
}

impl Facts {
    fn now(st: &State, setting: bool, item: &Item) -> Self {
        Facts {
            setting,
            boosted: item.optimize_on_launch,
            strict: st.strict.contains(&item.id),
            strict_running: st.strict.iter().any(|&i| i != item.id),
            refused: REFUSED.load(Ordering::Relaxed),
            held: st.held.is_some(),
        }
    }
}

fn plan(f: &Facts) -> Plan {
    if !f.setting || !f.boosted {
        Plan::Off
    } else if f.strict {
        Plan::SkipStrict
    } else if f.strict_running {
        Plan::Skip("A Strict game (one with anti-cheat) is running, so FX leaves Wi-Fi alone. If FX couldn't follow that game, this lasts until FX restarts.")
    } else if f.refused {
        Plan::Skip("Windows refused the hold earlier, so FX won't try again until it restarts.")
    } else if f.held {
        Plan::Join
    } else {
        Plan::Apply
    }
}

/// Whether background searches are on for the adapter; None if unreadable.
fn scans_enabled(handle: HANDLE, guid: &GUID) -> Option<bool> {
    let (mut size, mut data) = (0u32, std::ptr::null_mut::<c_void>());
    let code = unsafe { WlanQueryInterface(handle, guid, wlan_intf_opcode_background_scan_enabled, None, &mut size, &mut data, None) };
    if code != 0 || data.is_null() {
        return None;
    }
    let on = (size as usize >= size_of::<i32>()).then(|| unsafe { (data as *const i32).read_unaligned() } != 0);
    unsafe { WlanFreeMemory(data) };
    on
}

enum ApplyError {
    /// Not possible right now; try again next launch.
    NotNow(&'static str),
    /// Windows said no: don't try again this run.
    Refused(String),
}

/// Finds the Wi-Fi adapter internet traffic uses and pauses its searches.
fn apply() -> std::result::Result<(Handle, GUID), ApplyError> {
    let Some(guid) = crate::wifi::route_guid() else {
        return Err(ApplyError::NotNow("Internet traffic isn't going over Wi-Fi right now."));
    };
    let (mut ver, mut h) = (0u32, HANDLE::default());
    if unsafe { WlanOpenHandle(2, None, &mut ver, &mut h) } != 0 {
        return Err(ApplyError::NotNow("The Windows Wi-Fi service didn't answer."));
    }
    let handle = Handle(h);
    if !crate::wifi::connected_quiet(h, &guid) {
        return Err(ApplyError::NotNow("Wi-Fi isn't connected."));
    }
    let off: i32 = 0;
    let code = unsafe {
        WlanSetInterface(h, &guid, wlan_intf_opcode_background_scan_enabled, size_of::<i32>() as u32, &off as *const i32 as *const c_void, None)
    };
    if code != 0 {
        return Err(ApplyError::Refused(format!("Windows refused (error {code}).")));
    }
    match scans_enabled(h, &guid) {
        Some(false) => Ok((handle, guid)),
        Some(true) => Err(ApplyError::Refused("Windows didn't keep the setting.".into())),
        None => Err(ApplyError::NotNow("FX couldn't read the setting back.")),
    }
}

/// Why the hold should end now, or None while it's fine.
fn check(handle: &Handle, guid: GUID) -> Option<&'static str> {
    if crate::wifi::route_guid() != Some(guid) {
        return Some("Internet traffic moved off this Wi-Fi adapter, so FX let go.");
    }
    if !crate::wifi::connected_quiet(handle.0, &guid) {
        return Some("Wi-Fi disconnected. Windows turns searches back on by itself, and FX doesn't hold them again until the next launch.");
    }
    match scans_enabled(handle.0, &guid) {
        Some(false) => None,
        Some(true) => Some("Windows turned background searches back on, so FX let go."),
        None => Some("FX couldn't read the setting back, so it let go."),
    }
}

/// Checks the hold once a second until it ends or a newer one replaces it.
fn watch(gen: u64) {
    loop {
        std::thread::sleep(CHECK_EVERY);
        let Some((handle, guid)) = state().held.as_ref().filter(|h| h.gen == gen).map(|h| (h.handle.clone(), h.guid)) else { return };
        let why = check(&handle, guid);
        let ended = {
            let mut st = state();
            if st.held.as_ref().is_none_or(|h| h.gen != gen) {
                return;
            }
            let Some(why) = why else {
                HELD.store(true, Ordering::Relaxed);
                continue;
            };
            HELD.store(false, Ordering::Relaxed);
            let h = st.held.take();
            let at = now_unix();
            if let Some(h) = &h {
                st.lapsed.extend(h.items.iter().map(|&i| (i, at, why)));
            }
            h
        };
        // Dropping the last copy of the handle closes it, which ends the hold.
        drop(ended);
        drop(handle);
        return;
    }
}

fn entry(event: Event, auth: Authorization, item: i64) -> Entry {
    Entry::new(ACTION, event, Scope::Session, auth).item(item)
}

/// The kill switch: ends the hold now (the player turned the setting off).
pub fn turn_off(db: &Db) {
    let h = {
        let mut st = state();
        HELD.store(false, Ordering::Relaxed);
        st.held.take()
    };
    let Some(h) = h else { return };
    let items = h.items.clone();
    drop(h);
    for i in items {
        interventions::log(db, entry(Event::Reverted, Authorization::Setting, i).why(WHY.0, WHY.1, WHY.2).outcome("You turned the Wi-Fi scan hold off. Searches are back on."));
    }
}

/// Where a closing game stood in the hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Close {
    /// The hold had already ended (and was logged then): nothing to say.
    Gone,
    /// Other games still share the hold.
    Shared,
    /// The last game holding it: the hold ends now.
    Last,
}

/// The Changes line for a game leaving the hold, if any.
fn close_note(close: Close, fx_exiting: bool, untracked: bool) -> Option<&'static str> {
    match close {
        Close::Gone => None,
        _ if fx_exiting => Some("FX closed, so it let go. Searches are back on."),
        Close::Shared if untracked => Some("FX can't tell when this game closes, so it stopped counting it. The hold carries on for another game."),
        Close::Shared => Some("This game closed. The hold carries on for another game that is still running."),
        Close::Last if untracked => Some("FX can't tell when this game closes, so it let go straight away. Searches are back on."),
        Close::Last => Some("The game closed. Searches are back on."),
    }
}

pub struct ScanHold;

impl LaunchHook for ScanHold {
    fn id(&self) -> &'static str {
        "wifi_hold"
    }

    fn on_before_launch(&self, db: &Db, item: &Item) -> Result<Value> {
        let setting = || super::optimizer::load_config(db).wifi_scan_hold;
        let mut out = json!({ "item": item.id, "run": run_id() });
        let mut logs = Vec::new();
        let applied = |outcome: &str| entry(Event::Applied, Authorization::Setting, item.id).why(WHY.0, WHY.1, WHY.2).outcome(outcome);
        let mut spare = None;
        let _one = LAUNCH.lock().unwrap_or_else(|e| e.into_inner());
        let first = plan(&Facts::now(&state(), setting(), item));
        let mut st;
        let p = if first == Plan::Apply {
            // The Wi-Fi calls run unlocked; then decide again, as the setting
            // or a Strict launch may have changed meanwhile. The setting is
            // read under the lock, so a kill switch can't slip in between.
            let made = apply();
            st = state();
            match made {
                Ok((handle, guid)) => match plan(&Facts::now(&st, setting(), item)) {
                    Plan::Apply => {
                        st.gen += 1;
                        let gen = st.gen;
                        st.held = Some(Held { handle: Arc::new(handle), guid, items: vec![item.id], gen });
                        HELD.store(true, Ordering::Relaxed);
                        std::thread::spawn(move || watch(gen));
                        out["hold"] = json!(true);
                        logs.push(applied("Background Wi-Fi searches paused."));
                        Plan::Off
                    }
                    other => {
                        spare = Some(handle);
                        other
                    }
                },
                Err(ApplyError::NotNow(why)) => Plan::Skip(why),
                Err(ApplyError::Refused(msg)) => {
                    REFUSED.store(true, Ordering::Relaxed);
                    logs.push(
                        entry(Event::Failed, Authorization::Setting, item.id)
                            .why(WHY.0, SKIP_EXPECTED, NOTHING)
                            .outcome(format!("{msg} FX won't try again until it restarts.")),
                    );
                    Plan::Off
                }
            }
        } else {
            st = state();
            plan(&Facts::now(&st, setting(), item))
        };
        let strict_skip = p == Plan::SkipStrict;
        match p {
            // SkipStrict is logged below: its reason needs a folder scan.
            Plan::Off | Plan::Apply | Plan::SkipStrict => {}
            Plan::Skip(why) => logs.push(entry(Event::Skipped, Authorization::Setting, item.id).why(why, SKIP_EXPECTED, NOTHING)),
            Plan::Join => {
                if let Some(h) = st.held.as_mut() {
                    h.items.push(item.id);
                    out["hold"] = json!(true);
                    logs.push(applied("Already on for another game; this one shares it."));
                }
            }
        }
        drop(st);
        drop(spare);
        if strict_skip {
            logs.push(entry(Event::Skipped, Authorization::Policy, item.id).why(&crate::compat::assess(item).reason, SKIP_EXPECTED, NOTHING));
        }
        for e in logs {
            interventions::log(db, e);
        }
        Ok(out)
    }

    fn on_after_exit(&self, db: &Db, _item: Option<&Item>, state_v: &Value) -> Result<()> {
        let Some(id) = state_v.get("item").and_then(Value::as_i64) else { return Ok(()) };
        if state_v.get("hold").and_then(Value::as_bool) != Some(true) {
            return Ok(());
        }
        let this_run = state_v.get("run").and_then(Value::as_str) == Some(run_id());
        let reverted = |outcome: &str| entry(Event::Reverted, Authorization::Setting, id).why(WHY.0, WHY.1, WHY.2).outcome(outcome);
        let mut logs = Vec::new();
        let mut ended = None;
        {
            let mut st = state();
            let mut lapsed = false;
            st.lapsed.retain(|&(i, at, why)| {
                if i != id {
                    return true;
                }
                lapsed = true;
                let mut e = reverted(why);
                e.at = at;
                logs.push(e);
                false
            });
            let untracked = st.untracked.contains(&id);
            st.untracked.retain(|&i| i != id);
            if !this_run {
                // FX closed mid-game: its handle closed, so Windows already ended the hold.
                logs.push(reverted("FX closed while the game ran, so Windows turned searches back on by itself."));
            } else if !lapsed {
                let mut close = Close::Gone;
                if let Some(h) = st.held.as_mut() {
                    if let Some(p) = h.items.iter().position(|&i| i == id) {
                        h.items.remove(p);
                        close = if h.items.is_empty() { Close::Last } else { Close::Shared };
                    }
                }
                if close == Close::Last {
                    HELD.store(false, Ordering::Relaxed);
                    ended = st.held.take();
                }
                if let Some(note) = close_note(close, EXITING.load(Ordering::Relaxed), untracked) {
                    logs.push(reverted(note));
                }
            }
        }
        drop(ended);
        for e in logs {
            interventions::log(db, e);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts { setting: true, boosted: true, strict: false, strict_running: false, refused: false, held: false }
    }

    #[test]
    fn holds_only_for_boosted_standard_games_on_wifi() {
        assert_eq!(plan(&facts()), Plan::Apply);
        assert_eq!(plan(&Facts { setting: false, ..facts() }), Plan::Off);
        assert_eq!(plan(&Facts { boosted: false, ..facts() }), Plan::Off);
        assert_eq!(plan(&Facts { strict: true, ..facts() }), Plan::SkipStrict);
        assert!(matches!(plan(&Facts { strict_running: true, ..facts() }), Plan::Skip(_)));
        assert!(matches!(plan(&Facts { refused: true, ..facts() }), Plan::Skip(_)));
        assert_eq!(plan(&Facts { held: true, ..facts() }), Plan::Join);
        // A Strict game never joins a hold, and nothing joins while one runs.
        assert_eq!(plan(&Facts { strict: true, held: true, ..facts() }), Plan::SkipStrict);
        assert!(matches!(plan(&Facts { strict_running: true, held: true, ..facts() }), Plan::Skip(_)));
    }

    #[test]
    fn a_closing_game_is_logged_only_while_it_was_in_the_hold() {
        // Already ended (kill switch, Strict start, lapse): logged then, not again.
        for (exiting, untracked) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(close_note(Close::Gone, exiting, untracked), None);
        }
        assert!(close_note(Close::Shared, false, false).unwrap().contains("carries on"));
        assert!(close_note(Close::Last, false, false).unwrap().starts_with("The game closed"));
        assert!(close_note(Close::Last, false, true).unwrap().contains("can't tell"));
        // FX closing ends every share, so none of them says the hold carries on.
        assert!(close_note(Close::Shared, true, false).unwrap().starts_with("FX closed"));
        assert!(close_note(Close::Last, true, true).unwrap().starts_with("FX closed"));
    }

    /// Run at medium integrity while internet traffic goes over Wi-Fi:
    /// `cargo test --no-default-features live_hold -- --ignored --nocapture`
    #[test]
    #[ignore = "changes a Wi-Fi setting for a moment"]
    fn live_hold_reads_back_from_another_handle_and_ends_on_close() {
        let Some(guid) = crate::wifi::route_guid() else {
            eprintln!("Not on Wi-Fi: nothing checked.");
            return;
        };
        let (mut ver, mut other) = (0u32, HANDLE::default());
        assert_eq!(unsafe { WlanOpenHandle(2, None, &mut ver, &mut other) }, 0);
        let other = Handle(other);
        let held = match apply() {
            Ok((h, g)) => {
                assert_eq!(g, guid);
                h
            }
            Err(ApplyError::NotNow(w)) => panic!("not now: {w}"),
            Err(ApplyError::Refused(w)) => panic!("refused: {w}"),
        };
        assert_eq!(scans_enabled(other.0, &guid), Some(false), "another handle sees the hold");
        drop(held);
        assert_eq!(scans_enabled(other.0, &guid), Some(true), "closing the handle ends it");
    }
}
