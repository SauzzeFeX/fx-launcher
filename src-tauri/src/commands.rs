//! Tauri commands. JS calls these with camelCase argument names.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::models::{AppSettings, ArtOption, Candidate, Item, ItemPatch};
use crate::modules::gameflags::{self, FsoState};
use crate::modules::health::{self, HealthReport};
use crate::modules::perfcheck::{self, LiveStatus, Report};
use crate::modules::optimizer::{self, CommandOutput, OptimizerConfig};
use crate::modules::proof::{self, ExperimentResult};
use crate::models::now_unix;
use crate::interventions::{self, Authorization, Entry, Event, Scope};
use crate::scanners;
use crate::{process_manager, versions, win, AppState};

type CmdResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn get(st: &AppState, id: i64) -> CmdResult<Item> {
    st.db.get_item(id).map_err(err)?.ok_or_else(|| "item not found".to_string())
}

// ---------- library ----------

#[tauri::command]
pub fn get_items(state: State<'_, AppState>) -> CmdResult<Vec<Item>> {
    state.db.list_items().map_err(err)
}

#[tauri::command]
pub fn update_item(app: AppHandle, state: State<'_, AppState>, id: i64, patch: ItemPatch) -> CmdResult<Item> {
    let before = state.db.get_item(id).ok().flatten();
    state.db.update_item(id, &patch).map_err(err)?;
    // Game boost switched: start or end a "did it help?" comparison.
    if let (Some(on), Some(b)) = (patch.optimize_on_launch, before) {
        if on && !b.optimize_on_launch {
            let _ = proof::record(&state.db, "boost", &format!("Game boost for {}", b.name), Some(id), now_unix());
        } else if !on && b.optimize_on_launch {
            let _ = proof::mark_undone(&state.db, "boost", Some(id), now_unix());
        }
    }
    crate::tray::refresh(&app);
    get(&state, id)
}

#[tauri::command]
pub fn remove_item(app: AppHandle, state: State<'_, AppState>, id: i64, ignore: bool) -> CmdResult<()> {
    // A Windows setting FX changed for this game goes back first: once the
    // game is gone from FX there's no Undo button for it.
    if gameflags::in_effect(&state.db, id) {
        if perfcheck::is_active() {
            return Err("A performance check is running. Remove this game when it finishes: FX first puts back a Windows setting it changed for it.".into());
        }
        let res = gameflags::undo(&state.db, id);
        let mut e = fso_entry(id, Event::Reverted).outcome("Put back because you removed the game from FX.");
        if let Err(x) = &res {
            e.event = Event::Failed;
            e.outcome = Some(format!("Couldn't put it back, so the game wasn't removed: {x:#}"));
        }
        interventions::log(&state.db, e);
        res.map_err(|e| format!("{e:#}"))?;
        let _ = proof::mark_undone(&state.db, "fso", Some(id), now_unix());
    }
    if let Some(item) = state.db.remove_item(id, ignore).map_err(err)? {
        state.art.discard(item.artwork_path.as_deref());
        state.art.discard(item.icon_path.as_deref());
        state.art.discard(item.hero_path.as_deref());
    }
    crate::tray::refresh(&app);
    Ok(())
}

#[tauri::command]
pub fn unhide_all(state: State<'_, AppState>) -> CmdResult<usize> {
    state.db.unhide_all().map_err(err)
}

#[tauri::command]
pub fn launch_item(app: AppHandle, id: i64) -> CmdResult<Option<String>> {
    process_manager::launch(&app, id)
}

// ---------- game versions / updates ----------

/// Versions and update state from disk and the last check. No network.
#[tauri::command]
pub async fn game_info(state: State<'_, AppState>) -> CmdResult<Vec<versions::ItemInfo>> {
    let items = state.db.list_items().map_err(err)?;
    if !state.db.app_settings().check_for_updates {
        versions::clear();
    }
    tauri::async_runtime::spawn_blocking(move || versions::info(&items)).await.map_err(err)
}

/// Asks the stores now and emits fresh info and alerts.
#[tauri::command]
pub async fn check_updates_now(app: AppHandle) -> CmdResult<versions::CheckResult> {
    tauri::async_runtime::spawn_blocking(move || versions::check(&app, true)).await.map_err(err)
}

#[tauri::command]
pub fn set_variant(app: AppHandle, state: State<'_, AppState>, id: i64, product: String) -> CmdResult<Item> {
    let item = get(&state, id)?;
    if item.source != "battlenet" {
        return Err("Only Battle.net games have versions to pick.".into());
    }
    if state.running.lock().unwrap_or_else(|e| e.into_inner()).contains(&id) {
        return Err(format!("Close {} before switching versions.", item.name));
    }
    let (path, wd) = versions::switch_target(&item, &product)?;
    state.db.set_target(id, &path, wd.as_ref().map(|w| w.as_deref())).map_err(err)?;
    let item = get(&state, id)?;
    let _ = app.emit("item-updated", &item);
    Ok(item)
}

