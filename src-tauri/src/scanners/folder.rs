use std::path::Path;

use walkdir::WalkDir;

use super::filters;
use crate::models::Candidate;

/// Upper bound so a whole-drive scan cannot flood the review modal.
const MAX_RESULTS: usize = 3000;

/// Recursively finds launchable .exe files under `root`, skipping noise.
/// Results are never pre-checked in the review modal.
pub fn scan(root: &Path) -> Vec<Candidate> {
    let mut out = Vec::new();
    let walker = WalkDir::new(root).max_depth(8).follow_links(false).into_iter().filter_entry(|e| {
        !(e.depth() > 0 && e.file_type().is_dir() && filters::is_noise_dir(&e.file_name().to_string_lossy()))
    });
    for e in walker.flatten() {
        if out.len() >= MAX_RESULTS {
            break;
        }
        if !e.file_type().is_file() {
            continue;
        }
        let fname = e.file_name().to_string_lossy();
        if filters::is_noise_exe(&fname) {
            continue;
        }
        out.push(candidate_for_exe(e.path(), "folder"));
    }
    out
}

pub fn candidate_for_exe(p: &Path, source: &str) -> Candidate {
    let path = p.to_string_lossy().to_string();
    Candidate {
        key: Candidate::make_key(None, Some(&path), None),
        name: filters::display_name_for_exe(p),
        kind: "game".into(),
        source: source.into(),
        install_dir: p.parent().map(|d| d.to_string_lossy().to_string()),
        path: Some(path),
        launch_uri: None,
        args: None,
        working_dir: None,
        steam_appid: None,
        verified: false,
        ignored: false,
    }
}
