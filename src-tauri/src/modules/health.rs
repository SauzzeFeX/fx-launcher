//! PC Health Check: read-only checks written for gamers who aren't PC
//! experts, plus a few safe 1-click fixes.
//!
//! Rules (see SCAN-METHOD.md):
//!   * The scan never changes anything.
//!   * 1-click fixes only touch per-user (HKCU) settings, and the previous
//!     value (including "not set") is saved to the database *before* writing,
//!     so every fix can be undone exactly.
//!   * One exception: "Enable frame timing" adds the user to Windows'
//!     "Performance Log Users" group. Windows asks for permission first
//!     (an admin prompt), and undo removes the membership again.
//!   * Anything riskier (BIOS, drivers, refresh rate, system-wide settings)
//!     only gets a "Show me" link to the right Windows page or plain steps.

use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

use super::optimizer::{parse_active_scheme, powercfg, HIGH_PERF_GUID};
use crate::db::Db;
use crate::models::Item;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const POWER_SAVER_GUID: &str = "a1841308-3541-4fab-bc81-f71556f20b4a";
const UNDO_KEY: &str = "module.health.undo";
const PROBE: &str = include_str!("health_probe.ps1");
/// "added" when FX Launcher put the user in Performance Log Users (undoable),
/// "existing" when they were already in it but haven't signed in again since.
pub(crate) const FRAMETIMING_KEY: &str = "module.health.frametiming";

// ---------- report types ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    pub label: String,
    /// Fix id for `fix`, a URL/URI for `link`.
    pub target: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthCheck {
    pub id: String,
    pub category: String,
    pub title: String,
    pub value: String,
    /// critical | warn | good | info
    pub status: String,
    /// Plain-language explanation: what it means and why it matters.
    pub why: String,
    /// Safe 1-click fix (HKCU only, undoable).
    pub fix: Option<Action>,
    /// Set when a fix from this app is in effect and can be undone.
    pub undo: Option<String>,
    /// "Show me": opens the right Windows settings page or vendor site.
    pub link: Option<Action>,
    /// Step-by-step instructions for things we won't change automatically.
    pub steps: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryRow {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthReport {
    pub summary: Vec<SummaryRow>,
    pub checks: Vec<HealthCheck>,
}

fn chk(id: &str, category: &str, title: &str, value: impl Into<String>, status: &str, why: impl Into<String>) -> HealthCheck {
    HealthCheck {
        id: id.into(),
        category: category.into(),
        title: title.into(),
        value: value.into(),
        status: status.into(),
        why: why.into(),
        fix: None,
        undo: None,
        link: None,
        steps: Vec::new(),
    }
}

impl HealthCheck {
    fn link(mut self, label: &str, target: &str) -> Self {
        self.link = Some(Action { label: label.into(), target: target.into() });
        self
    }
    fn fix(mut self, label: &str, id: &str) -> Self {
        self.fix = Some(Action { label: label.into(), target: id.into() });
        self
    }
    fn steps(mut self, steps: &[&str]) -> Self {
        self.steps = steps.iter().map(|s| s.to_string()).collect();
        self
    }
}

/// Targets the "Show me" button may open. Anything else is refused.
pub fn link_allowed(target: &str) -> bool {
    if target.starts_with("ms-settings:") || target == "windowsdefender://coreisolation" {
        return target.chars().all(|c| c.is_ascii_alphanumeric() || ":-/".contains(c));
    }
    const HOSTS: &[&str] = &["www.nvidia.com", "www.amd.com", "www.intel.com"];
    reqwest::Url::parse(target).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some_and(|h| HOSTS.contains(&h)))
}

// ---------- small helpers ----------

fn reg_u32(hive: winreg::HKEY, path: &str, name: &str) -> Option<u32> {
    RegKey::predef(hive).open_subkey(path).ok()?.get_value::<u32, _>(name).ok()
}

fn reg_str(hive: winreg::HKEY, path: &str, name: &str) -> Option<String> {
    RegKey::predef(hive).open_subkey(path).ok()?.get_value::<String, _>(name).ok()
}

/// PowerShell emits a single object instead of a one-element array.
fn list(v: &Value) -> Vec<&Value> {
    match v {
        Value::Array(a) => a.iter().collect(),
        Value::Null => Vec::new(),
        other => vec![other],
    }
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn parse_date(s: &str) -> Option<i64> {
    let mut it = s.splitn(3, '-').map(|p| p.parse::<i64>().ok());
    Some(days_from_civil(it.next()??, it.next()??, it.next()??))
}

fn today() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64 / 86_400).unwrap_or(0)
}

/// Rated speed (MT/s) from a memory kit part number, when the vendor encodes
/// it: G.Skill `F4-3600C18`, Corsair `CMK16GX4M2B3200C16`, Kingston Fury
/// `KF436C16` / `KF560C40` (DDR5-6000), Crucial Ballistix `BL2K16G36C16`.
pub fn rated_ram_speed(part: &str) -> Option<u32> {
    let p = part.trim().to_ascii_uppercase();
    let b = p.as_bytes();
    let digits_at = |i: usize| b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    if let Some(rest) = p.strip_prefix("KF") {
        let n = rest.bytes().take_while(|c| c.is_ascii_digit()).count();
        if rest.as_bytes().get(n) == Some(&b'C') {
            // Generation digit, then speed in hundreds: KF4|36 = DDR4-3600.
            return if n == 3 { rest[1..3].parse::<u32>().ok().map(|v| v * 100) } else { None };
        }
    }
    // A 4-digit speed followed by a CAS latency ("3600C18").
    for i in 0..b.len() {
        if (i == 0 || !b[i - 1].is_ascii_digit()) && digits_at(i) == 4 && b.get(i + 4) == Some(&b'C') && b.get(i + 5).is_some_and(|c| c.is_ascii_digit()) {
            let v: u32 = p[i..i + 4].parse().ok()?;
            if (1600..=9600).contains(&v) {
                return Some(v);
            }
        }
    }
    // Ballistix: "...G36C16" -> 3600.
    if p.starts_with("BL") {
        for i in 1..b.len() {
            if b[i - 1] == b'G' && digits_at(i) == 2 && b.get(i + 2) == Some(&b'C') {
                return p[i..i + 2].parse::<u32>().ok().map(|v| v * 100);
            }
        }
    }
    None
}

