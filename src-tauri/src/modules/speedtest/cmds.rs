//! Tauri commands for the speed test and "Your connection". Progress and
//! the end of a test come as `speed-progress` events carrying a `Status`.

use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use super::run::{self, Cx, Plan, Via};
use super::server::Cloudflare;
use super::{ndt7, History, Mode, ServerKind, Status};
use crate::modules::{jobs, perfcheck};
use crate::netinfo::{self, Connection, Hops, LinkInfo, Public};
use crate::AppState;

type CmdResult<T> = Result<T, String>;

pub const EVENT: &str = "speed-progress";

const CHECK_BUSY: &str = "A bottleneck check is running. Run the speed test once it finishes, so the two don't spoil each other.";
const GAME_BUSY: &str = "Close your game first: the speed test fills your line and would make the game lag.";
const HALT_CHECK: &str = "A bottleneck check started, so the speed test stopped. Nothing was saved. Run it again when the check is done.";
const HALT_GAME: &str = "A game started, so the speed test stopped to keep your line free. Nothing was saved. Run it again after you play.";
const CRASHED: &str = "The speed test hit a problem in FX and stopped. Nothing was saved. Try again.";
const NEEDS_CONSENT: &str = "M-Lab publishes each test's IP address and time. Press Start again and agree to that first, or pick Cloudflare.";

/// The server the user picked last: "cloudflare" or "mlab".
const PICKED: &str = "speed:server";
/// "1" once the user agreed that M-Lab publishes each test's IP address and time.
const MLAB_CONSENT: &str = "speed:mlab_consent";

fn picked(state: &AppState) -> ServerKind {
    state.db.get_setting(PICKED).ok().flatten().and_then(|v| serde_json::from_value(serde_json::Value::String(v)).ok()).unwrap_or_default()
}

fn mlab_consent(state: &AppState) -> bool {
    state.db.get_setting(MLAB_CONSENT).ok().flatten().as_deref() == Some("1")
}

fn game_running(state: &AppState) -> bool {
    state.running.lock().map(|r| !r.is_empty()).unwrap_or(true)
}

fn cooldown_text(s: u32) -> String {
    let when = match s {
        0..120 => format!("{s} seconds"),
        120..7200 => format!("{} minutes", s.div_ceil(60)),
        _ => format!("{} hours", s.div_ceil(3600)),
    };
    format!("You can run another test on this server in {when}, so it isn't asked too often.")
}

/// The longest Retry-After FX honours (FX forgets the wait when it closes anyway).
const MAX_WAIT_S: u64 = 24 * 3600;

