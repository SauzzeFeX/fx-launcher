//! Launches items, watches their processes, records playtime, and runs the
//! module hooks around the session.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};

use crate::models::{now_unix, Item, LaunchEvent};
use crate::procs::{Proc, ProcReader};
use crate::scanners::filters::is_broad_dir;
use crate::{tray, win, AppState};

/// How long to wait for a URI-launched game's process to appear (store
/// launchers may update first).
const APPEAR_TIMEOUT: Duration = Duration::from_secs(180);
const POLL: Duration = Duration::from_secs(2);
/// Consecutive empty polls before a session counts as ended. Covers the gap
/// when a launcher hands over to the real game exe.
const EXIT_MISSES: u32 = 3;
const ERROR_ELEVATION_REQUIRED: i32 = 740;

fn emit(app: &AppHandle, id: i64, state: &str, message: Option<String>) {
    let _ = app.emit("launch-state", LaunchEvent { id, state: state.into(), message });
}

pub fn emit_item(app: &AppHandle, id: i64) {
    let st = app.state::<AppState>();
    if let Ok(Some(item)) = st.db.get_item(id) {
        let _ = app.emit("item-updated", item);
    }
}

/// Starts a session. Returns a notice when the selected game version was
/// uninstalled and another installed version is started instead.
pub fn launch(app: &AppHandle, id: i64) -> Result<Option<String>, String> {
    let st = app.state::<AppState>();
    let mut item = st.db.get_item(id).map_err(|e| e.to_string())?.ok_or("item not found")?;
    let mut notice = None;
    if let Some((path, wd, name)) = crate::versions::repair_target(&item) {
        st.db.set_target(id, &path, wd.as_ref().map(|w| w.as_deref())).map_err(|e| e.to_string())?;
        item.path = Some(path);
        if let Some(w) = wd {
            item.working_dir = w;
        }
        if let Ok(Some(updated)) = st.db.get_item(id) {
            let _ = app.emit("item-updated", &updated);
        }
        notice = Some(format!("The version you picked for {} isn't installed any more, so {name} was started instead.", item.name));
    }
    {
        let mut running = st.running.lock().unwrap_or_else(|e| e.into_inner());
        if !running.insert(id) {
            return Err(format!("{} is already running", item.name));
        }
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let _guard = SessionGuard { app: app.clone(), id };
        run_session(&app, item);
    });
    Ok(notice)
}

/// Clears the running flag even if the session thread panics.
struct SessionGuard {
    app: AppHandle,
    id: i64,
}

impl Drop for SessionGuard {
    fn drop(&mut self) {
        finish(&self.app, self.id);
        if std::thread::panicking() {
            emit(&self.app, self.id, "error", Some("The launch session stopped unexpectedly.".into()));
            tray::refresh(&self.app);
        }
    }
}

