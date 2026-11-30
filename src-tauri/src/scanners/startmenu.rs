use std::path::PathBuf;

use walkdir::WalkDir;

use super::filters;
use crate::models::Candidate;
use crate::win;

fn roots() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(pd) = std::env::var("ProgramData") {
        v.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(ad) = std::env::var("APPDATA") {
        v.push(PathBuf::from(ad).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    v
}

/// Start Menu shortcuts that resolve to an existing .exe. Never pre-checked:
/// the Start Menu is mostly ordinary programs.
pub fn scan() -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    for root in roots() {
        for e in WalkDir::new(&root).max_depth(4).into_iter().flatten() {
            let p = e.path();
            if !e.file_type().is_file() || !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                continue;
            }
            let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            if name.is_empty() || filters::is_noise_shortcut(&name) {
                continue;
            }
            let Ok(info) = win::resolve_lnk(p) else { continue };
            let fname = info.target.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            if filters::is_noise_exe(&fname) || !info.target.is_file() {
                continue;
            }
            let target = info.target.to_string_lossy().to_string();
            let key = Candidate::make_key(None, Some(&target), info.args.as_deref());
            if out.iter().any(|c| c.key == key) {
                continue;
            }
            out.push(Candidate {
                key,
                name,
                kind: "app".into(),
                source: "startmenu".into(),
                install_dir: info.target.parent().map(|d| d.to_string_lossy().to_string()),
                path: Some(target),
                launch_uri: None,
                args: info.args,
                working_dir: info.working_dir,
                steam_appid: None,
                verified: false,
                ignored: false,
            });
        }
    }
    out
}