#[tauri::command]
pub fn open_store(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    versions::open_store(&get(&state, id)?)
}

#[tauri::command]
pub fn running_items(state: State<'_, AppState>) -> Vec<i64> {
    state.running.lock().unwrap_or_else(|e| e.into_inner()).iter().copied().collect()
}

#[tauri::command]
pub fn open_location(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    let item = get(&state, id)?;
    let target = item
        .path
        .clone()
        .or(item.install_dir.clone())
        .ok_or("this item has no file location")?;
    let p = PathBuf::from(&target);
    if p.is_dir() {
        win::shell_open(&target, None, None).map_err(err)
    } else {
        win::reveal_in_explorer(&p).map_err(err)
    }
}

// ---------- discovery ----------

#[tauri::command]
pub async fn scan_pc(state: State<'_, AppState>) -> CmdResult<Vec<Candidate>> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let found = scanners::scan_all();
        let library = db.library_keys().map_err(err)?;
        let ignored = db.ignored_entries().map_err(err)?;
        Ok(scanners::apply_lists(found, &library, &ignored, true))
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn scan_folder(state: State<'_, AppState>, path: String) -> CmdResult<Vec<Candidate>> {
    let root = PathBuf::from(&path);
    if !root.is_dir() {
        return Err("choose a folder or drive".into());
    }
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let found = scanners::folder::scan(&root);
        let library = db.library_keys().map_err(err)?;
        let ignored = db.ignored_entries().map_err(err)?;
        Ok(scanners::apply_lists(found, &library, &ignored, false))
    })
    .await
    .map_err(err)?
}

/// Re-derive keys server-side so the UI can't smuggle in arbitrary ones.
fn clean_candidates(candidates: Vec<Candidate>) -> Vec<Candidate> {
    candidates
        .into_iter()
        .map(|mut c| {
            c.key = Candidate::make_key(c.launch_uri.as_deref(), c.path.as_deref(), c.args.as_deref());
            c.kind = if c.kind == "app" { "app".into() } else { "game".into() };
            c.ignored = false;
            c
        })
        .filter(|c| !c.key.is_empty() && !c.name.trim().is_empty())
        .collect()
}

#[tauri::command]
pub fn import_candidates(app: AppHandle, state: State<'_, AppState>, candidates: Vec<Candidate>) -> CmdResult<Vec<Item>> {
    let cleaned = clean_candidates(candidates);
    let items = state.db.insert_candidates(&cleaned).map_err(err)?;
    spawn_media_jobs(&app, items.iter().map(|i| i.id).collect(), false);
    Ok(items)
}

#[tauri::command]
pub fn ignore_candidates(state: State<'_, AppState>, candidates: Vec<Candidate>) -> CmdResult<()> {
    state.db.ignore_candidates(&clean_candidates(candidates)).map_err(err)
}

/// Takes items back off the ignore list (undo for an accidental ignore).
#[tauri::command]
pub fn unignore_candidates(state: State<'_, AppState>, keys: Vec<String>) -> CmdResult<()> {
    state.db.unignore_keys(&keys).map_err(err)
}

#[tauri::command]
pub fn clear_ignored(state: State<'_, AppState>) -> CmdResult<usize> {
    state.db.clear_ignored().map_err(err)
}

#[tauri::command]
pub fn ignored_count(state: State<'_, AppState>) -> CmdResult<i64> {
    state.db.ignored_count().map_err(err)
}

/// Adds a single .exe or .lnk chosen with the file picker or dropped on the window.
#[tauri::command]
pub async fn add_manual(app: AppHandle, state: State<'_, AppState>, path: String) -> CmdResult<Item> {
    let p = PathBuf::from(&path);
    let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let cand = tauri::async_runtime::spawn_blocking(move || -> CmdResult<Candidate> {
        match ext.as_str() {
            "exe" => {
                if !p.is_file() {
                    return Err("file not found".into());
                }
                Ok(scanners::folder::candidate_for_exe(&p, "manual"))
            }
            "lnk" => {
                let info = win::resolve_lnk(&p).map_err(err)?;
                let mut c = scanners::folder::candidate_for_exe(&info.target, "manual");
                if let Some(stem) = p.file_stem() {
                    c.name = stem.to_string_lossy().to_string();
                }
                c.args = info.args;
                c.working_dir = info.working_dir;
                c.key = Candidate::make_key(None, c.path.as_deref(), c.args.as_deref());
                Ok(c)
            }
            _ => Err("only .exe and .lnk files can be added".into()),
        }
    })
    .await
    .map_err(err)??;
    // Explicitly adding an ignored item un-ignores it (handled by insert).
    let mut items = state.db.insert_candidates(std::slice::from_ref(&cand)).map_err(err)?;
    let item = items.pop().ok_or_else(|| format!("{} is already in your library", cand.name))?;
    spawn_media_jobs(&app, vec![item.id], false);
    Ok(item)
}