/// NVIDIA's Windows driver version 32.0.16.1062 is the familiar "610.62".
fn nvidia_version(v: &str) -> Option<String> {
    let parts: Vec<&str> = v.split('.').collect();
    let tail = format!("{}{}", parts.get(2)?, parts.get(3)?);
    let tail = &tail[tail.len().checked_sub(5)?..];
    Some(format!("{}.{}", &tail[..3], &tail[3..]))
}

// ---------- probe ----------

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Runs the read-only CIM probe (GPU, RAM modules, disks, ...). Null on failure.
fn run_probe() -> Value {
    let utf16: Vec<u8> = PROBE.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let encoded = base64(&utf16);
    let exe = std::env::var("SystemRoot")
        .map(|r| format!(r"{r}\System32\WindowsPowerShell\v1.0\powershell.exe"))
        .unwrap_or_else(|_| "powershell.exe".into());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let out = Command::new(exe)
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &encoded])
            .stdin(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        let _ = tx.send(out);
    });
    match rx.recv_timeout(Duration::from_secs(45)) {
        Ok(Ok(o)) => serde_json::from_slice(String::from_utf8_lossy(&o.stdout).trim().as_bytes()).unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

// ---------- the scan ----------

const GFX: &str = "Graphics";
const DISPLAY: &str = "Display";
const POWER: &str = "Power";
const WIN: &str = "Windows settings";
const MEM: &str = "Memory";
const DISK: &str = "Storage";
const BG: &str = "Background apps";
const SYS: &str = "System health";
const NET: &str = "Network";

pub fn scan(db: &Db) -> HealthReport {
    let probe = run_probe();
    let undo = load_undo(db);
    let items = db.list_items().unwrap_or_default();
    let mut c: Vec<HealthCheck> = Vec::new();
    let mut summary: Vec<SummaryRow> = Vec::new();
    let row = |label: &str, value: String| SummaryRow { label: label.into(), value };

    // --- hardware summary
    if let Some(cpu) = probe.get("cpu").filter(|v| v.is_object()) {
        summary.push(row("Processor", format!("{} ({} cores)", s(&cpu["name"]), cpu["cores"].as_u64().unwrap_or(0))));
    }
    let gpus: Vec<&Value> = list(&probe["gpus"])
        .into_iter()
        .filter(|g| {
            let n = s(&g["name"]).to_ascii_lowercase();
            !["virtual", "remote", "parsec", "indirect", "citrix", "mirage"].iter().any(|x| n.contains(x))
        })
        .collect();
    if !gpus.is_empty() {
        summary.push(row("Graphics", gpus.iter().map(|g| s(&g["name"])).collect::<Vec<_>>().join(" + ")));
    }
    let modules = list(&probe["ram"]);
    let total_gb: f64 = modules.iter().filter_map(|m| m["gb"].as_f64()).sum();
    let total_gb = if total_gb > 0.0 { total_gb } else { crate::procs::total_memory() as f64 / 1_073_741_824.0 };
    let configured: Option<u32> = modules.iter().filter_map(|m| m["configured"].as_u64()).map(|v| v as u32).filter(|v| *v > 0).min();
    if total_gb > 0.0 {
        let speed = configured.map(|v| format!(" at {v} MT/s")).unwrap_or_default();
        summary.push(row("Memory", format!("{total_gb:.0} GB{speed}")));
    }
    if let Some(os) = probe.get("os").filter(|v| v.is_object()) {
        summary.push(row("Windows", format!("{} (build {})", s(&os["caption"]).trim_start_matches("Microsoft "), os["build"])));
    }

    // --- graphics driver
    let vendor_of = |g: &Value| {
        let pnp = s(&g["pnp"]).to_ascii_uppercase();
        if pnp.contains("VEN_10DE") {
            "NVIDIA"
        } else if pnp.contains("VEN_1002") {
            "AMD"
        } else if pnp.contains("VEN_8086") {
            "Intel"
        } else {
            ""
        }
    };
    let driver_page = |vendor: &str| match vendor {
        "NVIDIA" => "https://www.nvidia.com/en-us/geforce/drivers/",
        "AMD" => "https://www.amd.com/en/support/download/drivers.html",
        "Intel" => "https://www.intel.com/content/www/us/en/support/detect.html",
        _ => "ms-settings:windowsupdate",
    };
    if gpus.iter().any(|g| s(&g["name"]).eq_ignore_ascii_case("Microsoft Basic Display Adapter")) {
        c.push(
            chk("gpu-driver", GFX, "Graphics driver is missing", "Not installed", "critical",
                "Windows is using a basic fallback driver, so your graphics card can't run games properly. Installing the real driver is the single biggest fix for games that won't start or run very slowly.")
                .link("Get the driver", "ms-settings:windowsupdate")
                .steps(&["Open Windows Update and install everything it offers, including optional driver updates.", "If that doesn't fix it, download the driver from your graphics card maker's website (NVIDIA, AMD or Intel)."]),
        );
    } else {
        // The card games run on: prefer NVIDIA/AMD over integrated Intel.
        let main = gpus.iter().find(|g| vendor_of(g) == "NVIDIA").or_else(|| gpus.iter().find(|g| vendor_of(g) == "AMD")).or(gpus.first());
        if let Some(g) = main {
            let vendor = vendor_of(g);
            let ver = s(&g["driverVersion"]);
            let shown = if vendor == "NVIDIA" { nvidia_version(ver).unwrap_or_else(|| ver.to_string()) } else { ver.to_string() };
            match parse_date(s(&g["driverDate"])) {
                Some(d) => {
                    let age = today() - d;
                    let months = age / 30;
                    let value = format!("{shown} ({})", if months < 1 { "this month".to_string() } else { format!("{months} months old") });
                    let (status, why) = if age > 365 {
                        ("warn", "Your graphics driver is over a year old. New drivers often fix crashes and add speed-ups for recent games, so it's worth updating.")
                    } else if age > 180 {
                        ("info", "Your graphics driver is a few months old. If a new game crashes or runs badly, updating it is a good first step.")
                    } else {
                        ("good", "Your graphics driver is recent.")
                    };
                    c.push(chk("gpu-driver", GFX, "Graphics driver", value, status, why).link("Get the latest driver", driver_page(vendor)));
                }
                None => c.push(chk("gpu-driver", GFX, "Graphics driver", shown, "info", "Couldn't read the driver date.").link("Check for a newer driver", driver_page(vendor))),
            }
        } else {
            c.push(chk("gpu-driver", GFX, "Graphics driver", "Couldn't read", "info", "Windows didn't report a graphics card. This can happen on locked-down PCs."));
        }
    }

    // --- display refresh rate
    for (i, d) in crate::win::displays().iter().enumerate() {
        let title = if i == 0 { "Monitor refresh rate".to_string() } else { format!("Monitor {} refresh rate", i + 1) };
        let id = format!("refresh-{i}");
        if d.max_hz > d.current_hz + 1 {
            c.push(
                chk(&id, DISPLAY, &title, format!("{} Hz (can do {} Hz)", d.current_hz, d.max_hz), "warn",
                    format!("Your monitor can show {} frames per second but is set to {}. Turning it up makes games look much smoother, for free.", d.max_hz, d.current_hz))
                    .link("Show me", "ms-settings:display-advanced")
                    .steps(&["In the page that opens, pick this monitor at the top if you have more than one.", &format!("Under \"Choose a refresh rate\", select {} Hz.", d.max_hz), "Click \"Keep changes\". If the screen goes black, wait 15 seconds and it switches back."]),
            );
        } else {
            c.push(chk(&id, DISPLAY, &title, format!("{} Hz at {}x{}", d.current_hz, d.width, d.height), "good", "Running at the fastest refresh rate your monitor offers."));
        }
    }

    // --- power
    if crate::win::on_battery() {
        c.push(chk("battery", POWER, "Running on battery", "Unplugged", "warn",
            "On battery, Windows slows down the processor and graphics card to save power. Plug in your laptop for the best performance."));
    }
    match powercfg(&["/getactivescheme"]).ok().as_deref().and_then(parse_active_scheme) {
        Some((guid, name)) => {
            let lower = name.to_ascii_lowercase();
            let fast = guid == HIGH_PERF_GUID || lower.contains("performance");
            let (status, why) = if fast {
                ("good", "Your PC is set to run at full speed.")
            } else if guid == POWER_SAVER_GUID || lower.contains("saver") {
                ("warn", "Power saver slows your PC down to save energy, which hurts game performance.")
            } else {
                ("info", "Fine for everyday use. To get full speed only while you play, turn on \"High Performance while playing\" below.")
            };
            c.push(chk("power", POWER, "Power plan", name, status, why).link("Show me", "ms-settings:powersleep"));
        }
        None => c.push(chk("power", POWER, "Power plan", "Couldn't read", "info", "Windows didn't report the active power plan.")),
    }

    // --- Windows gaming settings (HKCU, fixable)
    let gm = reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\GameBar", "AutoGameModeEnabled").unwrap_or(1) == 1;
    let mut check = if gm {
        chk("gamemode", WIN, "Game Mode", "On", "good", "Game Mode tells Windows to give your game priority and hold off on background updates while you play.")
    } else {
        chk("gamemode", WIN, "Game Mode", "Off", "warn", "Game Mode tells Windows to give your game priority and hold off on background updates while you play. It's off right now.")
            .fix("Turn on Game Mode", "gamemode")
    };
    check.undo = undo.contains_key("gamemode").then(|| "gamemode".into());
    c.push(check.link("Show me", "ms-settings:gaming-gamemode"));

    // "Record what happened" (always-on background recording). Off unless the user turned it on.
    let recording = reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "HistoricalCaptureEnabled").unwrap_or(0) == 1;
    let mut check = if recording {
        chk("gamedvr", WIN, "Background recording", "On", "warn",
            "Windows is constantly recording your last few minutes of gameplay so you can save clips. That costs some performance. Turn it off unless you use it (you can still record manually with Win+Alt+R).")
            .fix("Turn off background recording", "gamedvr")
    } else {
        chk("gamedvr", WIN, "Background recording", "Off", "good", "Windows isn't recording gameplay in the background.")
    };
    check.undo = undo.contains_key("gamedvr").then(|| "gamedvr".into());
    c.push(check.link("Show me", "ms-settings:gaming-gamedvr"));

    let accel = reg_str(HKEY_CURRENT_USER, r"Control Panel\Mouse", "MouseSpeed").is_none_or(|v| v.trim() != "0");
    let mut check = if accel {
        chk("mouseaccel", WIN, "Mouse acceleration", "On", "info",
            "With acceleration on, how far the cursor moves depends on how fast you move the mouse. Turning it off makes aiming more consistent, which most players of shooters prefer.")
            .fix("Turn off mouse acceleration", "mouseaccel")
    } else {
        chk("mouseaccel", WIN, "Mouse acceleration", "Off", "good", "Your aim stays consistent: the cursor moves the same distance for the same hand movement.")
    };
    check.undo = undo.contains_key("mouseaccel").then(|| "mouseaccel".into());
    c.push(check);

    let hags = reg_u32(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode");
    c.push(
        chk("hags", WIN, "Hardware-accelerated GPU scheduling", match hags { Some(2) => "On", Some(1) => "Off", _ => "Windows default" }, "info",
            "Lets your graphics card manage its own work. It can lower input lag slightly and is needed for some features like DLSS Frame Generation. Changing it requires a restart.")
            .link("Show me", "ms-settings:display-advancedgraphics"),
    );

    if let Some(vbs) = probe.get("vbs").filter(|v| v.is_object()) {
        let hvci = list(&vbs["running"]).iter().any(|v| v.as_u64() == Some(2));
        c.push(
            chk("memintegrity", WIN, "Memory Integrity (Core isolation)", if hvci { "On" } else { "Off" }, "info",
                if hvci {
                    "A security feature that blocks some kinds of malware. It can cost a few percent of FPS in some games. We recommend leaving it on unless you know you need the extra speed."
                } else {
                    "A security feature that blocks some kinds of malware. It's off, which is slightly faster for games but less protected."
                })
                .link("Show me", "windowsdefender://coreisolation"),
        );
    }

    // --- per-game graphics card choice (only on PCs with 2+ GPUs)
    let discrete = gpus.iter().any(|g| matches!(vendor_of(g), "NVIDIA" | "AMD"));
    if gpus.len() >= 2 && discrete {
        let missing = games_without_gpu_pref(&items);
        let mut check = if missing.is_empty() {
            chk("gpupref", GFX, "Games use the fast graphics card", "All set", "good", "Your games are set to use the more powerful graphics card.")
        } else {
            chk("gpupref", GFX, "Games use the fast graphics card", format!("{} not set", plural(missing.len(), "game")), "warn",
                "This PC has two graphics chips. Windows sometimes runs games on the weaker, power-saving one. Setting your games to \"High performance\" makes sure they use the fast one.")
                .fix("Use the fast card for my games", "gpupref")
        };
        check.undo = undo.contains_key("gpupref").then(|| "gpupref".into());
        c.push(check.link("Show me", "ms-settings:display-advancedgraphics"));
    }

    // --- frame timing (FPS and stutter measurement in the performance check)
    if super::perfcheck::frames::presentmon_path().is_some() {
        let rec = db.get_setting(FRAMETIMING_KEY).ok().flatten().unwrap_or_default();
        let allowed = crate::win::admin_allowed();
        let mut check = if super::perfcheck::frames::permission().in_token {
            chk("frametiming", GFX, "Frame timing", "On", "good",
                "The bottleneck check measures your real FPS, 1% lows and stutters.")
        } else if !rec.is_empty() {
            chk("frametiming", GFX, "Frame timing", "Sign out to finish", "info",
                "Frame timing is allowed, but Windows only applies it after you sign out and back in (or restart).")
        } else if !allowed {
            chk("frametiming", GFX, "Frame timing", "Off", "info",
                format!("Turning this on lets the bottleneck check measure your real FPS, 1% lows and stutters. It needs a change for the whole PC. {}", crate::win::ADMIN_BLOCKED))
        } else {
            chk("frametiming", GFX, "Frame timing", "Off", "info",
                "Turn this on to let the bottleneck check measure your real FPS, 1% lows and stutters, not just how busy your processor and graphics card are. It uses Windows' own graphics events and never touches the game. Windows will ask for permission once, to add you to its \"Performance Log Users\" group. Then sign out and back in.")
                .fix("Enable frame timing", "frametiming")
        };
        check.undo = (rec == "added" && allowed).then(|| "frametiming".into());
        c.push(check);
    }

    // --- memory
    if total_gb > 0.0 {
        let (status, why) = if total_gb < 7.5 {
            ("critical", "Less than 8 GB is below what most new games need. Expect stutter and long loading. More memory is one of the cheapest upgrades.")
        } else if total_gb < 15.0 {
            ("warn", "8 GB runs most games, but many new ones want 16 GB. Close other programs before playing.")
        } else {
            ("good", "Plenty for gaming.")
        };
        c.push(chk("ram-total", MEM, "Memory size", format!("{total_gb:.0} GB"), status, why));
    }
    if modules.len() == 1 && total_gb >= 4.0 {
        c.push(chk("ram-channel", MEM, "Single memory stick", "1 stick", "warn",
            "Your memory runs on one channel instead of two, which can cost a lot of FPS, especially on PCs without a separate graphics card. Adding a matching second stick fixes it. (Some laptops have memory built in and can't be changed.)"));
    }
    let rated = modules.iter().filter_map(|m| m["part"].as_str()).filter_map(rated_ram_speed).min();
    if let (Some(rated), Some(cur)) = (rated, configured) {
        if rated >= cur + 200 {
            c.push(
                chk("ram-speed", MEM, "Memory is running slower than it's rated for", format!("{cur} MT/s (rated {rated})"), "warn",
                    format!("Your memory is sold as {rated} MT/s but runs at {cur}. This is very common: the faster speed must be switched on once in the BIOS, where it's called XMP, DOCP or EXPO. It can give a noticeable FPS boost."))
                    .steps(&[
                        "Restart the PC and press the BIOS key as it starts (usually Delete or F2; it's shown briefly on screen).",
                        "Look for a setting called XMP, DOCP, EXPO or \"Memory profile\" (often on the main page or under \"Ai Tweaker\" / \"OC\").",
                        "Set it to Profile 1, then save and exit (usually F10).",
                        "If the PC fails to start, it will usually reset itself after a few tries. Then leave the setting off.",
                    ]),
            );
        } else {
            c.push(chk("ram-speed", MEM, "Memory speed", format!("{cur} MT/s"), "good", "Your memory runs at its rated speed."));
        }
    }
    if let Some((total, avail)) = crate::procs::memory() {
        let (used, total) = ((total - avail.min(total)) as f64, total as f64);
        {
            let pct = 100.0 * used / total;
            c.push(chk("ram-use", MEM, "Memory in use right now", format!("{pct:.0}%"),
                if pct > 85.0 { "warn" } else { "good" },
                if pct > 85.0 { "Your memory is almost full. Close programs you don't need before playing, or games may stutter." } else { "There's room to spare for your games." }));
        }
    }

    // --- storage
    let disks = list(&probe["disks"]);
    let media_of = |letter: char| {
        disks.iter().find(|d| list(&d["letters"]).iter().any(|l| s(l).eq_ignore_ascii_case(&letter.to_string()))).map(|d| s(&d["media"]).to_string())
    };
    if media_of('C').as_deref() == Some("HDD") {
        c.push(chk("hdd-system", DISK, "Windows is on a hard drive", "C: is an HDD", "critical",
            "Hard drives are many times slower than SSDs. Windows and games will feel sluggish and load slowly. Moving to an SSD is the most noticeable upgrade you can make."));
    }
    let mut on_hdd: Vec<&str> = Vec::new();
    for it in items.iter().filter(|i| i.kind == "game") {
        let loc = it.install_dir.as_deref().or(it.path.as_deref()).unwrap_or("");
        if let Some(letter) = loc.chars().next().filter(|c| c.is_ascii_alphabetic() && loc[1..].starts_with(':')) {
            if media_of(letter).as_deref() == Some("HDD") {
                on_hdd.push(&it.name);
            }
        }
    }
    if !on_hdd.is_empty() {
        let names = on_hdd.iter().take(4).copied().collect::<Vec<_>>().join(", ");
        let more = if on_hdd.len() > 4 { format!(" and {} more", on_hdd.len() - 4) } else { String::new() };
        c.push(chk("hdd-games", DISK, "Games on a hard drive", plural(on_hdd.len(), "game"), "warn",
            format!("{names}{more} are on a hard drive. Moving them to an SSD makes loading much faster and reduces stutter in open-world games. Steam and most launchers have a \"Move install folder\" option.")));
    }
    for (mount, total, free) in crate::procs::fixed_drives() {
        let (total, free) = (total as f64, free as f64);
        let free_gb = free / 1_073_741_824.0;
        let pct_free = 100.0 * free / total;
        let (status, why) = if pct_free < 5.0 || free_gb < 10.0 {
            ("critical", "This drive is nearly full. Windows updates and game patches can fail, and the PC can slow down. Free up space or uninstall games you don't play.")
        } else if pct_free < 10.0 || free_gb < 30.0 {
            ("warn", "Getting full. Keep at least 10% free so updates, shader caches and game patches have room.")
        } else {
            ("good", "Plenty of free space.")
        };
        let mut check = chk(&format!("disk-{mount}"), DISK, &format!("Free space on {mount}"), format!("{free_gb:.0} GB free ({pct_free:.0}%)"), status, why);
        if status != "good" {
            check = check.link("Show me", "ms-settings:storagesense");
        }
        c.push(check);
    }

    // --- background apps (sampled over ~1.5 s, per SCAN-METHOD.md)
    c.push(background_check());
    c.push(startup_check());

    // --- system health
    let reboot_pending = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending")
        .is_ok()
        || RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired").is_ok();
    let up_days = crate::procs::uptime_secs() / 86_400;
    if reboot_pending {
        c.push(chk("restart", SYS, "Restart needed", "Updates waiting", "warn", "Windows has updates waiting for a restart. Restart before a long gaming session so it doesn't interrupt you or run slowly in the background."));
    } else if up_days >= 7 {
        c.push(chk("restart", SYS, "Not restarted in a while", format!("{up_days} days"), "info", "A restart now and then clears out leftover memory use and finishes background updates. Shutting down with Fast Startup on doesn't count as a restart."));
    } else {
        c.push(chk("restart", SYS, "Restart", format!("{up_days} days since last restart"), "good", "No restart needed."));
    }
    let whea = probe["whea"].as_u64().unwrap_or(0);
    if whea > 0 {
        c.push(
            chk("whea", SYS, "Hardware errors detected", format!("{} in 30 days", whea), "warn",
                "Windows logged serious hardware errors recently. This often means an unstable overclock or memory setting, overheating, or occasionally a failing part, and can cause crashes or freezes in games.")
                .steps(&[
                    "If you overclocked anything (or turned on XMP/EXPO), try going back to default settings in the BIOS.",
                    "Make sure fans are spinning and the PC isn't clogged with dust.",
                    "If errors continue, ask a repair shop or your PC maker to test the hardware.",
                ]),
        );
    } else if probe.is_object() {
        c.push(chk("whea", SYS, "Hardware errors", "None in 30 days", "good", "Windows hasn't logged any hardware errors recently."));
    }
    if let Some(os) = probe.get("os").filter(|v| v.is_object()) {
        let build = os["build"].as_u64().unwrap_or(0);
        if build > 0 && build < 22000 {
            c.push(chk("winver", SYS, "Windows 10", format!("Build {build}"), "info", "Windows 10 no longer gets regular updates, and Windows 11 adds gaming extras like Auto HDR.").link("Show me", "ms-settings:windowsupdate"));
        }
    }
    if probe["pagefileAuto"] == Value::Bool(false) && probe["pagefiles"].as_u64() == Some(0) {
        c.push(
            chk("pagefile", SYS, "Page file is turned off", "Off", "warn", "Without a page file, games can crash when memory runs out, even on PCs with lots of memory.")
                .steps(&[
                    "Press Win+R, type sysdm.cpl and press Enter.",
                    "Go to Advanced > Performance > Settings > Advanced > Virtual memory > Change.",
                    "Tick \"Automatically manage paging file size for all drives\", click OK and restart.",
                ]),
        );
    }

    // --- network
    let nets = list(&probe["net"]);
    if !nets.is_empty() {
        let wired = nets.iter().any(|n| s(&n["media"]).contains("802.3"));
        // Measured only when internet traffic goes over Wi-Fi (signal strength
        // only; no network name, no location access).
        let rssi = if wired { None } else { crate::wifi::signal_now() };
        c.push(match (wired, rssi) {
            (true, _) => chk("network", NET, "Connection", "Wired (Ethernet)", "good", "A cable gives the lowest, steadiest ping for online games."),
            (false, Some(dbm)) if crate::wifi::signal(dbm) == "weak" => chk(
                "network",
                NET,
                "Connection",
                format!("Wi-Fi, weak signal ({dbm} dBm)"),
                "warn",
                "A weak signal means resent data and lag spikes in online games.",
            )
            .steps(&[
                "Move the PC or the router so fewer walls and floors are between them.",
                "If your router has a separate 5 GHz or 6 GHz network and you're close to it, use that one.",
                "A network cable avoids Wi-Fi problems entirely.",
            ]),
            (false, Some(dbm)) => chk(
                "network",
                NET,
                "Connection",
                format!("Wi-Fi, {} signal ({dbm} dBm)", crate::wifi::signal(dbm)),
                "info",
                "The signal is fine. A network cable still gives lower, steadier ping in online games. After you play, the game's report shows whether Wi-Fi searches lined up with stutters.",
            ),
            (false, None) => chk("network", NET, "Connection", "Wi-Fi", "info", "Wi-Fi works, but a network cable gives lower, steadier ping in online games. If you get lag spikes, try a cable."),
        });
    }

    HealthReport { summary, checks: c }
}

fn background_check() -> HealthCheck {
    // Two system-wide snapshots 1.5 s apart; no process is opened.
    let mut reader = crate::procs::ProcReader::default();
    let none = std::collections::HashSet::new();
    let before = reader.snapshot(&none);
    let t0 = std::time::Instant::now();
    std::thread::sleep(Duration::from_millis(1500));
    let (Some(before), Some(after)) = (before, reader.snapshot(&none)) else {
        return chk("background", BG, "Busy background programs", "Couldn't read", "info", "");
    };
    let elapsed = t0.elapsed().as_secs_f64() * 1e7; // 100 ns units
    let cores = crate::procs::cpu_count() as f64;
    let prev: HashMap<(u32, i64), i64> = before.iter().map(|p| ((p.pid, p.create_time), p.cpu_time)).collect();
    let me = std::process::id();
    const SKIP: &[&str] = &[
        "system", "idle", "system idle process", "memory compression", "registry", "dwm.exe", "explorer.exe", "csrss.exe", "msmpeng.exe",
        "searchhost.exe", "svchost.exe", "runtimebroker.exe", "msedgewebview2.exe", "audiodg.exe", "wmiprvse.exe", "searchindexer.exe",
        "lsass.exe", "services.exe", "winlogon.exe", "smss.exe", "wininit.exe", "fontdrvhost.exe", "sihost.exe", "ctfmon.exe", "conhost.exe",
        "taskhostw.exe", "startmenuexperiencehost.exe", "shellexperiencehost.exe", "textinputhost.exe", "securityhealthservice.exe",
        "spoolsv.exe", "dllhost.exe", "nissrv.exe", "mpdefendercoreservice.exe", "vmmem", "vmmemwsl",
    ];
    let mut by_name: HashMap<String, (f32, u64)> = HashMap::new();
    for p in &after {
        if p.pid == me || p.pid == 0 {
            continue;
        }
        let lower = p.name.to_ascii_lowercase();
        if SKIP.contains(&lower.as_str()) || lower.starts_with("fx launcher") || lower.starts_with("nexuslaunch") {
            continue;
        }
        let used = prev.get(&(p.pid, p.create_time)).map_or(0, |b| (p.cpu_time - b).max(0));
        let cpu = if elapsed > 0.0 { (used as f64 / elapsed * 100.0 / cores) as f32 } else { 0.0 };
        let e = by_name.entry(p.name.clone()).or_default();
        e.0 += cpu;
        e.1 += p.working_set;
    }
    let mut heavy: Vec<(String, f32, u64)> = by_name
        .into_iter()
        .filter(|(_, (cpu, mem))| *cpu >= 8.0 || *mem >= 1_500_000_000)
        .map(|(n, (cpu, mem))| (n, cpu, mem))
        .collect();
    heavy.sort_by(|a, b| b.1.total_cmp(&a.1));
    if heavy.is_empty() {
        return chk("background", BG, "Busy background programs", "None", "good", "Nothing in the background is using a lot of power right now.");
    }
    let names: Vec<String> = heavy
        .iter()
        .take(5)
        .map(|(n, cpu, mem)| format!("{} ({:.0}% CPU, {:.1} GB)", n.trim_end_matches(".exe"), cpu, *mem as f64 / 1e9))
        .collect();
    chk("background", BG, "Busy background programs", plural(heavy.len(), "program"), "warn",
        format!("These are using a lot of your PC right now: {}. Closing them before you play frees up power for the game.", names.join(", ")))
}

/// Enabled startup entries (Run keys + Startup folder, minus ones turned off in Task Manager).
fn startup_check() -> HealthCheck {
    let approved = |hive: winreg::HKEY, sub: &str| -> HashMap<String, bool> {
        let mut m = HashMap::new();
        if let Ok(k) = RegKey::predef(hive).open_subkey(format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\{sub}")) {
            for (name, val) in k.enum_values().flatten() {
                // First byte: even (02/06) = enabled, odd (03/07) = disabled.
                m.insert(name.to_ascii_lowercase(), val.bytes.first().is_none_or(|b| b & 1 == 0));
            }
        }
        m
    };
    let mut count = 0usize;
    let runs = [
        (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Run", "Run"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", "Run"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run", "Run32"),
    ];
    for (hive, path, sub) in runs {
        let mut ok = approved(HKEY_LOCAL_MACHINE, sub);
        for (k, v) in approved(HKEY_CURRENT_USER, sub) {
            let e = ok.entry(k).or_insert(true);
            *e = *e && v;
        }
        let _ = hive;
        if let Ok(k) = RegKey::predef(hive).open_subkey(path) {
            count += k.enum_values().flatten().filter(|(n, _)| *ok.get(&n.to_ascii_lowercase()).unwrap_or(&true)).count();
        }
    }
    let folder_ok = approved(HKEY_CURRENT_USER, "StartupFolder");
    if let Ok(appdata) = std::env::var("APPDATA") {
        let dir = std::path::Path::new(&appdata).join(r"Microsoft\Windows\Start Menu\Programs\Startup");
        if let Ok(rd) = std::fs::read_dir(dir) {
            count += rd
                .flatten()
                .map(|e| e.file_name().to_string_lossy().to_ascii_lowercase())
                .filter(|n| n != "desktop.ini" && *folder_ok.get(n).unwrap_or(&true))
                .count();
        }
    }
    let check = if count > 10 {
        chk("startup", BG, "Programs that start with Windows", plural(count, "program"), "warn",
            "Lots of programs start automatically and keep running in the background. Turning off the ones you don't need makes your PC start faster and leaves more for games.")
    } else {
        chk("startup", BG, "Programs that start with Windows", plural(count, "program"), "good", "A reasonable number of programs start with Windows.")
    };
    check.link("Show me", "ms-settings:startupapps")
}

// ---------- fixes & undo ----------

const GPU_PREF_PATH: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RegVal {
    Dword(u32),
    Sz(String),
    /// Raw REG_BINARY bytes (debloat's startup switches).
    Binary(Vec<u8>),
}

/// One HKCU value as it was before a fix changed it. `prev: None` means it
/// didn't exist, so undo deletes it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Backup {
    pub path: String,
    pub name: String,
    pub prev: Option<RegVal>,
}

type UndoMap = HashMap<String, Vec<Backup>>;

fn load_undo(db: &Db) -> UndoMap {
    db.get_setting(UNDO_KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_undo(db: &Db, m: &UndoMap) -> Result<()> {
    db.set_setting(UNDO_KEY, &serde_json::to_string(m)?)
}

fn games_without_gpu_pref(items: &[Item]) -> Vec<String> {
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(GPU_PREF_PATH).ok();
    items
        .iter()
        .filter(|i| i.kind == "game" && !i.hidden)
        .filter_map(|i| i.path.clone())
        .filter(|p| p.to_ascii_lowercase().ends_with(".exe") && std::path::Path::new(p).is_file())
        .filter(|p| key.as_ref().is_none_or(|k| k.get_value::<String, _>(p).is_err()))
        .collect()
}

/// The exact HKCU values each fix writes. Only these ids exist.
fn planned_writes(id: &str, db: &Db) -> Result<Vec<(String, String, RegVal)>> {
    let w = |p: &str, n: &str, v: RegVal| (p.to_string(), n.to_string(), v);
    Ok(match id {
        "gamemode" => vec![w(r"Software\Microsoft\GameBar", "AutoGameModeEnabled", RegVal::Dword(1))],
        "gamedvr" => vec![
            w(r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "HistoricalCaptureEnabled", RegVal::Dword(0)),
        ],
        "mouseaccel" => vec![
            w(r"Control Panel\Mouse", "MouseSpeed", RegVal::Sz("0".into())),
            w(r"Control Panel\Mouse", "MouseThreshold1", RegVal::Sz("0".into())),
            w(r"Control Panel\Mouse", "MouseThreshold2", RegVal::Sz("0".into())),
        ],
        "gpupref" => {
            let games = games_without_gpu_pref(&db.list_items()?);
            if games.is_empty() {
                return Err(anyhow!("all your games already have a graphics card preference"));
            }
            games.into_iter().map(|exe| (GPU_PREF_PATH.to_string(), exe, RegVal::Sz("GpuPreference=2;".into()))).collect()
        }
        _ => return Err(anyhow!("unknown fix")),
    })
}

/// `read_val` found a type it doesn't model; such a value is left alone.
pub(crate) fn is_unsupported(v: &RegVal) -> bool {
    matches!(v, RegVal::Sz(s) if s == "\u{0}unsupported")
}

/// Every value a Health fix can write, so debloat never keeps a second
/// undo record for the same value. `gpupref` writes one value per game
/// under its own key, so "*" stands for all of them.
#[cfg(test)]
pub(crate) fn fixed_writes() -> Vec<(&'static str, &'static str)> {
    vec![
        (r"Software\Microsoft\GameBar", "AutoGameModeEnabled"),
        (r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "HistoricalCaptureEnabled"),
        (r"Control Panel\Mouse", "MouseSpeed"),
        (r"Control Panel\Mouse", "MouseThreshold1"),
        (r"Control Panel\Mouse", "MouseThreshold2"),
        (GPU_PREF_PATH, "*"),
    ]
}

pub(crate) fn read_val(base: &RegKey, path: &str, name: &str) -> Option<RegVal> {
    let k = base.open_subkey(path).ok()?;
    let raw = k.get_raw_value(name).ok()?;
    match raw.vtype {
        winreg::enums::REG_DWORD => k.get_value::<u32, _>(name).ok().map(RegVal::Dword),
        winreg::enums::REG_SZ => k.get_value::<String, _>(name).ok().map(RegVal::Sz),
        winreg::enums::REG_BINARY => Some(RegVal::Binary(raw.bytes.into_owned())),
        // Some other type we don't model: refuse rather than lose it on undo.
        _ => Some(RegVal::Sz(String::from("\u{0}unsupported"))),
    }
}

pub(crate) fn write_val(base: &RegKey, path: &str, name: &str, v: &RegVal) -> Result<()> {
    let (k, _) = base.create_subkey(path)?;
    match v {
        RegVal::Dword(d) => k.set_value(name, d)?,
        RegVal::Sz(s) => k.set_value(name, s)?,
        RegVal::Binary(b) => k.set_raw_value(
            name,
            &winreg::RegValue { bytes: std::borrow::Cow::Borrowed(b), vtype: winreg::enums::REG_BINARY },
        )?,
    }
    Ok(())
}

pub(crate) fn restore(base: &RegKey, backups: &[Backup]) -> Result<()> {
    let mut errs = Vec::new();
    for b in backups.iter().rev() {
        let r = match &b.prev {
            Some(v) => write_val(base, &b.path, &b.name, v),
            None => match base.open_subkey_with_flags(&b.path, winreg::enums::KEY_SET_VALUE) {
                Ok(k) => match k.delete_value(&b.name) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                    _ => Ok(()),
                },
                Err(_) => Ok(()), // key is gone, so the value is too
            },
        };
        if let Err(e) = r {
            errs.push(format!("{}\\{}: {e}", b.path, b.name));
        }
    }
    if errs.is_empty() { Ok(()) } else { Err(anyhow!(errs.join("; "))) }
}

/// Core of apply_fix, against any registry root so tests can use a scratch key.
/// Fix/undo read-modify-write the undo record, so they must not overlap.
static FIX_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn apply_with(base: &RegKey, db: &Db, id: &str, writes: &[(String, String, RegVal)]) -> Result<()> {
    let _guard = FIX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = load_undo(db);
    let entry = map.entry(id.to_string()).or_default();
    for (path, name, _) in writes {
        // Keep the very first original if the fix is applied again.
        if !entry.iter().any(|b| &b.path == path && &b.name == name) {
            let prev = read_val(base, path, name);
            if prev.as_ref().is_some_and(is_unsupported) {
                return Err(anyhow!("{path}\\{name} has an unexpected type, so it was left alone"));
            }
            entry.push(Backup { path: path.clone(), name: name.clone(), prev });
        }
    }
    let backups = entry.clone();
    // Persist the undo record before touching anything.
    save_undo(db, &map)?;
    for (path, name, v) in writes {
        if let Err(e) = write_val(base, path, name, v) {
            // Only forget the record if everything was put back; otherwise Undo can retry.
            if restore(base, &backups).is_ok() {
                map.remove(id);
                let _ = save_undo(db, &map);
            }
            return Err(e);
        }
    }
    Ok(())
}

fn undo_with(base: &RegKey, db: &Db, id: &str) -> Result<()> {
    let _guard = FIX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = load_undo(db);
    let Some(backups) = map.get(id).cloned() else {
        return Err(anyhow!("nothing to undo"));
    };
    restore(base, &backups)?;
    map.remove(id);
    save_undo(db, &map)
}

fn refresh_mouse() {
    let k = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Control Panel\Mouse").ok();
    let get = |n: &str, d: i32| k.as_ref().and_then(|k| k.get_value::<String, _>(n).ok()).and_then(|v| v.trim().parse().ok()).unwrap_or(d);
    let _ = crate::win::apply_mouse_accel(get("MouseSpeed", 1), get("MouseThreshold1", 6), get("MouseThreshold2", 10));
}

/// Adds or removes the user in "Performance Log Users" through an elevated
/// PowerShell. Exit 3 = already in it / already not in it.
fn change_frametiming(add: bool) -> Result<u32> {
    if !crate::win::admin_allowed() {
        return Err(anyhow!(crate::win::ADMIN_BLOCKED));
    }
    use super::perfcheck::frames::{user_sid, valid_sid, GROUP_SID};
    let sid = user_sid().ok_or_else(|| anyhow!("couldn't read your Windows account"))?;
    if !valid_sid(&sid) {
        return Err(anyhow!("unexpected Windows account id"));
    }
    let (verb, already) = if add { ("Add", "MemberExistsException") } else { ("Remove", "MemberNotFoundException") };
    let script = format!(
        "try {{ {verb}-LocalGroupMember -SID '{GROUP_SID}' -Member '{sid}' -ErrorAction Stop; exit 0 }} catch [Microsoft.PowerShell.Commands.{already}] {{ exit 3 }} catch {{ exit 1 }}"
    );
    let utf16: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let args = format!("-NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand {}", base64(&utf16));
    let ps = super::perfcheck::frames::system32(r"WindowsPowerShell\v1.0\powershell.exe");
    crate::win::run_elevated(&ps.to_string_lossy(), &args, Duration::from_secs(120))
}

/// A fix from this app is currently in effect (it can be undone).
pub fn fix_in_effect(db: &Db, id: &str) -> bool {
    load_undo(db).contains_key(id)
}

pub fn apply_fix(db: &Db, id: &str) -> Result<()> {
    if id == "frametiming" {
        return match change_frametiming(true)? {
            0 => db.set_setting(FRAMETIMING_KEY, "added"),
            3 => db.set_setting(FRAMETIMING_KEY, "existing"),
            _ => Err(anyhow!("Windows couldn't turn on frame timing")),
        };
    }
    let writes = planned_writes(id, db)?;
    apply_with(&RegKey::predef(HKEY_CURRENT_USER), db, id, &writes)?;
    if id == "mouseaccel" {
        refresh_mouse();
    }
    Ok(())
}

pub fn undo_fix(db: &Db, id: &str) -> Result<()> {
    if id == "frametiming" {
        return match change_frametiming(false)? {
            0 | 3 => db.delete_setting(FRAMETIMING_KEY),
            _ => Err(anyhow!("Windows couldn't turn off frame timing")),
        };
    }
    undo_with(&RegKey::predef(HKEY_CURRENT_USER), db, id)?;
    if id == "mouseaccel" {
        refresh_mouse();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rated_speed_from_part_numbers() {
        assert_eq!(rated_ram_speed("F4-3600C18-32GVK"), Some(3600));
        assert_eq!(rated_ram_speed("F5-6000J3038F16G"), None); // G.Skill DDR5 uses J, not C
        assert_eq!(rated_ram_speed("CMK16GX4M2B3200C16"), Some(3200));
        assert_eq!(rated_ram_speed("KF436C16BB/16"), Some(3600));
        assert_eq!(rated_ram_speed("KF560C40BBK2-32"), Some(6000));
        assert_eq!(rated_ram_speed("BL2K16G36C16U4B"), Some(3600));
        assert_eq!(rated_ram_speed("M378A1K43CB2-CTD"), None);
        assert_eq!(rated_ram_speed(""), None);
    }

    #[test]
    fn nvidia_driver_version() {
        assert_eq!(nvidia_version("32.0.16.1062").as_deref(), Some("610.62"));
        assert_eq!(nvidia_version("31.0.15.5222").as_deref(), Some("552.22"));
        assert_eq!(nvidia_version("1.2"), None);
    }

    #[test]
    fn dates_and_base64() {
        assert_eq!(parse_date("1970-01-02"), Some(1));
        assert_eq!(parse_date("2000-03-01"), Some(11_017));
        assert_eq!(parse_date("junk"), None);
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }

    #[test]
    fn links_are_allowlisted() {
        assert!(link_allowed("ms-settings:display-advanced"));
        assert!(link_allowed("windowsdefender://coreisolation"));
        assert!(link_allowed("https://www.nvidia.com/en-us/geforce/drivers/"));
        assert!(!link_allowed("https://evil.example.com/"));
        assert!(!link_allowed("ms-settings:x&calc"));
        assert!(!link_allowed("file:///C:/Windows/System32/cmd.exe"));
        assert!(!link_allowed("http://www.nvidia.com/"));
    }

    #[test]
    fn unknown_fix_is_refused() {
        let db = Db::open_in_memory().unwrap();
        assert!(planned_writes("format-c", &db).is_err());
    }

    #[test]
    fn fixed_writes_lists_every_static_fix() {
        let db = Db::open_in_memory().unwrap();
        let known = fixed_writes();
        for id in ["gamemode", "gamedvr", "mouseaccel"] {
            for (path, name, _) in planned_writes(id, &db).unwrap() {
                assert!(known.iter().any(|(p, n)| *p == path && *n == name), "{id}: {path}/{name} missing from fixed_writes");
            }
        }
    }

    /// Read-only: runs the real scan and prints it. `cargo test scan_smoke -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn scan_smoke() {
        let db = Db::open_in_memory().unwrap();
        println!("{}", serde_json::to_string_pretty(&scan(&db)).unwrap());
    }

    /// Exercises apply/undo against a throwaway HKCU key, never real settings.
    #[test]
    fn fix_then_undo_restores_exactly() {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let scratch_path = format!(r"Software\FXLauncherTest\{}-{nonce}", std::process::id());
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (base, _) = hkcu.create_subkey(&scratch_path).unwrap();
        // One value exists, one doesn't.
        write_val(&base, "A", "kept", &RegVal::Dword(7)).unwrap();
        let db = Db::open_in_memory().unwrap();
        let writes = vec![
            ("A".to_string(), "kept".to_string(), RegVal::Dword(0)),
            ("B\\C".to_string(), "new".to_string(), RegVal::Sz("x".into())),
        ];

        apply_with(&base, &db, "t", &writes).unwrap();
        assert_eq!(read_val(&base, "A", "kept"), Some(RegVal::Dword(0)));
        assert_eq!(read_val(&base, "B\\C", "new"), Some(RegVal::Sz("x".into())));
        // Applying again must not overwrite the saved originals.
        apply_with(&base, &db, "t", &writes).unwrap();
        assert_eq!(load_undo(&db)["t"].len(), 2);

        undo_with(&base, &db, "t").unwrap();
        assert_eq!(read_val(&base, "A", "kept"), Some(RegVal::Dword(7)));
        assert_eq!(read_val(&base, "B\\C", "new"), None);
        assert!(load_undo(&db).is_empty());
        assert!(undo_with(&base, &db, "t").is_err());

        drop(base);
        hkcu.delete_subkey_all(&scratch_path).unwrap();
        let _ = hkcu.delete_subkey(r"Software\FXLauncherTest");
    }
}
