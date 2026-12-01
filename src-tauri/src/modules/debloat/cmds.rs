//! Tauri commands for the Debloat page. Every change is logged in the
//! intervention log.

use tauri::State;

use super::{apps, catalog, BatchResult, Scan};
use crate::interventions::{self, Authorization, Entry, Event, Scope};
use crate::modules::perfcheck;
use crate::AppState;

type CmdResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

const BUSY: &str = "A performance check is running. Changes wait until it finishes so they don't spoil the measurement.";

fn label(id: &str) -> String {
    if let Some(it) = catalog::item(id) {
        return it.title.to_string();
    }
    if let Some(rest) = id.strip_prefix("startup-off:") {
        return format!("Stop {} starting with Windows", rest.split_once(':').map_or(rest, |x| x.1));
    }
    if let Some(rest) = id.strip_prefix("startup-on:") {
        return format!("Let {} start with Windows", rest.split_once(':').map_or(rest, |x| x.1));
    }
    id.to_string()
}

fn log_batch(db: &crate::db::Db, r: &BatchResult, action: &str, ok: Event, why: impl Fn(&str) -> (String, String, String)) {
    let entry = |id: &str, ev: Event| {
        let (reason, expected, rollback) = why(id);
        Entry::new(&format!("{action}:{id}"), ev, Scope::Persistent, Authorization::Click).why(&reason, &expected, &rollback)
    };
    for id in &r.done {
        let mut o = String::from("Done.");
        // Only changes made with Windows' permission go through the restore point step.
        if let Some(rp) = r.restore_point.as_ref().filter(|_| r.by_admin.contains(id)) {
            o = format!("{o} {rp}");
        }
        interventions::log(db, entry(id, ok).outcome(o));
    }
    for f in &r.failed {
        interventions::log(db, entry(&f.id, Event::Failed).outcome(f.error.clone()));
    }
}

fn setting_why(id: &str) -> (String, String, String) {
    let item = catalog::item(id);
    let expected = item.map_or("The startup program changes the way you chose.", |i| i.notice).to_string();
    let rollback = if item.is_some_and(|i| !i.lossless) {
        "Undo on the Debloat page lifts the block; you turn the feature back on yourself in Windows."
    } else {
        "Undo on the Debloat page puts the previous setting back."
    };
    (format!("You chose: {}.", label(id)), expected, rollback.to_string())
}

#[tauri::command]
pub async fn debloat_scan(state: State<'_, AppState>) -> CmdResult<Scan> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || super::scan(&db)).await.map_err(err)
}

#[tauri::command]
pub async fn debloat_apply(state: State<'_, AppState>, ids: Vec<String>) -> CmdResult<BatchResult> {
    if perfcheck::is_active() {
        return Err(BUSY.into());
    }
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let r = super::apply(&db, &ids);
        log_batch(&db, &r, "debloat", Event::Applied, setting_why);
        r
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn debloat_undo(state: State<'_, AppState>, ids: Vec<String>) -> CmdResult<BatchResult> {
    if perfcheck::is_active() {
        return Err(BUSY.into());
    }
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let r = super::undo(&db, &ids);
        log_batch(&db, &r, "debloat", Event::Reverted, |id| {
            (format!("You undid: {}.", label(id)), "The setting is back the way it was before FX changed it.".into(), "Apply it again on the Debloat page.".into())
        });
        r
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn debloat_apps(state: State<'_, AppState>) -> CmdResult<Vec<apps::AppRow>> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || apps::list(&db)).await.map_err(err)?.map_err(|e| format!("{e:#}"))
}

fn app_why(id: &str) -> (String, String, String) {
    let label = catalog::app_entry(id).map_or(id, |a| a.label);
    (
        format!("You removed {label} for your account."),
        "The app is gone from Start and stops running in the background.".into(),
        "Put it back on the Debloat page, or get it from the Microsoft Store.".into(),
    )
}

#[tauri::command]
pub async fn debloat_remove_apps(state: State<'_, AppState>, names: Vec<String>) -> CmdResult<BatchResult> {
    if perfcheck::is_active() {
        return Err(BUSY.into());
    }
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let r = apps::remove(&db, &names);
        log_batch(&db, &r, "debloat-app", Event::Applied, app_why);
        r
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn debloat_reinstall_app(state: State<'_, AppState>, name: String) -> CmdResult<()> {
    if perfcheck::is_active() {
        return Err(BUSY.into());
    }
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let r = apps::reinstall(&db, &name);
        let label = catalog::app_entry(&name).map_or(name.as_str(), |a| a.label).to_string();
        let e = Entry::new(&format!("debloat-app:{name}"), Event::Reverted, Scope::Persistent, Authorization::Click).why(
            &format!("You put {label} back."),
            "The app is back in Start.",
            "Remove it again on the Debloat page.",
        );
        match &r {
            Ok(()) => interventions::log(&db, e.outcome("Done.")),
            Err(x) => {
                let mut f = e.outcome(format!("{x:#}"));
                f.event = Event::Failed;
                interventions::log(&db, f);
            }
        }
        r.map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(err)?
}

/// Replaces a saved list FX can't read with an empty one (the old text is
/// kept aside). Changes nothing in Windows.
#[tauri::command]
pub async fn debloat_start_fresh(state: State<'_, AppState>) -> CmdResult<()> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let done = super::start_fresh(&db).map_err(|e| format!("{e:#}"))?;
        for which in done {
            let what = if which == "apps" { "removed apps" } else { "things to undo" };
            let e = Entry::new(&format!("debloat-list:{which}"), Event::Applied, Scope::Persistent, Authorization::Click)
                .why(
                    &format!("FX's list of {what} couldn't be read, and you chose to start a new one."),
                    "Debloat works again. Changes made before stay as they are, without an Undo button in FX.",
                    "The old list is kept in FX's settings, not deleted.",
                )
                .outcome("Done.");
            interventions::log(&db, e);
        }
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn debloat_open_store(state: State<'_, AppState>, name: String) -> CmdResult<()> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || apps::open_store(&db, &name)).await.map_err(err)?.map_err(|e| format!("{e:#}"))
}
