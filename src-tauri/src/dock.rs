//! The optional Origami dock: a second, transparent, always-on-top window
//! that sits on a screen edge. The UI (src/dock) decides what it shows; this
//! module creates/destroys the window, places it, owns its global hotkey and
//! samples the small telemetry readout.
//!
//! The window is kept as small as what's visible (the corner tab or the
//! pinned strip) so it never blocks clicks on the rest of the screen, and
//! only grows to the monitor's work area while the dock is open.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::AppState;

pub const LABEL: &str = "dock";

/// Last hotkey registration error, shown in Settings.
static HOTKEY_ERROR: Mutex<Option<String>> = Mutex::new(None);
/// Window that had focus before the hotkey opened the dock.
static PREV_FOREGROUND: Mutex<isize> = Mutex::new(0);

pub fn global_shortcut_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                let _ = app.emit_to(LABEL, "dock-toggle", ());
            }
        })
        .build()
}

/// Bring the dock window and hotkey in line with the saved settings.
/// Called at startup and after every settings save. Returns false when the
/// dock should exist but couldn't be created.
pub fn sync(app: &AppHandle) -> bool {
    let d = app.state::<AppState>().db.app_settings().dock;
    let existing = app.get_webview_window(LABEL);
    let mut ok = true;
    match (d.enabled, existing) {
        (true, None) => {
            let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
                .title("FX Dock")
                .transparent(true)
                .decorations(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .shadow(false)
                .resizable(false)
                .focused(false)
                .visible(false)
                .inner_size(1.0, 1.0)
                .build();
            if let Err(e) = built {
                eprintln!("dock window: {e}");
                ok = false;
            }
        }
        (false, Some(w)) => {
            let _ = w.destroy();
        }
        _ => {}
    }
    register_hotkey(app, if d.enabled { &d.hotkey } else { "" });
    ok
}

fn register_hotkey(app: &AppHandle, hotkey: &str) {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let mut err = HOTKEY_ERROR.lock().unwrap_or_else(|e| e.into_inner());
    *err = None;
    let hotkey = hotkey.trim();
    if hotkey.is_empty() {
        return;
    }
    if let Err(e) = gs.register(hotkey) {
        *err = Some(format!("Couldn't use {hotkey}: {e}. Another app may already use it."));
    }
}

#[tauri::command]
pub fn dock_hotkey_error() -> Option<String> {
    HOTKEY_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkArea {
    pub name: String,
    /// Physical pixels.
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub scale: f64,
}

/// The saved monitor if it's still connected, else the primary, else the first.
pub fn pick<'a>(areas: &'a [WorkArea], wanted: &str, primary: Option<&str>) -> Option<&'a WorkArea> {
    areas
        .iter()
        .find(|a| !wanted.is_empty() && a.name == wanted)
        .or_else(|| primary.and_then(|p| areas.iter().find(|a| a.name == p)))
        .or_else(|| areas.first())
}

fn work_areas(app: &AppHandle) -> (Vec<WorkArea>, Option<String>) {
    let areas = app
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let r = m.work_area();
            WorkArea {
                name: m.name().cloned().unwrap_or_else(|| format!("Display {}", i + 1)),
                x: r.position.x,
                y: r.position.y,
                w: r.size.width,
                h: r.size.height,
                scale: m.scale_factor(),
            }
        })
        .collect();
    let primary = app.primary_monitor().ok().flatten().and_then(|m| m.name().cloned());
    (areas, primary)
}

#[tauri::command]
pub fn dock_monitor(app: AppHandle, state: tauri::State<'_, AppState>) -> Option<WorkArea> {
    let wanted = state.db.app_settings().dock.monitor;
    let (areas, primary) = work_areas(&app);
    pick(&areas, &wanted, primary.as_deref()).cloned()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub name: String,
    pub primary: bool,
    pub width: u32,
    pub height: u32,
}

#[tauri::command]
pub fn dock_monitors(app: AppHandle) -> Vec<MonitorInfo> {
    let (areas, primary) = work_areas(&app);
    areas
        .into_iter()
        .map(|a| MonitorInfo { primary: primary.as_deref() == Some(a.name.as_str()), name: a.name, width: a.w, height: a.h })
        .collect()
}

/// Move and resize the dock in one step, without taking focus. A zero
/// width hides it. Coordinates are physical pixels.
#[tauri::command]
pub fn dock_place(app: AppHandle, x: i32, y: i32, w: i32, h: i32) -> Result<(), String> {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE};
    let win = app.get_webview_window(LABEL).ok_or("no dock")?;
    let hwnd = win.hwnd().map_err(|e| e.to_string())?;
    unsafe {
        if w <= 0 || h <= 0 {
            let _ = ShowWindow(hwnd, SW_HIDE);
            return Ok(());
        }
        SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW).map_err(|e| e.to_string())
    }
}

/// `on`: remember the current foreground window and focus the dock (for
/// keyboard use). Off: hand focus back to that window.
#[tauri::command]
pub fn dock_focus(app: AppHandle, on: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindow, SetForegroundWindow};
    let Some(win) = app.get_webview_window(LABEL) else { return };
    let own = win.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    let mut prev = PREV_FOREGROUND.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        if on {
            let fg = GetForegroundWindow().0 as isize;
            if fg != own {
                *prev = fg;
            }
            crate::win::focus(&win);
        } else if *prev != 0 {
            let h = HWND(*prev as *mut _);
            if IsWindow(Some(h)).as_bool() {
                let _ = SetForegroundWindow(h);
            }
            *prev = 0;
        }
    }
}

