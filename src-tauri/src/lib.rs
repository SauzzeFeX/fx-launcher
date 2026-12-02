mod artwork;
mod buildcheck;
mod commands;
mod compat;
mod db;
mod dock;
mod interventions;
mod models;
mod modules;
mod netlane;
mod process_manager;
mod procs;
mod scanners;
mod tray;
mod versions;
mod wow_addon;
mod wow_config;
mod wifi;
mod win;
// Speed test and connection
mod netinfo;
// Game status
mod status;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use tauri::{Manager, RunEvent, WindowEvent};

pub struct AppState {
    pub db: Arc<db::Db>,
    pub art: Arc<artwork::Artwork>,
    pub hooks: Arc<modules::HookRegistry>,
    pub running: Mutex<HashSet<i64>>,
    /// "mica" | "acrylic" | "none"
    pub window_effect: String,
    /// Messages for the UI produced before it loaded (e.g. crash reverts).
    pub notices: Mutex<Vec<String>>,
}

/// The app was first released as "com.nexuslaunch.app". On the first start
/// under the new name, copy that data folder (the old one stays as a backup)
/// and return the old path so stored file paths can be rewritten.
fn migrate_old_data(data_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let old = data_dir.parent()?.join("com.nexuslaunch.app");
    if data_dir.join("library.db").exists() || !old.join("library.db").is_file() {
        return None;
    }
    for entry in walkdir::WalkDir::new(&old).into_iter().flatten() {
        let rel = entry.path().strip_prefix(&old).ok()?;
        let dest = data_dir.join(rel);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&dest).ok()?;
        } else {
            std::fs::copy(entry.path(), &dest).ok()?;
        }
    }
    Some(old)
}

fn apply_window_effect(window: &tauri::WebviewWindow) -> String {
    if window_vibrancy::apply_mica(window, Some(true)).is_ok() {
        return "mica".into();
    }
    if window_vibrancy::apply_acrylic(window, Some((9, 9, 11, 170))).is_ok() {
        return "acrylic".into();
    }
    "none".into()
}

