//! "System Scan & Optimizer" module.
//!
//! Inert by default. When enabled per item ("Run Optimizer on Launch &
//! Auto-Revert on Exit") it can:
//!   * switch to the High Performance power plan and restore the previous one;
//!   * run your own before/after command (PowerShell, Python, an .exe...).
//!     Only for games under the Standard compatibility policy (see compat.rs):
//!     with anti-cheat detected, possible or unknown they are skipped.
//!
//! The quick scan is read-only and mirrors part of SCAN-METHOD.md.

use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::LaunchHook;
use crate::db::Db;
use crate::interventions::{self, Authorization, Entry, Event, Scope, COMMAND_WHY, POWER_PLAN_WHY};
use crate::models::Item;

fn power_entry(event: Event, item_id: Option<i64>, outcome: &str) -> Entry {
    let (r, e, u) = POWER_PLAN_WHY;
    let mut x = Entry::new("power_plan", event, Scope::Session, Authorization::Setting).why(r, e, u).outcome(outcome);
    x.item_id = item_id;
    x
}

pub(crate) fn command_entry(action: &str, item_id: Option<i64>, res: &Result<CommandOutput>) -> Entry {
    let (r, e, u) = COMMAND_WHY;
    let (event, outcome) = match res {
        Ok(o) if o.timed_out => (Event::Failed, "Stopped: took longer than the time limit.".to_string()),
        Ok(o) if o.code == Some(0) => (Event::Applied, "Finished (exit code 0).".to_string()),
        Ok(o) => (Event::Failed, format!("Exit code {:?}.", o.code)),
        Err(err) => (Event::Failed, format!("{err:#}")),
    };
    let mut x = Entry::new(action, event, Scope::Session, Authorization::Setting).why(r, e, u).outcome(outcome);
    x.item_id = item_id;
    x
}

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CONFIG_KEY: &str = "module.optimizer";
/// Windows' built-in High Performance scheme.
pub(crate) const HIGH_PERF_GUID: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OptimizerConfig {
    /// Switch to High Performance for the session, then restore.
    pub power_plan_boost: bool,
    /// Command line run before launch, e.g. `powershell -File C:\tools\opt.ps1 -Apply`.
    pub before_command: String,
    /// Command line run after exit to revert.
    pub after_command: String,
    /// Command line for the "Run external scan" button.
    pub scan_command: String,
    pub command_timeout_secs: u64,
    /// Pause background Wi-Fi searches while a boosted Standard game runs (W4).
    pub wifi_scan_hold: bool,
}

impl Default for OptimizerConfig {
    fn default() -> Self {
        Self {
            power_plan_boost: false,
            before_command: String::new(),
            after_command: String::new(),
            scan_command: String::new(),
            command_timeout_secs: 60,
            wifi_scan_hold: false,
        }
    }
}