#[tauri::command]
pub async fn candidate_icon(state: State<'_, AppState>, path: String) -> CmdResult<Option<String>> {
    let art = state.art.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let p = Path::new(&path);
        if !p.is_file() {
            return None;
        }
        art.candidate_icon(p).map(|p| p.to_string_lossy().to_string())
    })
    .await
    .map_err(err)
}

// ---------- artwork ----------

/// Fetches cover art and exe icons in the background, a few at a time, and
/// emits `item-updated` as each finishes.
pub fn spawn_media_jobs(app: &AppHandle, ids: Vec<i64>, force_art: bool) {
    if ids.is_empty() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let sem = Arc::new(tokio::sync::Semaphore::new(4));
        let mut tasks = Vec::new();
        for id in ids {
            let app = app.clone();
            let sem = sem.clone();
            tasks.push(tauri::async_runtime::spawn(async move {
                let Ok(_permit) = sem.acquire().await else { return };
                let st = app.state::<AppState>();
                let Ok(Some(item)) = st.db.get_item(id) else { return };
                let key = st.db.app_settings().steamgriddb_key;
                if force_art || item.artwork_path.is_none() {
                    if let Some(p) = st.art.fetch_best(&item, &key).await {
                        // The user picked a cover while this was downloading: keep theirs.
                        let now = st.db.get_item(id).ok().flatten().and_then(|i| i.artwork_path);
                        if now != item.artwork_path {
                            st.art.discard(Some(&p.to_string_lossy()));
                            return;
                        }
                        if force_art {
                            st.art.discard(item.artwork_path.as_deref());
                        }
                        let _ = st.db.set_artwork(id, Some(&p.to_string_lossy()), true);
                    }
                }
                if item.kind == "game" && (force_art || item.hero_path.is_none()) {
                    if let Some(p) = st.art.fetch_hero(&item, &key).await {
                        // Removed, or another job set wide art meanwhile: keep what's there.
                        let now = st.db.get_item(id).ok().flatten();
                        if now.is_none_or(|i| i.hero_path != item.hero_path) {
                            st.art.discard(Some(&p.to_string_lossy()));
                        } else {
                            st.art.discard(item.hero_path.as_deref());
                            let _ = st.db.set_hero(id, Some(&p.to_string_lossy()));
                        }
                    }
                }
                if item.icon_path.is_none() {
                    let art = st.art.clone();
                    let it = item.clone();
                    if let Ok(Some(p)) = tauri::async_runtime::spawn_blocking(move || art.extract_item_icon(&it)).await {
                        let _ = st.db.set_icon(id, Some(&p.to_string_lossy()));
                    }
                }
                process_manager::emit_item(&app, id);
            }));
        }
        for t in tasks {
            let _ = t.await;
        }
        let _ = app.emit("artwork-jobs-done", ());
    });
}

#[tauri::command]
pub async fn artwork_options(state: State<'_, AppState>, id: i64) -> CmdResult<Vec<ArtOption>> {
    let item = get(&state, id)?;
    let key = state.db.app_settings().steamgriddb_key;
    Ok(state.art.options(&item, &key).await)
}

#[tauri::command]
pub async fn set_artwork_url(state: State<'_, AppState>, id: i64, url: String) -> CmdResult<Item> {
    let item = get(&state, id)?;
    let p = state.art.download_allowed(id, &url).await.map_err(err)?;
    state.art.discard(item.artwork_path.as_deref());
    state.db.set_artwork(id, Some(&p.to_string_lossy()), false).map_err(err)?;
    cover_fills_hero(&state, &item)?;
    get(&state, id)
}

#[tauri::command]
pub fn set_artwork_file(state: State<'_, AppState>, id: i64, path: String) -> CmdResult<Item> {
    let item = get(&state, id)?;
    let p = state.art.import_local(id, Path::new(&path)).map_err(err)?;
    state.art.discard(item.artwork_path.as_deref());
    state.db.set_artwork(id, Some(&p.to_string_lossy()), false).map_err(err)?;
    cover_fills_hero(&state, &item)?;
    get(&state, id)
}