/// Why a test on `server` can't start now, or None.
fn why_not(state: &AppState, server: ServerKind) -> Option<String> {
    if game_running(state) {
        return Some(GAME_BUSY.into());
    }
    if perfcheck::is_active() {
        return Some(CHECK_BUSY.into());
    }
    if let Some(k) = jobs::current() {
        return Some(k.busy_text().into());
    }
    match super::cooldown_left(server) {
        0 => None,
        s => Some(cooldown_text(s)),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModeInfo {
    pub mode: Mode,
    /// The most this mode uses; most lines use less. None when only time
    /// bounds it (M-Lab Standard: about 10 s each way).
    pub bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preflight {
    /// The server the rest is for: the one asked about, else the one picked last.
    pub server: ServerKind,
    /// The user agreed to M-Lab publishing each test's IP address and time.
    pub mlab_consent: bool,
    /// The adapter the test would run over; None without a route to the internet.
    pub link: Option<LinkInfo>,
    /// Windows' metered setting; None when it doesn't say.
    pub metered: Option<bool>,
    pub game_running: bool,
    /// Seconds until another test may start on this server.
    pub cooldown_s: u32,
    pub can_start: bool,
    /// Ready to show when `can_start` is false.
    pub why_not: Option<String>,
    /// Light on a metered connection.
    pub suggested: Mode,
    pub modes: Vec<ModeInfo>,
}

/// What the Start button needs to know, for `server` (the picker's choice,
/// which is remembered) or else the server picked last. Reads Windows and
/// FX's settings only; nothing is sent.
#[tauri::command]
pub async fn speed_preflight(state: State<'_, AppState>, server: Option<ServerKind>) -> CmdResult<Preflight> {
    if let Some(s) = server {
        let key = serde_json::to_value(s).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
        let _ = state.db.set_setting(PICKED, &key);
    }
    let server = server.unwrap_or_else(|| picked(&state));
    let (link, metered) = tauri::async_runtime::spawn_blocking(|| (netinfo::link(None), super::link::metered())).await.map_err(|e| e.to_string())?;
    let why = if link.is_none() { Some(run::NO_NET.to_string()) } else { why_not(&state, server) };
    Ok(Preflight {
        server,
        mlab_consent: mlab_consent(&state),
        link,
        metered,
        game_running: game_running(&state),
        cooldown_s: super::cooldown_left(server),
        can_start: why.is_none(),
        why_not: why,
        suggested: if metered == Some(true) { Mode::Light } else { Mode::Standard },
        modes: [Mode::Standard, Mode::Light].into_iter().map(|mode| ModeInfo { mode, bytes: Plan::of(mode, server).bytes() }).collect(),
    })
}

/// Records whether the user agreed that M-Lab publishes each test's IP
/// address and time. Asked once, before the first M-Lab test.
#[tauri::command]
pub fn speed_mlab_consent(state: State<'_, AppState>, yes: bool) -> CmdResult<()> {
    state.db.set_setting(MLAB_CONSENT, if yes { "1" } else { "0" }).map_err(|e| e.to_string())
}

/// Opens M-Lab's privacy policy in the browser, for the consent question.
/// The address is fixed here; the page can't pass one.
#[tauri::command]
pub fn speed_mlab_privacy() -> CmdResult<()> {
    crate::win::shell_open("https://www.measurementlab.net/privacy/", None, None).map_err(|e| e.to_string())
}

fn halt(app: &AppHandle) -> Option<&'static str> {
    if perfcheck::is_active() {
        return Some(HALT_CHECK);
    }
    game_running(&app.state::<AppState>()).then_some(HALT_GAME)
}

/// Starts a test on `server` (Cloudflare when not given) and returns its id
/// at once; progress and the end come as `speed-progress` events.
#[tauri::command]
pub async fn speed_start(app: AppHandle, state: State<'_, AppState>, mode: Mode, server: Option<ServerKind>) -> CmdResult<u64> {
    let server = server.unwrap_or_default();
    if server == ServerKind::Mlab && !mlab_consent(&state) {
        return Err(NEEDS_CONSENT.into());
    }
    if let Some(why) = why_not(&state, server) {
        return Err(why);
    }
    let claim = jobs::claim(jobs::Kind::Net)?;
    let conn = tauri::async_runtime::spawn_blocking(netinfo::connection).await.map_err(|e| e.to_string())?;
    if conn.link.is_none() {
        return Err(run::NO_NET.into());
    }
    let plan = Plan::of(mode, server);
    let (id, stop) = super::begin(mode, server, plan, conn.link.as_ref().map(|l| l.kind));
    let stopped = stop.clone();
    let (a, b) = (app.clone(), app.clone());
    let via = match server {
        ServerKind::Cloudflare => Via::Http(Arc::new(Cloudflare::new())),
        ServerKind::Mlab => Via::Ndt7(ndt7::Locate::mlab()),
    };
    let cx = Cx {
        via,
        plan,
        stop,
        halt: Box::new(move || halt(&a)),
        report: Box::new(move |live| {
            super::progress(live);
            let _ = b.emit(EVENT, Status::Running(Box::new(live.clone())));
        }),
        dns_server: netinfo::dns_target(&conn),
        link: conn.link,
    };
    let db = state.db.clone();
    let _ = app.emit(EVENT, super::status());
    tauri::async_runtime::spawn(async move {
        // Held until the test ends, panics included.
        let _claim = claim;
        let out = tauri::async_runtime::spawn(async move { run::run(&cx, id, mode).await }).await;
        let mut wait = Duration::ZERO;
        let status = match out {
            // Stop pressed as the last phase ended: still nothing is saved.
            Ok(Ok(_)) if stopped.load(std::sync::atomic::Ordering::Relaxed) => Status::Stopped { id, why: run::Stop::User.text(), refused_by: None },
            Ok(Ok(result)) => Status::Done { id, run_id: super::save(&db, &result), result: Box::new(result) },
            Ok(Err(stop)) => {
                let refused_by = match stop {
                    run::Stop::Refused(r) => {
                        // For the dev log: which server, request, code, any Retry-After. Nothing about the user.
                        eprintln!("speed test refused: {r:?}");
                        wait = Duration::from_secs(r.retry_after_s.unwrap_or(0).min(MAX_WAIT_S));
                        Some(r.by)
                    }
                    _ => None,
                };
                Status::Stopped { id, why: stop.text(), refused_by }
            }
            Err(_) => Status::Stopped { id, why: CRASHED.into(), refused_by: None },
        };
        super::end(status.clone(), server, wait);
        let _ = app.emit(EVENT, status);
    });
    Ok(id)
}

/// Stops the running test at once. Nothing is saved.
#[tauri::command]
pub fn speed_stop() {
    super::stop();
}

/// Where the test stands, for a page that opens while one runs.
#[tauri::command]
pub fn speed_status() -> Status {
    super::status()
}

#[tauri::command]
pub fn speed_history(state: State<'_, AppState>) -> CmdResult<History> {
    super::history(&state.db).map_err(|e| e.to_string())
}

/// Deletes one stored speed test result.
#[tauri::command]
pub fn speed_delete(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    // Only ids from this list: the table also holds the PC speed check's results.
    let known = state.db.speed_runs(super::KIND).map_err(|e| e.to_string())?.iter().any(|r| r.0 == id);
    if !known {
        return Err("That result is already gone.".into());
    }
    state.db.delete_speed_run(id).map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Export<'a> {
    app: &'static str,
    what: &'static str,
    runs: Vec<&'a super::Run>,
}

/// Saves one result (`id`) or all of them as JSON where the user picks.
/// Returns the file name, or None when the user cancelled.
#[tauri::command]
pub async fn speed_export(app: AppHandle, state: State<'_, AppState>, id: Option<i64>) -> CmdResult<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let all = super::runs(&state.db).map_err(|e| e.to_string())?;
    let runs: Vec<&super::Run> = all.iter().filter(|r| id.is_none_or(|i| r.id == i)).collect();
    if runs.is_empty() {
        return Err("There's no speed test result to save yet. Run a test first.".into());
    }
    let (y, m, d, _) = super::link::local_time();
    let name = format!("fx-speed-{y:04}-{m:02}-{d:02}.json");
    let Some(path) = app.dialog().file().set_file_name(&name).add_filter("Speed test results", &["json"]).blocking_save_file() else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&Export { app: "FX Launcher", what: "Internet speed test results", runs }).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|_| "FX couldn't write that file. Pick another folder and try again.".to_string())?;
    Ok(Some(path.file_name().map_or(name, |n| n.to_string_lossy().into_owned())))
}

// ---------- Your connection ----------

/// The local side: adapter, link, router, DNS servers, IPv6. Nothing is sent.
#[tauri::command]
pub async fn connection_info() -> CmdResult<Connection> {
    tauri::async_runtime::spawn_blocking(netinfo::connection).await.map_err(|e| e.to_string())
}

/// On click: the public address, provider and city, asked of Cloudflare.
/// Returned to the page only; never stored or logged.
#[tauri::command]
pub async fn connection_public() -> CmdResult<Public> {
    netinfo::public().await.map_err(String::from)
}

/// On click: router and provider times, the DNS lookup time, and whether
/// the provider shares one address between customers.
#[tauri::command]
pub async fn connection_times() -> CmdResult<Hops> {
    Ok(netinfo::times().await)
}