pub fn load_config(db: &Db) -> OptimizerConfig {
    db.get_setting(CONFIG_KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save_config(db: &Db, cfg: &OptimizerConfig) -> Result<()> {
    db.set_setting(CONFIG_KEY, &serde_json::to_string(cfg)?)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandOutput {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

/// Item details reach the user's command line through `%FX_*%`, which cmd
/// expands *before* parsing, so a game named `A & calc` would run `calc`.
/// Strip the characters cmd treats as syntax.
fn cmd_safe(v: &str) -> String {
    v.chars().filter(|c| !matches!(c, '&' | '|' | '<' | '>' | '^' | '%' | '!' | '"' | '\r' | '\n')).collect()
}

/// Runs a user-configured command line through `cmd /C` with a timeout.
/// Item details are exposed as FX_* environment variables, and under the
/// older NEXUS_* names so existing scripts keep working.
pub fn run_command_line(line: &str, phase: &str, item: Option<&Item>, timeout: Duration) -> Result<CommandOutput> {
    let mut cmd = Command::new("cmd.exe");
    cmd.raw_arg(format!("/D /S /C \"{line}\""))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);
    let mut vars = vec![("PHASE", phase.to_string())];
    if let Some(i) = item {
        vars.extend([
            ("ITEM_ID", i.id.to_string()),
            ("ITEM_NAME", cmd_safe(&i.name)),
            ("ITEM_PATH", cmd_safe(i.path.as_deref().unwrap_or(""))),
            ("ITEM_URI", cmd_safe(i.launch_uri.as_deref().unwrap_or(""))),
        ]);
    }
    for (k, v) in vars {
        cmd.env(format!("FX_{k}"), &v).env(format!("NEXUS_{k}"), v);
    }
    let mut child = cmd.spawn().map_err(|e| anyhow!("could not start command: {e}"))?;
    let mut out = child.stdout.take();
    let mut err = child.stderr.take();
    let out_t = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(o) = out.as_mut() {
            let _ = o.read_to_string(&mut s);
        }
        s
    });
    let err_t = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = err.as_mut() {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    let start = Instant::now();
    let mut timed_out = false;
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break Some(st);
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            timed_out = true;
            break child.wait().ok();
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    Ok(CommandOutput {
        code: status.and_then(|s| s.code()),
        stdout: out_t.join().unwrap_or_default(),
        stderr: err_t.join().unwrap_or_default(),
        timed_out,
    })
}

pub(crate) fn powercfg(args: &[&str]) -> Result<String> {
    let o = Command::new("powercfg").args(args).creation_flags(CREATE_NO_WINDOW).output()?;
    if !o.status.success() {
        return Err(anyhow!("powercfg {:?} failed", args));
    }
    Ok(String::from_utf8_lossy(&o.stdout).to_string())
}

/// Parses `powercfg /getactivescheme` output into (guid, name).
pub fn parse_active_scheme(out: &str) -> Option<(String, String)> {
    let colon = out.find(':')?;
    let rest = out[colon + 1..].trim();
    let guid: String = rest.chars().take_while(|c| c.is_ascii_hexdigit() || *c == '-').collect();
    if guid.len() != 36 {
        return None;
    }
    let name = rest.find('(').and_then(|a| rest.rfind(')').map(|b| rest[a + 1..b].to_string())).unwrap_or_default();
    Some((guid.to_ascii_lowercase(), name))
}

pub struct Optimizer;

/// (active boosted sessions, power plan to restore when the last one ends).
static BOOST: Mutex<(u32, String)> = Mutex::new((0, String::new()));

/// Ends one boosted session. True when no other boosted session is running,
/// i.e. the original plan should be restored now. After a restart the count
/// is 0, so crash-recovery reverts always restore.
fn release_boost() -> bool {
    let mut boost = BOOST.lock().unwrap_or_else(|e| e.into_inner());
    boost.0 = boost.0.saturating_sub(1);
    boost.0 == 0
}

impl LaunchHook for Optimizer {
    fn id(&self) -> &'static str {
        "optimizer"
    }

    fn on_before_launch(&self, db: &Db, item: &Item) -> Result<Value> {
        if !item.optimize_on_launch {
            return Ok(Value::Null);
        }
        let cfg = load_config(db);
        let mut state = json!({});
        let has_commands = !cfg.before_command.trim().is_empty() || !cfg.after_command.trim().is_empty();
        let commands_ok = !has_commands || {
            let compat = crate::compat::assess(item);
            if !compat.allows_user_commands() {
                state["notice"] = json!(format!("Your before/after commands were skipped. {}", compat.reason));
                let e = Entry::new("user_commands", Event::Skipped, Scope::Session, Authorization::Policy)
                    .item(item.id)
                    .why(&compat.reason, "Nothing runs, so nothing changes.", "Nothing to undo.");
                interventions::log(db, e);
            }
            compat.allows_user_commands()
        };
        if cfg.power_plan_boost {
            let mut boost = BOOST.lock().unwrap_or_else(|e| e.into_inner());
            if boost.0 > 0 {
                // Another session already boosted: share its original plan.
                boost.0 += 1;
                state["prevScheme"] = json!(boost.1);
            } else {
                match powercfg(&["/getactivescheme"]).ok().as_deref().and_then(parse_active_scheme) {
                    Some((prev, _)) if prev == HIGH_PERF_GUID => {}
                    Some((prev, _)) => match powercfg(&["/setactive", HIGH_PERF_GUID]) {
                        Ok(_) => {
                            *boost = (1, prev.clone());
                            state["prevScheme"] = json!(prev);
                            interventions::log(db, power_entry(Event::Applied, Some(item.id), "Switched to High Performance."));
                        }
                        Err(e) => interventions::log(db, power_entry(Event::Failed, Some(item.id), &format!("Couldn't switch: {e:#}"))),
                    },
                    None => interventions::log(db, power_entry(Event::Failed, Some(item.id), "Couldn't read the current power plan, so nothing was changed.")),
                }
            }
        }
        if commands_ok && !cfg.before_command.trim().is_empty() {
            let res = run_command_line(&cfg.before_command, "before", Some(item), Duration::from_secs(cfg.command_timeout_secs));
            interventions::log(db, command_entry("before_command", Some(item.id), &res));
            match res {
                Ok(o) => state["beforeExit"] = json!(o.code),
                Err(e) => {
                    // Don't strand the power plan: undo it before reporting.
                    if let Some(prev) = state.get("prevScheme").and_then(Value::as_str) {
                        if release_boost() {
                            let r = powercfg(&["/setactive", prev]);
                            let (ev, out) = match &r {
                                Ok(_) => (Event::Reverted, "Restored: your before command failed to start.".to_string()),
                                Err(err) => (Event::Failed, format!("Couldn't restore: {err:#}")),
                            };
                            interventions::log(db, power_entry(ev, Some(item.id), &out));
                        }
                    }
                    return Err(e);
                }
            }
        }
        // Record the after command now so a later config edit cannot change
        // what gets run to revert this session.
        if commands_ok && !cfg.after_command.trim().is_empty() {
            state["afterCommand"] = json!(cfg.after_command);
            state["timeout"] = json!(cfg.command_timeout_secs);
        }
        Ok(state)
    }

    fn on_after_exit(&self, db: &Db, item: Option<&Item>, state: &Value) -> Result<()> {
        let mut errs = Vec::new();
        let item_id = item.map(|i| i.id);
        if let Some(prev) = state.get("prevScheme").and_then(Value::as_str) {
            if release_boost() {
                match powercfg(&["/setactive", prev]) {
                    Ok(_) => interventions::log(db, power_entry(Event::Reverted, item_id, "Your previous power plan is back.")),
                    Err(e) => {
                        interventions::log(db, power_entry(Event::Failed, item_id, &format!("Couldn't restore: {e:#}")));
                        errs.push(e.to_string());
                    }
                }
            }
        }
        if let Some(line) = state.get("afterCommand").and_then(Value::as_str) {
            let t = state.get("timeout").and_then(Value::as_u64).unwrap_or(60);
            let res = run_command_line(line, "after", item, Duration::from_secs(t));
            interventions::log(db, command_entry("after_command", item_id, &res));
            match res {
                Ok(o) if o.code != Some(0) => errs.push(format!("after command exited with {:?}", o.code)),
                Err(e) => errs.push(e.to_string()),
                _ => {}
            }
        }
        if errs.is_empty() {
            Ok(())
        } else {
            Err(anyhow!(errs.join("; ")))
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn item_values_cannot_inject_cmd_syntax() {
        assert_eq!(super::cmd_safe("Game & calc|x>y^%PATH%!\"\r\n"), "Game  calcxyPATH");
    }

    use super::*;

    #[test]
    fn commands_see_new_and_old_variable_names() {
        let o = run_command_line("echo %FX_PHASE%-%NEXUS_PHASE%", "scan", None, Duration::from_secs(10)).unwrap();
        assert_eq!(o.stdout.trim(), "scan-scan");
    }

    #[test]
    fn parses_powercfg_output() {
        let out = "Power Scheme GUID: 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c  (High performance)\r\n";
        let (g, n) = parse_active_scheme(out).unwrap();
        assert_eq!(g, HIGH_PERF_GUID);
        assert_eq!(n, "High performance");
        assert!(parse_active_scheme("garbage").is_none());
    }

    #[test]
    fn disabled_item_is_inert() {
        let db = Db::open_in_memory().unwrap();
        let item = Item {
            id: 1,
            name: "x".into(),
            kind: "game".into(),
            source: "manual".into(),
            path: None,
            launch_uri: None,
            args: None,
            working_dir: None,
            install_dir: None,
            steam_appid: None,
            artwork_path: None,
            icon_path: None,
            hero_path: None,
            category: None,
            favorite: false,
            hidden: false,
            optimize_on_launch: false,
            total_playtime_seconds: 0,
            last_played: None,
            added_at: 0,
        };
        assert_eq!(Optimizer.on_before_launch(&db, &item).unwrap(), Value::Null);
    }

    #[test]
    fn commands_skipped_when_anti_cheat_is_unknown() {
        let db = Db::open_in_memory().unwrap();
        let cfg = OptimizerConfig { before_command: "exit 0".into(), after_command: "exit 0".into(), ..Default::default() };
        save_config(&db, &cfg).unwrap();
        // A game with no install folder: anti-cheat can't be ruled out.
        let item = Item {
            id: 1,
            name: "x".into(),
            kind: "game".into(),
            source: "manual".into(),
            path: None,
            launch_uri: None,
            args: None,
            working_dir: None,
            install_dir: None,
            steam_appid: None,
            artwork_path: None,
            icon_path: None,
            hero_path: None,
            category: None,
            favorite: false,
            hidden: false,
            optimize_on_launch: true,
            total_playtime_seconds: 0,
            last_played: None,
            added_at: 0,
        };
        let st = Optimizer.on_before_launch(&db, &item).unwrap();
        assert!(st.get("beforeExit").is_none() && st.get("afterCommand").is_none());
        assert!(st["notice"].as_str().unwrap().contains("skipped"));
        // The skip is in the intervention log, with the policy as authority.
        let log = crate::interventions::list(&db, 10);
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].action, "user_commands");
        assert_eq!(log[0].event, crate::interventions::Event::Skipped);
        assert_eq!(log[0].authorization, crate::interventions::Authorization::Policy);
        assert_eq!(log[0].item_id, Some(1));
        assert!(!log[0].reason.is_empty());
    }
}
