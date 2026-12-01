//! Tauri commands for "Free up space". Every clean is logged in the
//! intervention log, one row per item, without file paths.

use tauri::State;

use super::{catalog, Fence, Outcome, Report};
use crate::interventions::{self, Authorization, Entry, Event, Scope};
use crate::modules::perfcheck;
use crate::AppState;

type CmdResult<T> = Result<T, String>;

const BUSY: &str = "A performance check is running. Cleaning waits until it finishes so it doesn't spoil the measurement.";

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