fn run_session(app: &AppHandle, item: Item) {
    let st = app.state::<AppState>();
    let mut hook_states = HashMap::new();
    // Every launch, boosted or not: a Strict game ends the Wi-Fi scan hold.
    crate::modules::wifihold::game_starting(&item);
    if item.optimize_on_launch {
        emit(app, item.id, "optimizing", None);
        let (states, errors) = st.hooks.before_launch(&st.db, &item);
        // Notices: things a hook deliberately didn't do (e.g. commands skipped
        // for an anti-cheat game), so the user knows why.
        let mut notes: Vec<String> = states.values().filter_map(|v| v.get("notice").and_then(|n| n.as_str())).map(String::from).collect();
        hook_states = states;
        if !errors.is_empty() {
            notes.push(format!("Game boost warnings: {}", errors.join("; ")));
        }
        if !notes.is_empty() {
            emit(app, item.id, "optimizing", Some(notes.join(" ")));
        }
    }

    emit(app, item.id, "launching", None);
    let child_pid = match spawn_target(&item) {
        Ok(pid) => {
            crate::modules::perfcheck::launched(item.id);
            crate::modules::perfcheck::auto_start(app, &item);
            pid
        }
        Err(e) => {
            crate::modules::perfcheck::launch_failed(item.id, &format!("{} couldn't be started: {e}", item.name));
            let mut msg = format!("Launch failed: {e}");
            crate::modules::wifihold::game_ended(item.id, true);
            if !hook_states.is_empty() {
                let errs = st.hooks.after_exit(&st.db, item.id, Some(&item), &hook_states);
                if !errs.is_empty() {
                    msg.push_str(&format!(" Revert errors: {}", errs.join("; ")));
                }
            }
            finish(app, item.id);
            emit(app, item.id, "error", Some(msg));
            return;
        }
    };

    let _ = st.db.mark_played(item.id, now_unix());
    emit_item(app, item.id);
    tray::refresh(app);

    let watch = Watch::for_item(&item, child_pid);
    let state;
    let mut message = None;
    if watch.is_trackable() {
        emit(app, item.id, "running", None);
        match watch.wait() {
            Some(secs) => {
                let _ = st.db.add_playtime(item.id, secs);
                state = "exited";
            }
            None => {
                state = "untracked";
                message = Some("Couldn't detect the game's process, so playtime wasn't recorded.".into());
            }
        }
    } else {
        state = "untracked";
        message = Some("This item can't be tracked (no install folder), so playtime isn't recorded.".into());
    }

    crate::modules::wifihold::game_ended(item.id, state == "exited");
    if !hook_states.is_empty() {
        let errs = st.hooks.after_exit(&st.db, item.id, Some(&item), &hook_states);
        if !errs.is_empty() {
            message = Some(format!("Revert errors: {}", errs.join("; ")));
        }
    }
    finish(app, item.id);
    emit_item(app, item.id);
    emit(app, item.id, state, message);
    tray::refresh(app);
}

fn finish(app: &AppHandle, id: i64) {
    let st = app.state::<AppState>();
    st.running.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
}

/// Starts the item. Returns the child PID when we spawned the exe directly.
fn spawn_target(item: &Item) -> anyhow::Result<Option<u32>> {
    if let Some(uri) = item.launch_uri.as_deref() {
        win::shell_open(uri, None, None)?;
        return Ok(None);
    }
    let path = item.path.as_deref().ok_or_else(|| anyhow::anyhow!("no launch target"))?;
    let p = Path::new(path);
    if !p.exists() {
        return Err(anyhow::anyhow!("{path} no longer exists"));
    }
    if let Some((bnet, id)) = crate::versions::bnet_launch(item) {
        // The game's own exe would only open Battle.net. Returns no PID: the
        // game is found by its install folder once Battle.net starts it.
        use std::os::windows::process::CommandExt;
        let arg = format!("--exec=\"launch {id}\"");
        let mut cmd = Command::new(&bnet);
        cmd.raw_arg(&arg);
        if let Some(d) = bnet.parent() {
            cmd.current_dir(d);
        }
        return match cmd.spawn() {
            Ok(_) => Ok(None),
            Err(e) if e.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED) => {
                win::shell_open(&bnet.to_string_lossy(), Some(&arg), None)?;
                Ok(None)
            }
            Err(e) => Err(e.into()),
        };
    }
    let workdir = item
        .working_dir
        .clone()
        .filter(|d| Path::new(d).is_dir())
        .or_else(|| p.parent().map(|d| d.to_string_lossy().to_string()));
    let is_exe = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    if !is_exe {
        win::shell_open(path, item.args.as_deref(), workdir.as_deref())?;
        return Ok(None);
    }
    let mut cmd = Command::new(p);
    if let Some(a) = item.args.as_deref().filter(|a| !a.trim().is_empty()) {
        use std::os::windows::process::CommandExt;
        cmd.raw_arg(a);
    }
    if let Some(d) = &workdir {
        cmd.current_dir(d);
    }
    match cmd.spawn() {
        Ok(child) => Ok(Some(child.id())),
        Err(e) if e.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED) => {
            // Needs admin: let the shell show the UAC prompt.
            win::shell_open(path, item.args.as_deref(), workdir.as_deref())?;
            Ok(None)
        }
        Err(e) => Err(e.into()),
    }
}

fn norm(p: &Path) -> String {
    p.to_string_lossy().to_ascii_lowercase().replace('/', "\\")
}

pub(crate) struct Watch {
    pid: Option<u32>,
    exe: Option<String>,
    exe_name: Option<String>,
    dir: Option<String>,
}