#[tauri::command]
pub fn clear_artwork(state: State<'_, AppState>, id: i64) -> CmdResult<Item> {
    let item = get(&state, id)?;
    state.art.discard(item.artwork_path.as_deref());
    state.db.set_artwork(id, None, false).map_err(err)?;
    cover_fills_hero(&state, &item)?;
    get(&state, id)
}

/// The user chose this item's picture, so the reel's big frame shows it too:
/// FX's wide art is dropped and marked as declined (`Some("")`), which keeps
/// fill-missing from fetching it back. Auto-fetch brings wide art back.
fn cover_fills_hero(state: &AppState, item: &Item) -> CmdResult<()> {
    state.art.discard(item.hero_path.as_deref());
    state.db.set_hero(item.id, Some("")).map_err(err)
}

/// What fill-missing should fetch for. A declined wide art (`Some("")`) is not missing.
fn missing_media(i: &Item) -> bool {
    i.artwork_path.is_none() || i.icon_path.is_none() || (i.kind == "game" && i.hero_path.is_none())
}

#[tauri::command]
pub fn refetch_artwork(app: AppHandle, id: i64) {
    spawn_media_jobs(&app, vec![id], true);
}

/// Re-fetches covers FX picked itself about once a week, so seasonal and
/// expansion art stays current. Covers the user chose are left alone.
/// Once, also finds wide art for games added before the library reel existed.
pub fn refresh_auto_artwork(app: &AppHandle) {
    let st = app.state::<AppState>();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    let last: u64 = st.db.get_setting("art_refreshed_at").ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut weekly = Vec::new();
    if now.saturating_sub(last) >= 7 * 24 * 3600 {
        let _ = st.db.set_setting("art_refreshed_at", &now.to_string());
        weekly = st.db.auto_art_ids().unwrap_or_default();
    }
    let mut heroes = Vec::new();
    if st.db.get_setting("heroes_filled").ok().flatten().is_none() {
        let _ = st.db.set_setting("heroes_filled", "1");
        heroes = st
            .db
            .list_items()
            .unwrap_or_default()
            .into_iter()
            .filter(|i| i.kind == "game" && i.hero_path.is_none() && !weekly.contains(&i.id))
            .map(|i| i.id)
            .collect();
    }
    spawn_media_jobs(app, weekly, true);
    spawn_media_jobs(app, heroes, false);
}

/// Fetches art/icons for every item that is still missing them.
#[tauri::command]
pub fn fill_missing_artwork(app: AppHandle, state: State<'_, AppState>) -> CmdResult<usize> {
    let ids: Vec<i64> = state
        .db
        .list_items()
        .map_err(err)?
        .into_iter()
        .filter(missing_media)
        .map(|i| i.id)
        .collect();
    let n = ids.len();
    spawn_media_jobs(&app, ids, false);
    Ok(n)
}

// ---------- settings / window ----------

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppSettings {
    state.db.app_settings()
}

#[tauri::command]
pub fn save_settings(app: AppHandle, state: State<'_, AppState>, settings: AppSettings) -> CmdResult<AppSettings> {
    let mut settings = settings;
    settings.dock = settings.dock.sanitized();
    let before = state.db.app_settings();
    let was = before.check_for_updates;
    state.db.save_app_settings(&settings).map_err(err)?;
    if before.dock.enabled != settings.dock.enabled || before.dock.hotkey != settings.dock.hotkey {
        // Window creation from a sync command can deadlock on Windows; do it off-thread.
        let a = app.clone();
        std::thread::spawn(move || {
            crate::dock::sync(&a);
        });
    }
    let _ = app.emit("settings-changed", &settings);
    if was != settings.check_for_updates {
        // Off: drop server answers and badges now. On: check right away.
        let force = settings.check_for_updates;
        std::thread::spawn(move || {
            versions::check(&app, force);
        });
    }
    Ok(settings)
}

#[tauri::command]
pub fn window_effect(state: State<'_, AppState>) -> String {
    state.window_effect.clone()
}

#[tauri::command]
pub fn startup_notices(state: State<'_, AppState>) -> Vec<String> {
    std::mem::take(&mut *state.notices.lock().unwrap_or_else(|e| e.into_inner()))
}

#[tauri::command]
pub fn show_main_window(app: AppHandle) {
    crate::tray::show_main(&app);
}

// ---------- optimizer module ----------

#[tauri::command]
pub fn optimizer_get_config(state: State<'_, AppState>) -> OptimizerConfig {
    optimizer::load_config(&state.db)
}