/// Save the few things the dock itself changes (drag position, pin)
/// without touching any other setting.
#[tauri::command]
pub fn dock_patch(app: AppHandle, state: tauri::State<'_, AppState>, edge: Option<String>, pos: Option<f64>, pinned: Option<bool>) -> Result<(), String> {
    let mut s = state.db.app_settings();
    if let Some(e) = edge {
        s.dock.edge = e;
    }
    if let Some(p) = pos {
        s.dock.pos = p;
    }
    if let Some(p) = pinned {
        s.dock.pinned = p;
    }
    s.dock = s.dock.sanitized();
    state.db.save_app_settings(&s).map_err(|e| e.to_string())?;
    let _ = app.emit("settings-changed", &s);
    Ok(())
}

// ---------- telemetry ----------

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Telemetry {
    pub cpu: Option<f32>,
    pub gpu: Option<f32>,
    pub ram: Option<f32>,
    /// Only while a bottleneck check is measuring a game.
    pub fps: Option<f32>,
    pub game: Option<String>,
}

struct Sampler {
    counters: Option<crate::modules::perfcheck::sys::Counters>,
    prev: Option<(u64, u64)>,
}

static SAMPLER: Mutex<Option<Sampler>> = Mutex::new(None);

fn ft(f: windows::Win32::Foundation::FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

/// Busy share of total CPU time between two (idle, total) readings.
pub fn cpu_pct(prev: (u64, u64), now: (u64, u64)) -> Option<f32> {
    let total = now.1.checked_sub(prev.1)?;
    let idle = now.0.checked_sub(prev.0)?;
    if total == 0 {
        return None;
    }
    Some(((1.0 - idle as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32)
}

/// GPU load the way Task Manager shows it: per adapter engine, sum over
/// processes; then the busiest engine.
pub fn gpu_pct(engines: &[crate::modules::perfcheck::sys::Engine]) -> Option<f32> {
    use std::collections::HashMap;
    if engines.is_empty() {
        return None;
    }
    let mut by: HashMap<(&str, u32), f32> = HashMap::new();
    for e in engines {
        *by.entry((e.luid.as_str(), e.eng)).or_default() += e.util;
    }
    by.values().copied().reduce(f32::max).map(|v| v.clamp(0.0, 100.0))
}

/// Polled by the dock about once a second, only while the strip is visible.
#[tauri::command(async)]
pub fn telemetry_sample() -> Telemetry {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows::Win32::System::Threading::GetSystemTimes;

    let mut guard = SAMPLER.lock().unwrap_or_else(|e| e.into_inner());
    let s = guard.get_or_insert_with(|| Sampler { counters: crate::modules::perfcheck::sys::Counters::open(None), prev: None });
    let mut t = Telemetry::default();

    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_ok() {
        // Kernel time includes idle time.
        let now = (ft(idle), ft(kernel) + ft(user));
        t.cpu = s.prev.and_then(|p| cpu_pct(p, now));
        s.prev = Some(now);
    }
    if let Some(c) = s.counters.as_mut() {
        t.gpu = c.sample().engines.as_deref().and_then(gpu_pct);
    }
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() {
        t.ram = Some(m.dwMemoryLoad as f32);
    }
    if let Some(live) = crate::modules::perfcheck::status() {
        t.fps = live.fps;
        t.game = Some(live.game);
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::perfcheck::sys::Engine;

    fn area(name: &str) -> WorkArea {
        WorkArea { name: name.into(), x: 0, y: 0, w: 100, h: 100, scale: 1.0 }
    }

    #[test]
    fn picks_saved_then_primary_then_first() {
        let a = [area("A"), area("B")];
        assert_eq!(pick(&a, "B", Some("A")).unwrap().name, "B");
        assert_eq!(pick(&a, "gone", Some("B")).unwrap().name, "B");
        assert_eq!(pick(&a, "", None).unwrap().name, "A");
        assert!(pick(&[], "A", None).is_none());
    }

    #[test]
    fn cpu_percent() {
        assert_eq!(cpu_pct((0, 0), (50, 100)), Some(50.0));
        assert_eq!(cpu_pct((0, 0), (0, 0)), None);
        assert_eq!(cpu_pct((10, 10), (5, 20)), None);
    }

    #[test]
    fn gpu_percent_sums_processes_per_engine() {
        let e = |pid, luid: &str, eng, util| Engine { pid, luid: luid.into(), eng, util };
        let rows = [e(1, "a", 0, 30.0), e(2, "a", 0, 25.0), e(1, "a", 1, 70.0), e(3, "b", 0, 10.0)];
        assert_eq!(gpu_pct(&rows), Some(70.0));
        let rows = [e(1, "a", 0, 80.0), e(2, "a", 0, 40.0)];
        assert_eq!(gpu_pct(&rows), Some(100.0));
        assert_eq!(gpu_pct(&[]), None);
    }
}