pub fn run() {
    // FX started as its own administrator helper (Debloat): do that job and
    // exit before anything else opens, the database included.
    if let Some(code) = modules::debloat::admin::entry() {
        std::process::exit(code);
    }
    // Free up space: the administrator helper for Windows' own cleanup tools.
    if let Some(code) = modules::space::admin::entry() {
        std::process::exit(code);
    }
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(dock::global_shortcut_plugin())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let migrated = migrate_old_data(&data_dir);
            let db = Arc::new(db::Db::open(&data_dir.join("library.db"))?);
            if let Some(old) = migrated {
                let _ = db.rebase_paths(&old.to_string_lossy(), &data_dir.to_string_lossy());
            }
            let art = Arc::new(artwork::Artwork::new(&data_dir)?);
            let hooks = Arc::new(modules::HookRegistry::new());

            // Undo optimizations a crashed or force-closed session left behind.
            let mut notices = Vec::new();
            let errs = hooks.revert_all_pending(&db);
            if !errs.is_empty() {
                notices.push(format!("Some optimizations from a previous session could not be reverted: {}", errs.join("; ")));
            }

            let effect = match app.get_webview_window("main") {
                Some(w) => apply_window_effect(&w),
                None => "none".into(),
            };

            app.manage(AppState {
                db,
                art,
                hooks,
                running: Mutex::new(HashSet::new()),
                window_effect: effect,
                notices: Mutex::new(notices),
            });
            tray::init(app.handle())?;
            versions::spawn(app.handle().clone());
            // Game status
            status::spawn(app.handle().clone());
            commands::refresh_auto_artwork(app.handle());

            // The main window starts hidden (tauri.conf.json) so the Origami
            // skin can keep it out of the way; every other path shows it.
            let dock_cfg = app.state::<AppState>().db.app_settings().dock;
            let dock_ok = dock::sync(app.handle());
            if !(dock_cfg.enabled && dock_cfg.start_hidden && dock_ok) {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    win::focus(&w);
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    let st = window.state::<AppState>();
                    let s = st.db.app_settings();
                    // With the dock on, the dock is the app; closing the library just hides it.
                    if s.minimize_to_tray || s.dock.enabled {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            buildcheck::build_status,
            commands::get_items,
            commands::update_item,
            commands::remove_item,
            commands::unhide_all,
            commands::launch_item,
            commands::running_items,
            commands::open_location,
            commands::scan_pc,
            commands::scan_folder,
            commands::import_candidates,
            commands::ignore_candidates,
            commands::unignore_candidates,
            commands::clear_ignored,
            commands::ignored_count,
            commands::add_manual,
            commands::candidate_icon,
            commands::artwork_options,
            commands::set_artwork_url,
            commands::set_artwork_file,
            commands::clear_artwork,
            commands::refetch_artwork,
            commands::fill_missing_artwork,
            commands::get_settings,
            commands::save_settings,
            commands::window_effect,
            commands::startup_notices,
            commands::show_main_window,
            commands::optimizer_get_config,
            commands::optimizer_save_config,
            commands::health_scan,
            modules::debloat::cmds::debloat_scan,
            modules::debloat::cmds::debloat_apply,
            modules::debloat::cmds::debloat_undo,
            modules::debloat::cmds::debloat_apps,
            modules::debloat::cmds::debloat_remove_apps,
            modules::debloat::cmds::debloat_reinstall_app,
            modules::debloat::cmds::debloat_open_store,
            modules::debloat::cmds::debloat_start_fresh,
            modules::space::cmds::space_measure,
            modules::space::cmds::space_clean,
            modules::space::cmds::space_scan_start,
            modules::space::cmds::space_scan_cancel,
            modules::space::cmds::space_scan_status,
            modules::space::cmds::space_layout,
            commands::health_apply_fix,
            commands::health_undo_fix,
            commands::game_fso_state,
            commands::game_fso_set,
            commands::proof_results,
            commands::compat_all,
            commands::interventions_list,
            commands::proof_undo,
            commands::proof_dismiss,
            commands::health_open_link,
            commands::optimizer_run_scan_command,
            commands::perf_start,
            commands::perf_stop,
            commands::perf_status,
            commands::perf_reports,
            commands::wifi_log_save,
            commands::perf_delete_report,
            commands::perf_baselines,
            commands::perf_warm_up,
            commands::perf_sight,
            commands::wow_addon_status,
            commands::wow_addon_set,
            commands::game_info,
            commands::check_updates_now,
            commands::set_variant,
            commands::open_store,
            dock::dock_monitor,
            dock::dock_monitors,
            dock::dock_place,
            dock::dock_focus,
            dock::dock_patch,
            dock::dock_hotkey_error,
            dock::telemetry_sample,
            // Free up space: games and admin items
            modules::space::cmds::space_games,
            modules::space::cmds::space_game_uninstall,
            modules::space::cmds::space_admin_measure,
            modules::space::cmds::space_admin_run,
            // Speed test and connection
            modules::speedtest::cmds::speed_preflight,
            modules::speedtest::cmds::speed_start,
            modules::speedtest::cmds::speed_mlab_consent,
            modules::speedtest::cmds::speed_mlab_privacy,
            modules::speedtest::cmds::speed_stop,
            modules::speedtest::cmds::speed_status,
            modules::speedtest::cmds::speed_history,
            modules::speedtest::cmds::speed_delete,
            modules::speedtest::cmds::speed_export,
            modules::speedtest::cmds::connection_info,
            modules::speedtest::cmds::connection_public,
            modules::speedtest::cmds::connection_times,
            // PC speed check
            modules::pcspeed::cmds::pcspeed_preflight,
            modules::pcspeed::cmds::pcspeed_start,
            modules::pcspeed::cmds::pcspeed_stop,
            modules::pcspeed::cmds::pcspeed_status,
            modules::pcspeed::cmds::pcspeed_history,
            modules::pcspeed::cmds::pcspeed_delete,
            // Game status
            status::cmds::status_overview,
            status::cmds::status_set_enabled,
            status::cmds::status_set_watching,
            status::cmds::status_set_region,
            status::cmds::status_realms,
            status::cmds::status_star_realm,
            status::cmds::status_bnet_test,
            status::cmds::status_bnet_remove,
            status::cmds::status_open_link,
        ])
        .build(tauri::generate_context!())
        .expect("error while building the app");

    app.run(|app, event| {
        if let RunEvent::Exit = event {
            // Quitting mid-session: restore system settings rather than leave
            // them changed until the next start.
            if let Some(st) = app.try_state::<AppState>() {
                modules::wifihold::fx_exiting();
                let _ = st.hooks.revert_all_pending(&st.db);
            }
            netlane::stop_on_exit();
        }
    });
}