/// Saving new command lines asks in a native dialog, so script running in
/// the webview (should it ever be compromised) can't quietly plant a command.
#[tauri::command]
pub async fn optimizer_save_config(app: AppHandle, state: State<'_, AppState>, config: OptimizerConfig) -> CmdResult<OptimizerConfig> {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    let old = optimizer::load_config(&state.db);
    let changed: Vec<&str> = [
        (&old.before_command, &config.before_command),
        (&old.after_command, &config.after_command),
        (&old.scan_command, &config.scan_command),
    ]
    .into_iter()
    .filter(|(o, n)| o.trim() != n.trim() && !n.trim().is_empty())
    .map(|(_, n)| n.as_str())
    .collect();
    if !changed.is_empty() {
        let msg = format!(
            "FX Launcher will run these commands on your PC:

{}

Only allow commands you wrote or trust.",
            changed.iter().map(|c| format!("  {}", c.trim())).collect::<Vec<_>>().join("
")
        );
        let ok = app
            .dialog()
            .message(msg)
            .title("Allow custom commands?")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom("Allow".into(), "Cancel".into()))
            .blocking_show();
        if !ok {
            return Err("Not saved: the new command wasn't allowed.".into());
        }
    }
    let mut c = config;
    c.command_timeout_secs = c.command_timeout_secs.clamp(5, 600);
    optimizer::save_config(&state.db, &c).map_err(err)?;
    // The scan hold's off switch takes effect at once, not at the game's exit.
    if !c.wifi_scan_hold {
        crate::modules::wifihold::turn_off(&state.db);
    }
    Ok(c)
}

// ---------- PC health check ----------

#[tauri::command]
pub async fn health_scan(state: State<'_, AppState>) -> CmdResult<HealthReport> {
    if perfcheck::is_active() {
        return Err("A game is being measured right now. Finish or stop that first, so Check my PC doesn't disturb its readings.".into());
    }
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || health::scan(&db)).await.map_err(err)
}

#[tauri::command]
pub async fn health_apply_fix(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (why, expected, undo) = interventions::fix_why(&id);
        let entry = || Entry::new(&format!("fix:{id}"), Event::Applied, Scope::Persistent, Authorization::Click).why(why, expected, undo);
        if let Err(e) = health::apply_fix(&db, &id) {
            let mut failed = entry().outcome(format!("{e:#}"));
            failed.event = Event::Failed;
            interventions::log(&db, failed);
            return Err(e);
        }
        // Frame timing was already on: nothing changed, so don't log it as applied.
        if id == "frametiming" && db.get_setting(health::FRAMETIMING_KEY).ok().flatten().as_deref() == Some("existing") {
            let mut skipped = entry().outcome("Already on; nothing changed.");
            skipped.event = Event::Skipped;
            skipped.rollback = "Nothing to undo: FX didn't change anything.".into();
            interventions::log(&db, skipped);
            return Ok(());
        }
        // Bookkeeping only: never report a fix that worked as failed.
        let exp = proof::record(&db, &id, proof::label(&id), None, now_unix()).ok().flatten();
        interventions::log(&db, entry().experiment(exp).outcome("Applied."));
        Ok::<(), anyhow::Error>(())
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[tauri::command]
pub async fn health_undo_fix(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (why, expected, undo) = interventions::fix_why(&id);
        let res = health::undo_fix(&db, &id);
        let event = if res.is_ok() { Event::Reverted } else { Event::Failed };
        let mut e = Entry::new(&format!("fix:{id}"), event, Scope::Persistent, Authorization::Click).why(why, expected, undo);
        e.outcome = Some(match &res {
            Ok(()) => "You undid it.".into(),
            Err(err) => format!("Undo failed: {err:#}"),
        });
        interventions::log(&db, e);
        res?;
        let _ = proof::mark_undone(&db, &id, None, now_unix());
        Ok::<(), anyhow::Error>(())
    })
    .await
    .map_err(err)?
    .map_err(err)
}

// ---------- per-game Windows settings ----------

fn fso_entry(id: i64, ev: Event) -> Entry {
    Entry::new("gameflag:fso", ev, Scope::Persistent, Authorization::Click).item(id).why(
        "You turned off fullscreen optimizations for this game.",
        "Windows runs this game in true fullscreen, the same as the box in the game's Properties.",
        "Turn the switch back on in the game's Launch Profile.",
    )
}

#[tauri::command]
pub fn game_fso_state(state: State<'_, AppState>, id: i64) -> CmdResult<FsoState> {
    Ok(gameflags::state(&state.db, &get(&state, id)?))
}

