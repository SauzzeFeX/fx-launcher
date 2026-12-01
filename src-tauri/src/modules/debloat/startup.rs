//! Programs that start with Windows, switched on and off the way Task
//! Manager does it: a 12-byte REG_BINARY "StartupApproved" switch next to
//! the entry. The entry itself is never deleted, so turning it back on is
//! always possible.

use anyhow::{anyhow, Result};
use serde::Serialize;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

use super::catalog::Hive;
use super::{Change, UndoMap};
use crate::modules::health::RegVal;

const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

struct Loc {
    id: &'static str,
    hive: Hive,
    /// Registry Run key, or None for the user's Startup folder.
    run: Option<&'static str>,
    /// Subkey under StartupApproved.
    approved: &'static str,
}

const LOCS: &[Loc] = &[
    Loc { id: "u-run", hive: Hive::User, run: Some(r"Software\Microsoft\Windows\CurrentVersion\Run"), approved: "Run" },
    Loc { id: "u-folder", hive: Hive::User, run: None, approved: "StartupFolder" },
    Loc { id: "m-run", hive: Hive::Machine, run: Some(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"), approved: "Run" },
    Loc { id: "m-run32", hive: Hive::Machine, run: Some(r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"), approved: "Run32" },
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupEntry {
    pub loc: &'static str,
    pub name: String,
    pub command: String,
    pub enabled: bool,
    /// For every account on the PC: changing it asks Windows for permission.
    pub admin: bool,
    /// Turn it the other way.
    pub apply_id: String,
    /// FX switched this entry and can put it back.
    pub undo_id: Option<String>,
}

fn predef(h: Hive) -> RegKey {
    RegKey::predef(match h {
        Hive::User => HKEY_CURRENT_USER,
        Hive::Machine => HKEY_LOCAL_MACHINE,
    })
}

fn startup_folder() -> Option<std::path::PathBuf> {
    std::env::var_os("APPDATA").map(|a| std::path::Path::new(&a).join(r"Microsoft\Windows\Start Menu\Programs\Startup"))
}

/// (name, command) for each entry at `loc`.
fn entries(loc: &Loc) -> Vec<(String, String)> {
    match loc.run {
        Some(path) => predef(loc.hive)
            .open_subkey(path)
            .map(|k| {
                k.enum_values()
                    .flatten()
                    .filter(|(n, _)| !n.is_empty())
                    .map(|(n, _)| {
                        let cmd = k.get_value::<String, _>(&n).unwrap_or_default();
                        (n, cmd)
                    })
                    .collect()
            })
            .unwrap_or_default(),
        None => startup_folder()
            .and_then(|d| std::fs::read_dir(d).ok())
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| !n.eq_ignore_ascii_case("desktop.ini"))
                    .map(|n| (n.clone(), n))
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// Switch is off when the low bit of its first byte is set.
fn switch_on(hive: Hive, sub: &str, name: &str) -> bool {
    predef(hive)
        .open_subkey(format!(r"{APPROVED}\{sub}"))
        .and_then(|k| k.get_raw_value(name))
        .map(|v| v.bytes.first().is_none_or(|b| b & 1 == 0))
        .unwrap_or(true)
}

fn enabled(loc: &Loc, name: &str) -> bool {
    // For machine entries, a switch under the user's key can turn it off too.
    switch_on(loc.hive, loc.approved, name) && (loc.hive == Hive::User || switch_on(Hive::User, loc.approved, name))
}

pub fn list(undo: &UndoMap) -> Vec<StartupEntry> {
    let mut out = Vec::new();
    for loc in LOCS {
        for (name, command) in entries(loc) {
            let on = enabled(loc, &name);
            let off_id = format!("startup-off:{}:{name}", loc.id);
            let on_id = format!("startup-on:{}:{name}", loc.id);
            let undo_id = [&off_id, &on_id].into_iter().find(|i| undo.contains_key(*i)).cloned();
            // Turning a machine entry back on needs permission only when its
            // machine switch is off; the user's switch is enough otherwise.
            let admin = loc.hive == Hive::Machine && (on || !switch_on(Hive::Machine, loc.approved, &name));
            out.push(StartupEntry {
                loc: loc.id,
                name,
                command,
                enabled: on,
                admin,
                apply_id: if on { off_id } else { on_id },
                undo_id,
            });
        }
    }
    out.sort_by_key(|e| e.name.to_ascii_lowercase());
    out
}

fn filetime_now() -> u64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (since.as_secs() + 11_644_473_600) * 10_000_000 + u64::from(since.subsec_nanos() / 100)
}

/// `rest` is `off:<loc>:<name>` or `on:<loc>:<name>`.
pub fn changes(rest: &str, check: bool) -> Result<Vec<Change>> {
    let (on, rest) = if let Some(r) = rest.strip_prefix("off:") {
        (false, r)
    } else if let Some(r) = rest.strip_prefix("on:") {
        (true, r)
    } else {
        return Err(anyhow!("FX doesn't know this change"));
    };
    let (loc_id, name) = rest.split_once(':').ok_or_else(|| anyhow!("FX doesn't know this change"))?;
    let loc = LOCS.iter().find(|l| l.id == loc_id).ok_or_else(|| anyhow!("FX doesn't know this change"))?;
    if name.is_empty() || name.len() > 260 || name.chars().any(char::is_control) {
        return Err(anyhow!("that startup entry's name isn't valid"));
    }
    if check && !entries(loc).iter().any(|(n, _)| n == name) {
        return Err(anyhow!("that program isn't set to start with Windows any more"));
    }
    let bytes = if on {
        vec![2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    } else {
        let mut b = vec![3, 0, 0, 0];
        b.extend_from_slice(&filetime_now().to_le_bytes());
        b
    };
    let switch = |hive| Change::Reg { hive, path: format!(r"{APPROVED}\{}", loc.approved), name: name.to_string(), to: Some(RegVal::Binary(bytes.clone())) };
    let mut v = vec![switch(loc.hive)];
    if on && loc.hive == Hive::Machine {
        v.push(switch(Hive::User));
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_writes_a_disabled_switch_with_a_time() {
        let c = changes("off:u-run:Some App", false).unwrap();
        assert_eq!(c.len(), 1);
        let Change::Reg { hive, path, name, to: Some(RegVal::Binary(b)) } = &c[0] else { panic!() };
        assert_eq!(*hive, Hive::User);
        assert!(path.ends_with(r"StartupApproved\Run"));
        assert_eq!(name, "Some App");
        assert_eq!(b.len(), 12);
        assert_eq!(b[0], 3);
        assert_ne!(&b[4..], &[0; 8], "Task Manager stores when it was turned off");
    }

    #[test]
    fn names_may_contain_colons() {
        let c = changes("on:m-run32:a:b", false).unwrap();
        assert_eq!(c.len(), 2, "machine entries also clear the user's switch");
        let Change::Reg { name, path, .. } = &c[0] else { panic!() };
        assert_eq!(name, "a:b");
        assert!(path.ends_with("Run32"));
    }

    #[test]
    fn bad_ids_are_refused() {
        assert!(changes("off:u-run:", false).is_err());
        assert!(changes("maybe:u-run:x", false).is_err());
        assert!(changes("off:elsewhere:x", false).is_err());
        assert!(changes("off:u-run:definitely-not-a-startup-entry-fx-test", true).is_err());
    }
}
