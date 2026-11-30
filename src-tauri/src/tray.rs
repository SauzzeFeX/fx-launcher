use tauri::Emitter;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::AppState;

const TRAY_ID: &str = "main";

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        crate::win::focus(&w);
    }
}

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::new(app)?;
    let st = app.state::<AppState>();
    let recent = st.db.recent_items(5).unwrap_or_default();
    if recent.is_empty() {
        menu.append(&MenuItem::with_id(app, "none", "No recently played items", false, None::<&str>)?)?;
    } else {
        for item in recent {
            let label = if item.name.chars().count() > 40 { format!("{}…", item.name.chars().take(39).collect::<String>()) } else { item.name.clone() };
            menu.append(&MenuItem::with_id(app, format!("launch:{}", item.id), label, true, None::<&str>)?)?;
        }
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let name = app.package_info().name.clone();
    menu.append(&MenuItem::with_id(app, "show", format!("Show {name}"), true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?)?;
    Ok(menu)
}

pub fn init(app: &AppHandle) -> tauri::Result<()> {
    let menu = build_menu(app)?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip(app.package_info().name.clone())
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let id = event.id().as_ref();
            match id {
                "show" => show_main(app),
                "quit" => app.exit(0),
                _ => {
                    if let Some(item_id) = id.strip_prefix("launch:").and_then(|s| s.parse::<i64>().ok()) {
                        // The window runs the launch, so the update question,
                        // before-launch hooks and notices behave as in the app.
                        let _ = app.emit("tray-launch", item_id);
                    }
                }
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

pub fn refresh(app: &AppHandle) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        if let Ok(menu) = build_menu(app) {
            let _ = tray.set_menu(Some(menu));
        }
    }
}