/// `off`: turn fullscreen optimizations off for the game, or put back what
/// was there before FX.
#[tauri::command]
pub async fn game_fso_set(state: State<'_, AppState>, id: i64, off: bool) -> CmdResult<FsoState> {
    if perfcheck::is_active() {
        return Err("A performance check is running. Changes wait until it finishes so they don't spoil the measurement.".into());
    }
    let db = state.db.clone();
    let item = get(&state, id)?;
    tauri::async_runtime::spawn_blocking(move || {
        if off {
            match gameflags::turn_off(&db, &item) {
                Ok(gameflags::Applied::Done) => {
                    let exp = proof::record(&db, "fso", &format!("Fullscreen optimizations off for {}", item.name), Some(id), now_unix()).ok().flatten();
                    interventions::log(&db, fso_entry(id, Event::Applied).experiment(exp).outcome("Done."));
                }
                Ok(gameflags::Applied::Already) => {
                    let mut e = fso_entry(id, Event::Skipped).outcome("Already off in Windows (not by FX); nothing changed.");
                    e.rollback = "Nothing to undo: FX didn't change anything.".into();
                    interventions::log(&db, e);
                }
                Err(x) => {
                    interventions::log(&db, fso_entry(id, Event::Failed).outcome(format!("{x:#}")));
                    return Err(format!("{x:#}"));
                }
            }
        } else {
            match gameflags::undo(&db, id) {
                Ok(true) => {
                    interventions::log(&db, fso_entry(id, Event::Reverted).outcome("You turned it back on."));
                    let _ = proof::mark_undone(&db, "fso", Some(id), now_unix());
                }
                Ok(false) => return Err("FX didn't turn this off, so there's nothing for it to put back. Change it in the game's Properties instead.".into()),
                Err(x) => {
                    interventions::log(&db, fso_entry(id, Event::Failed).outcome(format!("Undo failed: {x:#}")));
                    return Err(format!("{x:#}"));
                }
            }
        }
        Ok(gameflags::state(&db, &item))
    })
    .await
    .map_err(err)?
}

// ---------- proof of fix ----------

#[tauri::command]
pub fn proof_results(state: State<'_, AppState>) -> CmdResult<Vec<ExperimentResult>> {
    let reports = perfcheck::reports(&state).map_err(err)?;
    let items = state.db.list_items().map_err(err)?;
    Ok(proof::load(&state.db)
        .iter()
        .rev()
        .map(|e| {
            let in_effect = match e.item_id {
                Some(id) if e.fix == "fso" => gameflags::in_effect(&state.db, id),
                Some(id) => e.fix == "boost" && items.iter().any(|i| i.id == id && i.optimize_on_launch),
                None => health::fix_in_effect(&state.db, &e.fix),
            };
            proof::evaluate(e, &reports, in_effect)
        })
        .collect())
}

#[tauri::command]
pub async fn proof_undo(app: AppHandle, state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    let db = state.db.clone();
    let e = proof::load(&db).into_iter().find(|e| e.id == id).ok_or("That change is no longer tracked.")?;
    if !proof::TRACKED.contains(&e.fix.as_str()) {
        return Err("FX didn't make this change, so it can't undo it.".into());
    }
    // Re-check now: the list on screen may be stale.
    let in_effect = match e.item_id {
        Some(item) if e.fix == "fso" => gameflags::in_effect(&db, item),
        Some(item) => e.fix == "boost" && db.get_item(item).ok().flatten().is_some_and(|i| i.optimize_on_launch),
        None => health::fix_in_effect(&db, &e.fix),
    };
    let reports = perfcheck::reports(&state).map_err(err)?;
    let r = proof::evaluate(&e, &reports, in_effect);
    if !(r.can_undo && r.verdict == "worse") {
        return Err("This change was already undone or isn't marked as worse any more.".into());
    }
    match e.item_id {
        Some(item) if e.fix == "fso" => {
            let res = gameflags::undo(&db, item);
            let mut entry = fso_entry(item, Event::Reverted).outcome("You undid it from \"Did it help?\" after it measured worse.");
            if let Err(x) = &res {
                entry.event = Event::Failed;
                entry.outcome = Some(format!("Undo failed: {x:#}"));
            }
            interventions::log(&db, entry);
            res.map_err(|e| format!("{e:#}"))?;
        }
        Some(item) => {
            db.update_item(item, &ItemPatch { optimize_on_launch: Some(false), ..Default::default() }).map_err(err)?;
            crate::tray::refresh(&app);
        }
        None => {
            let fix = e.fix.clone();
            let db2 = db.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let res = health::undo_fix(&db2, &fix);
                let (why, expected, undo) = interventions::fix_why(&fix);
                let event = if res.is_ok() { Event::Reverted } else { Event::Failed };
                let outcome = match &res {
                    Ok(()) => "You undid it from \"Did it help?\" after it measured worse.".to_string(),
                    Err(e) => format!("Undo failed: {e:#}"),
                };
                interventions::log(&db2, Entry::new(&format!("fix:{fix}"), event, Scope::Persistent, Authorization::Click).why(why, expected, undo).outcome(outcome));
                res
            })
            .await
            .map_err(err)?
            .map_err(err)?;
        }
    }
    proof::mark_undone(&db, &e.fix, e.item_id, now_unix()).map_err(err)
}

