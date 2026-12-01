//! Tauri commands for the PC speed check. Progress and the end come as
//! `pcspeed-progress` events carrying a `Status`.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use super::disk::{self, Class, Library};
use super::{past_runs, PastRun, Plan, Skipped, Status, Times, HALT_CHECK, HALT_GAME, RUNNER};
use crate::modules::{jobs, perfcheck};
use crate::AppState;

type CmdResult<T> = Result<T, String>;

pub const EVENT: &str = "pcspeed-progress";
const KIND: &str = "pc";

pub const WRITES: &str = "Writes 1 GB to each tested drive; fans will spin up.";
const BUSY_CHECK: &str = "A bottleneck check is running. Run the speed check when it finishes, so neither spoils the other.";
const BUSY_GAME: &str = "Close your game first: the speed check loads the whole PC and would slow the game down.";

fn game_running(state: &AppState) -> bool {
    state.running.lock().map(|r| !r.is_empty()).unwrap_or(true)
}

/// Why the check can't start now, if it can't.
fn blocked(state: &AppState) -> Option<String> {
    if perfcheck::is_active() {
        return Some(BUSY_CHECK.into());
    }
    if game_running(state) {
        return Some(BUSY_GAME.into());
    }
    match jobs::current() {
        Some(k) if k != jobs::Kind::Pc => Some(k.busy_text().into()),
        _ => None,
    }
}

/// The plan for this PC: FX's local folder plus every drive with a library game.
/// Only `probe` (at start) writes anything: see `disk::plan`.
fn plan(app: &AppHandle, state: &AppState, probe: bool) -> CmdResult<Plan> {
    let local = app.path().app_local_data_dir().map_err(|_| "FX couldn't find its own folder.".to_string())?;
    let items = state.db.list_items().map_err(|e| e.to_string())?;
    let dirs: Vec<String> = items.into_iter().filter(|i| i.kind == "game").filter_map(|i| i.install_dir.or(i.path)).collect();
    let lib = Library::from_dirs(dirs.iter().map(String::as_str));
    let (disks, skipped) = disk::plan(&local, &lib, probe);
    Ok(Plan { disks, skipped, times: Times::FULL })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    pub drive: String,
    pub class: Class,
}

/// What the page shows before the check starts.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preflight {
    pub steps: Vec<String>,
    pub drives: Vec<Drive>,
    pub skipped: Vec<Skipped>,
    /// About how long it takes.
    pub seconds: u64,
    pub text: &'static str,
    /// Why it can't start right now, in plain words.
    pub blocked: Option<String>,
}

#[tauri::command]
pub async fn pcspeed_preflight(app: AppHandle) -> CmdResult<Preflight> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let p = plan(&app, &state, false)?;
        Ok(Preflight {
            steps: p.steps(),
            seconds: p.seconds(),
            drives: p.disks.iter().map(|d| Drive { drive: d.drive.clone(), class: d.class }).collect(),
            skipped: p.skipped,
            text: WRITES,
            blocked: blocked(&state),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Why a running check should stop now, asked four times a second.
fn halt(app: &AppHandle) -> Option<&'static str> {
    if perfcheck::is_active() {
        return Some(HALT_CHECK);
    }
    game_running(&app.state::<AppState>()).then_some(HALT_GAME)
}

/// Starts the check and returns at once.
#[tauri::command]
pub async fn pcspeed_start(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    if RUNNER.running() {
        return Err(super::ALREADY.into());
    }
    if perfcheck::is_active() {
        return Err(BUSY_CHECK.into());
    }
    if game_running(&state) {
        return Err(BUSY_GAME.into());
    }
    let claim = jobs::claim(jobs::Kind::Pc)?;
    let a = app.clone();
    let p = tauri::async_runtime::spawn_blocking(move || plan(&a, &a.state::<AppState>(), true)).await.map_err(|e| e.to_string())??;
    let db = state.db.clone();
    let (e, h) = (app.clone(), app);
    // The claim lives in the halt closure, which the check's thread owns and drops when it ends.
    RUNNER
        .start(
            p,
            move |s| drop(e.emit(EVENT, s)),
            move || {
                let _held = &claim;
                halt(&h)
            },
            move |run| {
                let json = serde_json::to_string(run).map_err(|e| e.to_string())?;
                db.add_speed_run(KIND, run.at, "", &json).map_err(|e| e.to_string())
            },
        )
        .map_err(String::from)
}

#[tauri::command]
pub fn pcspeed_stop() {
    RUNNER.stop();
}

/// Where the check stands, for a page that opens while it runs.
#[tauri::command]
pub fn pcspeed_status() -> Status {
    RUNNER.status()
}

/// Past checks, newest first, each with its findings.
#[tauri::command]
pub async fn pcspeed_history(state: State<'_, AppState>) -> CmdResult<Vec<PastRun>> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || db.speed_runs(KIND).map(past_runs).map_err(|e| e.to_string())).await.map_err(|e| e.to_string())?
}

/// Deletes one past check (only a PC speed check row).
#[tauri::command]
pub async fn pcspeed_delete(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let ours = db.speed_runs(KIND).map_err(|e| e.to_string())?.iter().any(|r| r.0 == id);
        if !ours {
            return Err("That check is already gone.".to_string());
        }
        db.delete_speed_run(id).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}
