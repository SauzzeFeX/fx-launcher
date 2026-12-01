//! Tauri commands for "Free up space". Every clean is logged in the
//! intervention log, one row per item, without file paths.

use tauri::{AppHandle, Emitter, Manager, State};

use super::map::{self, Status, View, MAPS};
use super::{catalog, Fence, Outcome, Report};
use crate::interventions::{self, Authorization, Entry, Event, Scope};
use crate::modules::{jobs, perfcheck};
use crate::AppState;

type CmdResult<T> = Result<T, String>;

const BUSY: &str = "A bottleneck check is running. Cleaning waits until it finishes so it doesn't spoil the measurement.";

fn game_running(state: &AppState) -> bool {
    state.running.lock().map(|r| !r.is_empty()).unwrap_or(true)
}

#[tauri::command]
pub async fn space_measure(state: State<'_, AppState>) -> CmdResult<Report> {
    let db = state.db.clone();
    let playing = game_running(&state);
    tauri::async_runtime::spawn_blocking(move || super::measure_all(&Fence::build(&db), playing)).await.map_err(|e| e.to_string())
}

fn log(db: &crate::db::Db, o: &Outcome) {
    let t = catalog::target(&o.id);
    let rollback = match t {
        Some(t) if t.rebuilt => "Can't be undone. Windows and your apps make these files again when they need them.",
        _ => "Can't be undone.",
    };
    let expected = t.map_or("", |t| t.after);
    // An id FX doesn't know is whatever the caller sent: it never reaches the log.
    let (action, title) = match t {
        Some(_) => (format!("space:{}", o.id), o.title.as_str()),
        None => ("space:unknown".to_string(), "an item FX doesn't know"),
    };
    let e = Entry::new(&action, if o.ok { Event::Applied } else { Event::Failed }, Scope::Persistent, Authorization::Click)
        .why(&format!("You chose: {title}."), expected, rollback)
        .outcome(o.message.clone());
    interventions::log(db, e);
}

#[tauri::command]
pub async fn space_clean(state: State<'_, AppState>, ids: Vec<String>) -> CmdResult<Vec<Outcome>> {
    if perfcheck::is_active() {
        return Err(BUSY.into());
    }
    let db = state.db.clone();
    let playing = game_running(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let out = super::clean_ids(&Fence::build(&db), &ids, playing)?;
        for o in &out {
            log(&db, o);
        }
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e: &str| e.to_string())
}

const MAP_BUSY: &str = "A bottleneck check is running. Map the drive once it finishes, so the scan doesn't spoil the measurement.";
const MAP_GAME: &str = "Close your game first: a scan reads the whole drive and would slow the game down.";

/// Why a scan should stop now, checked four times a second while it runs.
fn halt(app: &AppHandle) -> Option<&'static str> {
    if perfcheck::is_active() {
        return Some(map::HALT_CHECK);
    }
    game_running(&app.state::<AppState>()).then_some(map::HALT_GAME)
}

/// Starts mapping `drive` (such as `C:`) and returns the scan's id at once;
/// progress and the end come as `space-scan` events.
#[tauri::command]
pub async fn space_scan_start(app: AppHandle, state: State<'_, AppState>, drive: String) -> CmdResult<u64> {
    if perfcheck::is_active() {
        return Err(MAP_BUSY.into());
    }
    if game_running(&state) {
        return Err(MAP_GAME.into());
    }
    // The speed test and the PC speed check share this slot. A scan already
    // running is refused by `MAPS.start` with its own message.
    let claim = match jobs::claim(jobs::Kind::Map) {
        Ok(c) => Some(c),
        Err(_) if jobs::current() == Some(jobs::Kind::Map) => None,
        Err(why) => return Err(why.into()),
    };
    let db = state.db.clone();
    let job = tauri::async_runtime::spawn_blocking(move || map::job(&db, &drive)).await.map_err(|e| e.to_string())??;
    let (a, b) = (app.clone(), app);
    // The claim lives in the halt closure, which the scan thread owns and drops when it ends.
    Ok(MAPS.start(job, move |s| drop(a.emit("space-scan", s)), move || {
        let _held = &claim;
        halt(&b)
    })?)
}

#[tauri::command]
pub fn space_scan_cancel() {
    MAPS.cancel();
}

/// Where the map stands, for a page that opens after a scan started.
#[tauri::command]
pub fn space_scan_status() -> Status {
    MAPS.status()
}

#[tauri::command]
pub async fn space_layout(id: u64, node: u32, w: f64, h: f64) -> CmdResult<View> {
    tauri::async_runtime::spawn_blocking(move || MAPS.view(id, node, w, h)).await.map_err(|e| e.to_string())?.map_err(String::from)
}

// Games (Phase 3)

const GAMES_BUSY: &str = "FX is still adding up your games. Wait a moment, then check again.";
const GAMES_LIBRARY: &str = "FX couldn't read its game library. Try again in a moment.";
const OPEN_FAILED: &str = "Windows didn't open it. Open the game's launcher yourself and uninstall the game there.";

/// One sizing at a time: a second click waits for the first instead of reading the disk twice.
static SIZING: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn game_sources(state: &AppState) -> Result<super::games::Sources, &'static str> {
    use crate::scanners::{epic, steam};
    Ok(super::games::Sources {
        items: state.db.list_items().map_err(|_| GAMES_LIBRARY)?,
        steam: steam::manifest_sizes(),
        epic: epic::manifest_sizes(),
        uninstall: super::games::uninstall_entries(),
        running: state.running.lock().map(|r| r.clone()).unwrap_or_default(),
    })
}

/// Installed games with their size and last play. Reading sizes is fine
/// while a game runs; adding up a folder stops if a bottleneck check starts.
/// No job slot: launcher records are tiny, and the few folder totals are
/// low-priority listings like the Clean up measure.
#[tauri::command]
pub async fn space_games(state: State<'_, AppState>) -> CmdResult<Vec<super::games::GameRow>> {
    let src = game_sources(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _one = match SIZING.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return Err(GAMES_BUSY.to_string()),
        };
        let known = super::games::known_places();
        Ok(super::games::rows(&src, &known, |dir| super::games::folder_total(dir, perfcheck::is_active)))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Opens the uninstall for game `id` in its own launcher. FX never runs an
/// uninstaller or deletes game files itself.
#[tauri::command]
pub async fn space_game_uninstall(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let src = game_sources(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        // No folder totals here: only the row's launcher and whether it runs matter.
        let rows = super::games::rows(&src, &[], |_| None);
        let target = super::games::target(&rows, &id, super::games::epic_launcher())?;
        crate::win::shell_open(&target, None, None).map_err(|_| OPEN_FAILED)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(String::from)
}