#[tauri::command]
pub fn proof_dismiss(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    proof::dismiss(&state.db, id).map_err(err)
}

#[tauri::command]
pub fn health_open_link(target: String) -> CmdResult<()> {
    if !health::link_allowed(&target) {
        return Err("that link isn't allowed".into());
    }
    let target = reqwest::Url::parse(&target).map(|u| u.to_string()).unwrap_or(target);
    crate::win::shell_open(&target, None, None).map_err(err)
}

#[tauri::command]
pub async fn optimizer_run_scan_command(state: State<'_, AppState>) -> CmdResult<CommandOutput> {
    let cfg = optimizer::load_config(&state.db);
    if cfg.scan_command.trim().is_empty() {
        return Err("set a scan command first".into());
    }
    let timeout = Duration::from_secs(cfg.command_timeout_secs.max(5));
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let res = optimizer::run_command_line(&cfg.scan_command, "scan", None, timeout);
        let mut e = optimizer::command_entry("scan_command", None, &res);
        e.authorization = Authorization::Click;
        // Not tied to a game session, and FX can't undo it.
        e.scope = Scope::Persistent;
        e.reason = "You clicked Run external scan.".into();
        e.rollback = "Whatever your command does; FX can't undo it.".into();
        interventions::log(&db, e);
        res
    })
    .await
    .map_err(err)?
    .map_err(err)
}

// ---------- performance check ----------

/// Starts a bottleneck check; launches the game unless it's already running.
#[tauri::command]
pub async fn perf_start(app: AppHandle, id: i64) -> CmdResult<String> {
    // Listing processes and launching can take a moment; keep it off the UI thread.
    tauri::async_runtime::spawn_blocking(move || perfcheck::start(&app, id).map(str::to_string)).await.map_err(err)?
}

#[tauri::command]
pub fn perf_stop() {
    perfcheck::stop();
}

#[tauri::command]
pub fn perf_status() -> Option<LiveStatus> {
    perfcheck::status()
}

#[tauri::command]
pub fn perf_reports(state: State<'_, AppState>) -> CmdResult<Vec<Report>> {
    perfcheck::reports(&state).map_err(err)
}

/// Saves the Wi-Fi log (sessions played over Wi-Fi, numbers only) where the
/// player picks. Returns how many sessions it holds, or None if cancelled.
#[tauri::command]
pub async fn wifi_log_save(app: AppHandle, state: State<'_, AppState>) -> CmdResult<Option<usize>> {
    use tauri_plugin_dialog::DialogExt;
    let reports = perfcheck::reports(&state).map_err(err)?;
    let mut policies = std::collections::HashMap::new();
    for r in reports.iter().filter(|r| r.stats.wifi_searches.is_some()) {
        policies.entry(r.item_id).or_insert_with(|| state.db.get_item(r.item_id).ok().flatten().map(|i| crate::compat::assess(&i).policy));
    }
    // Wi-Fi calls can stall on a bad driver: keep them off the async workers.
    let adapter = tauri::async_runtime::spawn_blocking(crate::wifi::adapter).await.map_err(err)?;
    let log = perfcheck::schema::wifi_log(&reports, |id| policies.get(&id).copied().flatten(), optimizer::load_config(&state.db).wifi_scan_hold, adapter);
    if log.sessions.is_empty() {
        return Err("No game sessions over Wi-Fi yet. Play a game over Wi-Fi with \"Measure my games while I play\" on, then try again.".into());
    }
    let Some(path) = app.dialog().file().set_file_name("fx-wifi-log.json").add_filter("Wi-Fi log", &["json"]).blocking_save_file() else {
        return Ok(None);
    };
    let path = path.into_path().map_err(err)?;
    let text = serde_json::to_string_pretty(&log).map_err(err)?;
    std::fs::write(&path, text).map_err(err)?;
    Ok(Some(log.sessions.len()))
}

/// Each measured game's normal range, or how many sessions are still needed.
#[tauri::command]
pub fn perf_baselines(state: State<'_, AppState>) -> CmdResult<Vec<crate::modules::proof::Baseline>> {
    Ok(crate::modules::proof::baselines(&perfcheck::reports(&state).map_err(err)?))
}