impl Watch {
    pub(crate) fn for_item(item: &Item, pid: Option<u32>) -> Self {
        let exe_path = item
            .path
            .as_deref()
            .map(PathBuf::from)
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")));
        // Games are matched by install folder (launchers spawn child exes);
        // apps only by their own exe so that e.g. a shared folder doesn't
        // keep a session alive.
        let dir = if item.kind == "game" {
            item.install_dir
                .as_deref()
                .map(PathBuf::from)
                .or_else(|| exe_path.as_ref().and_then(|p| p.parent().map(Path::to_path_buf)))
                .filter(|d| !is_broad_dir(d) && d.is_dir())
                .map(|d| norm(&d).trim_end_matches('\\').to_string() + "\\")
        } else {
            None
        };
        // A launch exe outside the install folder is a launcher/bootstrapper
        // (e.g. Riot Client) that may outlive the game: track the folder only.
        let exe_outside = dir.as_deref().is_some_and(|d| exe_path.as_deref().is_some_and(|p| !norm(p).starts_with(d)));
        let (pid, exe_path) = if exe_outside { (None, None) } else { (pid, exe_path) };
        Self {
            pid,
            exe_name: exe_path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_ascii_lowercase()),
            exe: exe_path.as_deref().map(norm),
            dir,
        }
    }

    pub(crate) fn is_trackable(&self) -> bool {
        self.pid.is_some() || self.exe.is_some() || self.dir.is_some()
    }

    /// `exe` is the process's full path when Windows could name it.
    pub(crate) fn matches(&self, pid: u32, name: &str, exe: Option<&str>) -> bool {
        if self.pid == Some(pid) {
            return true;
        }
        match exe {
            Some(e) => {
                let e = norm(Path::new(e));
                self.exe.as_deref() == Some(e.as_str())
                    || self.dir.as_deref().is_some_and(|d| e.starts_with(d))
                    // Network paths come back as \\server\share even when the
                    // game was added from a mapped drive letter: fall back to name.
                    || (e.starts_with(r"\\") && self.exe_name.as_deref().is_some_and(|n| name.eq_ignore_ascii_case(n)))
            }
            None => self.exe_name.as_deref().is_some_and(|n| name.eq_ignore_ascii_case(n)),
        }
    }

    /// PIDs in `procs` that belong to this session. Paths come from a
    /// system query; no process is opened.
    pub(crate) fn pids_in(&self, r: &mut ProcReader, procs: &[Proc]) -> Vec<u32> {
        let need_path = self.exe.is_some() || self.dir.is_some();
        procs
            .iter()
            .filter(|p| p.pid != 0)
            .filter(|p| {
                let exe = if need_path && self.pid != Some(p.pid) { r.image_path(p) } else { None };
                self.matches(p.pid, &p.name, exe.as_deref())
            })
            .map(|p| p.pid)
            .collect()
    }

    /// Blocks until the session ends. Returns playtime in seconds, or None if
    /// the process never appeared.
    fn wait(&self) -> Option<i64> {
        let mut reader = ProcReader::default();
        let none = std::collections::HashSet::new();
        let start = Instant::now();
        let mut first_seen: Option<Instant> = None;
        let mut last_seen = Instant::now();
        let mut misses = 0;
        let mut failures = 0;
        loop {
            // A failed snapshot counts as "still running" rather than an exit,
            // but not forever (about 5 minutes of failures ends the session).
            let alive = match reader.snapshot(&none) {
                Some(procs) => {
                    failures = 0;
                    !self.pids_in(&mut reader, &procs).is_empty()
                }
                None => {
                    failures += 1;
                    first_seen.is_some() && failures < 150
                }
            };
            if alive {
                let now = Instant::now();
                first_seen.get_or_insert(now);
                last_seen = now;
                misses = 0;
            } else if first_seen.is_some() {
                misses += 1;
                if misses >= EXIT_MISSES {
                    break;
                }
            } else if start.elapsed() > APPEAR_TIMEOUT {
                return None;
            }
            std::thread::sleep(POLL);
        }
        first_seen.map(|f| last_seen.duration_since(f).as_secs() as i64)
    }
}
