//! Preinstalled apps: listed, removed for this account only, and put back.
//! Only apps on the built-in list can be removed; Xbox, the Store, App
//! Installer, Edge and WebView2 never can. Nothing is removed for other
//! accounts or from the Windows image.

use std::collections::BTreeMap;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

use super::catalog::{self, app_entry};
use super::{BatchResult, CREATE_NO_WINDOW};
use crate::db::Db;
use crate::models::now_unix;
use crate::modules::perfcheck::frames::system32;

pub(super) const REMOVED_KEY: &str = "module.debloat.apps";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Removed {
    family: String,
    at: i64,
}

#[derive(Debug, Clone)]
struct Pkg {
    name: String,
    full: String,
    family: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppRow {
    pub name: &'static str,
    pub label: &'static str,
    pub note: Option<&'static str>,
    pub caution: bool,
    pub installed: bool,
    /// FX removed it and can try to put it back.
    pub removed_by_fx: bool,
    /// Windows still has a copy, so putting it back works offline.
    pub copy_on_pc: bool,
}

/// Apps FX removed. An error here stops a change rather than saving over a
/// list FX couldn't read.
fn load(db: &Db) -> Result<BTreeMap<String, Removed>> {
    match db.get_setting(REMOVED_KEY)? {
        None => Ok(BTreeMap::new()),
        Some(s) => serde_json::from_str(&s).map_err(|e| anyhow!("FX's list of removed apps can't be read ({e})")),
    }
}

/// The list exists but can't be read (a database error doesn't count: that
/// isn't the list's fault, and starting fresh wouldn't fix it).
pub(super) fn load_is_broken(db: &Db) -> bool {
    matches!(db.get_setting(REMOVED_KEY), Ok(Some(_))) && load(db).is_err()
}

fn save(db: &Db, m: &BTreeMap<String, Removed>) -> Result<()> {
    if m.is_empty() {
        db.delete_setting(REMOVED_KEY)
    } else {
        db.set_setting(REMOVED_KEY, &serde_json::to_string(m)?)
    }
}

fn powershell(script: &str) -> Result<String> {
    let out = Command::new(system32(r"WindowsPowerShell\v1.0\powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .output()?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let msg = String::from_utf8_lossy(&out.stderr);
        let first = msg.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("Windows refused");
        Err(anyhow!("{}", first.chars().take(240).collect::<String>()))
    }
}

/// Package names, full names and family names are letters, digits, dots,
/// underscores, tildes and dashes: anything else is refused before it gets
/// near a command line.
fn safe(s: &str) -> bool {
    !s.is_empty() && s.len() < 256 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._~-".contains(&b))
}

fn installed() -> Result<Vec<Pkg>> {
    let out = powershell("Get-AppxPackage | ForEach-Object { '{0}|{1}|{2}|{3}' -f $_.Name,$_.PackageFullName,$_.PackageFamilyName,$_.NonRemovable }")?;
    Ok(parse_list(&out))
}

fn parse_list(out: &str) -> Vec<Pkg> {
    out.lines()
        .filter_map(|l| {
            let mut p = l.trim().split('|');
            let (name, full, family, nonremovable) = (p.next()?, p.next()?, p.next()?, p.next()?);
            (safe(name) && safe(full) && safe(family) && !nonremovable.eq_ignore_ascii_case("true"))
                .then(|| Pkg { name: name.into(), full: full.into(), family: family.into() })
        })
        .collect()
}

/// Windows keeps a copy for new accounts (provisioned), so it can be
/// registered again without downloading.
fn copy_on_pc(name: &str) -> bool {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Appx\AppxAllUserStore\Applications")
        .map(|k| k.enum_keys().flatten().any(|s| s.to_ascii_lowercase().starts_with(&format!("{}_", name.to_ascii_lowercase()))))
        .unwrap_or(false)
}

pub fn list(db: &Db) -> Result<Vec<AppRow>> {
    let pkgs = installed()?;
    let removed = load(db).unwrap_or_default();
    Ok(catalog::APPS
        .iter()
        .filter_map(|a| {
            let inst = pkgs.iter().any(|p| p.name.eq_ignore_ascii_case(a.name));
            let by_fx = removed.contains_key(a.name);
            (inst || by_fx).then(|| AppRow {
                name: a.name,
                label: a.label,
                note: a.note,
                caution: a.caution,
                installed: inst,
                removed_by_fx: by_fx && !inst,
                copy_on_pc: copy_on_pc(a.name),
            })
        })
        .collect())
}

pub fn remove(db: &Db, names: &[String]) -> BatchResult {
    let _g = super::LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut res = BatchResult::default();
    let pkgs = match installed() {
        Ok(p) => p,
        Err(e) => {
            for n in names {
                res.fail(n, format!("couldn't list your apps: {e:#}"));
            }
            return res;
        }
    };
    let mut tried: Vec<(String, &'static str, Option<anyhow::Error>)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for n in names.iter().filter(|n| seen.insert(n.to_ascii_lowercase())) {
        let Some(entry) = app_entry(n) else {
            res.fail(n, "FX doesn't remove this app");
            continue;
        };
        let mine: Vec<&Pkg> = pkgs.iter().filter(|p| p.name.eq_ignore_ascii_case(entry.name)).collect();
        if mine.is_empty() {
            res.already.push(n.clone());
            continue;
        }
        // Note it first, so it can be put back even if FX closes mid-way.
        let saved = load(db).and_then(|mut m| {
            m.entry(entry.name.to_string()).or_insert(Removed { family: mine[0].family.clone(), at: now_unix() });
            save(db, &m)
        });
        if let Err(e) = saved {
            res.fail(n, format!("couldn't save the note to put it back later, so nothing was removed: {e:#}"));
            continue;
        }
        let mut err = None;
        for p in &mine {
            if let Err(e) = powershell(&format!("Remove-AppxPackage -Package '{}' -ErrorAction Stop", p.full)) {
                err = Some(e);
            }
        }
        tried.push((n.clone(), entry.name, err));
    }
    if tried.is_empty() {
        return res;
    }
    // One look at what's left, for the whole batch.
    // If that look fails, keep every note: the apps may be gone, and the note
    // is what puts them back.
    let left = match installed() {
        Ok(l) => l,
        Err(e) => {
            for (n, ..) in tried {
                res.fail(&n, format!("couldn't check what was removed ({e:#}). Check again; Put back works if it's gone."));
            }
            return res;
        }
    };
    let mut kept = Vec::new();
    for (n, name, err) in tried {
        let still = left.iter().any(|p| p.name.eq_ignore_ascii_case(name));
        if still {
            kept.push(name);
            res.fail(&n, err.map_or_else(|| "Windows kept the app".to_string(), |e| format!("{e:#}")));
        } else {
            res.done.push(n);
        }
    }
    if !kept.is_empty() {
        if let Ok(mut m) = load(db) {
            for name in kept {
                m.remove(name);
            }
            let _ = save(db, &m);
        }
    }
    res
}

fn family_of(db: &Db, name: &str) -> Option<String> {
    load(db).ok()?.get(name).map(|r| r.family.clone()).filter(|f| safe(f))
}

pub fn reinstall(db: &Db, name: &str) -> Result<()> {
    let _g = super::LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let entry = app_entry(name).ok_or_else(|| anyhow!("FX doesn't manage this app"))?;
    let family = family_of(db, entry.name).ok_or_else(|| anyhow!("FX didn't remove this app"))?;
    let r = powershell(&format!("Add-AppxPackage -RegisterByFamilyName -MainPackage '{family}' -ErrorAction Stop"));
    let back = installed().map(|l| l.iter().any(|p| p.name.eq_ignore_ascii_case(entry.name))).unwrap_or(false);
    if back {
        let mut m = load(db)?;
        m.remove(entry.name);
        save(db, &m)?;
        return Ok(());
    }
    Err(anyhow!(
        "Windows doesn't have a copy to put back{}. Get it from the Microsoft Store instead.",
        r.err().map(|e| format!(" ({e:#})")).unwrap_or_default()
    ))
}

/// Opens the app's Microsoft Store page.
pub fn open_store(db: &Db, name: &str) -> Result<()> {
    let entry = app_entry(name).ok_or_else(|| anyhow!("FX doesn't manage this app"))?;
    let family = family_of(db, entry.name).ok_or_else(|| anyhow!("FX didn't remove this app"))?;
    crate::win::shell_open(&format!("ms-windows-store://pdp/?PFN={family}"), None, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_parsing_drops_unsafe_and_non_removable() {
        let out = "Microsoft.BingNews|Microsoft.BingNews_4.1.0_x64__8wekyb3d8bbwe|Microsoft.BingNews_8wekyb3d8bbwe|False\r\n\
                   Microsoft.Bad|Bad'; Remove-Item C:\\|x|False\r\n\
                   Microsoft.WindowsStore|Microsoft.WindowsStore_1_x64__8wekyb3d8bbwe|Microsoft.WindowsStore_8wekyb3d8bbwe|True\r\n";
        let l = parse_list(out);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].family, "Microsoft.BingNews_8wekyb3d8bbwe");
    }

    #[test]
    fn only_listed_apps_can_be_removed() {
        let db = Db::open_in_memory().unwrap();
        let r = remove(&db, &["Microsoft.WindowsStore".into(), "Microsoft.GamingApp".into()]);
        assert_eq!(r.failed.len(), 2);
        assert!(r.done.is_empty());
    }
}