/// Games whose next session will likely be a warm-up (a new graphics driver
/// or game update since the last measured one), for a quiet line before
/// Play. Read-only: the registry and file metadata. Never on the launch path.
#[tauri::command]
pub async fn perf_warm_up(state: State<'_, AppState>) -> CmdResult<Vec<crate::modules::proof::WarmHint>> {
    let reports = perfcheck::reports(&state).map_err(err)?;
    let items = state.db.list_items().map_err(err)?;
    tauri::async_runtime::spawn_blocking(move || crate::modules::proof::warm_up_hints(&reports, &items, &crate::modules::proof::gpu_drivers()))
        .await
        .map_err(err)
}

/// Which of the bottleneck check's readings work on this PC (PC health's
/// "What FX can see" card). Read-only: starts no trace, asks for nothing.
#[tauri::command]
pub async fn perf_sight() -> CmdResult<perfcheck::sight::Sight> {
    tauri::async_runtime::spawn_blocking(perfcheck::sight::sight).await.map_err(err)
}

/// The FX companion addon's state in each WoW edition in the library.
#[tauri::command]
pub async fn wow_addon_status(state: State<'_, AppState>) -> CmdResult<Vec<crate::wow_addon::Status>> {
    let items = state.db.list_items().map_err(err)?;
    tauri::async_runtime::spawn_blocking(move || items.iter().filter(|i| !i.hidden).filter_map(crate::wow_addon::status).collect())
        .await
        .map_err(err)
}

/// Installs, updates ("install" again) or removes the companion addon.
/// Writes only FX's own addon folder, on the user's click; logged.
#[tauri::command]
pub async fn wow_addon_set(state: State<'_, AppState>, id: i64, install: bool) -> CmdResult<crate::wow_addon::Status> {
    let item = state.db.get_item(id).map_err(err)?.ok_or("That game is no longer in your library.")?;
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let before = crate::wow_addon::status(&item).ok_or("This isn't a World of Warcraft game.")?;
        if !install && before.state == "missing" {
            // Nothing installed: at most clears a leftover file. Not a change worth logging.
            crate::wow_addon::remove(&item)?;
            return crate::wow_addon::status(&item).ok_or_else(|| "This isn't a World of Warcraft game.".to_string());
        }
        let (action, res) = if install {
            (if before.state == "outdated" { "wow_addon_update" } else { "wow_addon_install" }, crate::wow_addon::install(&item))
        } else {
            ("wow_addon_remove", crate::wow_addon::remove(&item))
        };
        let (reason, expected, rollback) = if install {
            (
                "You clicked Install FX addon.",
                "WoW reports show time per frame by addon after you log out.",
                "Remove FX addon on the PC Health page; WoW stops loading it at the next login or /reload.",
            )
        } else {
            ("You clicked Remove FX addon.", "WoW reports stop showing addon times.", "Install FX addon again.")
        };
        let event = if res.is_ok() { Event::Applied } else { Event::Failed };
        let e = Entry::new(action, event, Scope::Persistent, Authorization::Click).item(item.id).why(reason, expected, rollback);
        interventions::log(&db, match &res {
            Ok(()) => e.outcome("Done."),
            Err(m) => e.outcome(m.clone()),
        });
        res?;
        crate::wow_addon::status(&item).ok_or_else(|| "This isn't a World of Warcraft game.".to_string())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn perf_delete_report(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    state.db.delete_perf_report(id).map_err(err)
}

/// "What FX changed": newest first.
#[tauri::command]
pub async fn interventions_list(state: State<'_, AppState>) -> CmdResult<Vec<Entry>> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || interventions::list(&db, 200)).await.map_err(err)
}

/// Compatibility policy of every game, keyed by item id. Read-only.
#[tauri::command]
pub async fn compat_all(state: State<'_, AppState>) -> CmdResult<std::collections::HashMap<i64, crate::compat::Compat>> {
    let items = state.db.list_items().map_err(err)?;
    tauri::async_runtime::spawn_blocking(move || items.iter().filter(|i| !i.hidden).map(|i| (i.id, crate::compat::assess(i))).collect())
        .await
        .map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_declined_wide_art_is_not_missing() {
        let mut i = Item {
            id: 1,
            name: "Northwind Rally".into(),
            kind: "game".into(),
            source: "manual".into(),
            path: None,
            launch_uri: None,
            args: None,
            working_dir: None,
            install_dir: None,
            steam_appid: None,
            artwork_path: Some("cover.jpg".into()),
            icon_path: Some("icon.png".into()),
            hero_path: None,
            category: None,
            favorite: false,
            hidden: false,
            optimize_on_launch: false,
            total_playtime_seconds: 0,
            last_played: None,
            added_at: 0,
        };
        assert!(missing_media(&i), "no wide art yet");
        i.hero_path = Some(String::new());
        assert!(!missing_media(&i), "the user picked their own cover");
    }
}
