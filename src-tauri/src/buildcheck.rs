//! Is this copy the official build? The release workflow signs the app's exe
//! with the updater key (scripts/sign-build.mjs) and ships the signature as
//! the `build.sig` resource. Here FX checks it once, offline, against the
//! updater's public key in tauri.conf.json.
//!
//! What it shows: whether this exe came from this project's release pipeline
//! unchanged. It is a label, not a defence: someone who patches the check out
//! can make any copy say "official".

use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::OnceLock;

use base64::Engine;
use minisign_verify::{Error as SigError, PublicKey, Signature};
use serde::Serialize;
use tauri::{path::BaseDirectory, AppHandle, Manager};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BuildStatus {
    /// Signed by this project, and the exe matches the signature.
    Official,
    /// No signature from this project (a local or third-party build).
    Unofficial,
    /// This project's signature, but the exe has changed since.
    Modified,
    /// Couldn't check (unreadable file, bad key). Never shown as red.
    Unknown,
    /// A debug build: not checked.
    Dev,
}

/// What `src-tauri/official/build.sig` holds until the release workflow signs.
const PLACEHOLDER: &str = "unsigned";

fn b64(s: &str) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(s.trim()).ok()?;
    String::from_utf8(bytes).ok()
}

/// `sig` is the content of build.sig (None when the file is missing),
/// `pubkey` the updater's public key, both base64 as Tauri writes them.
pub fn verify(exe: &[u8], sig: Option<&str>, pubkey: &str) -> BuildStatus {
    let Some(sig) = sig.map(str::trim).filter(|s| !s.is_empty() && *s != PLACEHOLDER) else {
        return BuildStatus::Unofficial;
    };
    let Some(key) = b64(pubkey).and_then(|k| PublicKey::decode(&k).ok()) else {
        return BuildStatus::Unknown;
    };
    let Some(sig) = b64(sig).and_then(|s| Signature::decode(&s).ok()) else {
        return BuildStatus::Unofficial;
    };
    match key.verify(exe, &sig, true) {
        Ok(()) => BuildStatus::Official,
        // Signed, but with someone else's key: not this project's build.
        Err(SigError::UnexpectedKeyId) => BuildStatus::Unofficial,
        Err(_) => BuildStatus::Modified,
    }
}

fn check(pubkey: Option<String>, sig_path: Option<PathBuf>) -> BuildStatus {
    let (Some(pubkey), Some(sig_path)) = (pubkey, sig_path) else {
        return BuildStatus::Unknown;
    };
    let sig = match std::fs::read_to_string(&sig_path) {
        Ok(s) => Some(s),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(_) => return BuildStatus::Unknown,
    };
    let Ok(exe) = std::env::current_exe().and_then(std::fs::read) else {
        return BuildStatus::Unknown;
    };
    verify(&exe, sig.as_deref(), &pubkey)
}

/// Checked once per run: reading and hashing the exe takes about 0.1 s.
#[tauri::command]
pub async fn build_status(app: AppHandle) -> BuildStatus {
    static STATUS: OnceLock<BuildStatus> = OnceLock::new();
    if cfg!(debug_assertions) {
        return BuildStatus::Dev;
    }
    if let Some(s) = STATUS.get() {
        return *s;
    }
    let pubkey = app
        .config()
        .plugins
        .0
        .get("updater")
        .and_then(|u| u.get("pubkey"))
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    let sig_path = app.path().resolve("build.sig", BaseDirectory::Resource).ok();
    let s = tauri::async_runtime::spawn_blocking(move || check(pubkey, sig_path))
        .await
        .unwrap_or(BuildStatus::Unknown);
    *STATUS.get_or_init(|| s)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Throwaway keys made with `tauri signer generate` for these tests only.
    const DATA: &[u8] = b"FX Launcher build check fixture\n";
    const PUB_A: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDIxNzc3Qzk3ODIxOTFGRkYKUldUL0h4bUNsM3gzSWJRUGRtckFXdm9DUUhGY1VKM2N1Q3E4TTcyeFpGVFdDdFBSVjNKYzFuYisK";
    const SIG_A: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUL0h4bUNsM3gzSVI5enlRMDdTTnZoZEpOQ25yc25HZEIrck9ObTlNMHVubjRrREswNWhNS1pxR2NVQ0w1aVVZck1vRmtXWjFTN01HcE5veFUyYWszV3RMV25WVnJaN0FVPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk2MDg4MTUxCWZpbGU6Zml4dHVyZS5iaW4KN0pUTWRNVXN5T3NrQ1U2ekdtNXI3c3pxbHZPSWdDbldWQm56THhqVzZ0dmF1ZXU4NXpQYTBIeDlvOVpyZGpnV1JudDBQLzJTUHRzQ3V1ZmRGM2RSQkE9PQo=";
    // The same data signed with a second key.
    const SIG_B: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUU2ZQVnZNeGNNQzNZYmpKdmJPT3VjeDMwaWJFMkNjMGNPQ2ZlRjlZNDFsUFhzci9EUXFzZVM4Q3ovWndWcXhrTndlcjAvWFhjRG5oVE9XTWtzVE5SMm1tQk9hRWJ1ZVFJPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk2MDg4MTUyCWZpbGU6Zml4dHVyZS5iaW4KT1d1dEtTdy9Wd1JKVmwxNlAxQnA0MjhFUnNFQ2FrTnVUWG9mR2tOV01vb1YxOG1ydXc4TFlsVWUyV0x5akFjUll4SzNMZ0FKamxEVVlEVTdxcGt5QUE9PQo=";

    #[test]
    fn signed_and_unchanged_is_official() {
        assert_eq!(verify(DATA, Some(SIG_A), PUB_A), BuildStatus::Official);
        // A trailing newline in the file doesn't matter.
        assert_eq!(verify(DATA, Some(&format!("{SIG_A}\r\n")), PUB_A), BuildStatus::Official);
    }

    #[test]
    fn one_changed_byte_is_modified() {
        let mut data = DATA.to_vec();
        data[3] ^= 1;
        assert_eq!(verify(&data, Some(SIG_A), PUB_A), BuildStatus::Modified);
    }

    #[test]
    fn placeholder_missing_or_garbage_is_unofficial() {
        assert_eq!(verify(DATA, Some("unsigned\n"), PUB_A), BuildStatus::Unofficial);
        assert_eq!(verify(DATA, None, PUB_A), BuildStatus::Unofficial);
        assert_eq!(verify(DATA, Some(""), PUB_A), BuildStatus::Unofficial);
        assert_eq!(verify(DATA, Some("not base64 at all"), PUB_A), BuildStatus::Unofficial);
    }

    #[test]
    fn another_key_is_unofficial() {
        assert_eq!(verify(DATA, Some(SIG_B), PUB_A), BuildStatus::Unofficial);
    }

    #[test]
    fn bad_public_key_is_unknown_not_red() {
        assert_eq!(verify(DATA, Some(SIG_A), "nonsense"), BuildStatus::Unknown);
    }

    #[test]
    fn real_pubkey_parses() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let key = conf["plugins"]["updater"]["pubkey"].as_str().unwrap();
        assert!(b64(key).and_then(|k| PublicKey::decode(&k).ok()).is_some());
    }

    #[test]
    fn missing_sig_file_is_unofficial() {
        let dir = std::env::temp_dir().join("fx-buildcheck-test-missing");
        assert_eq!(check(Some(PUB_A.into()), Some(dir.join("build.sig"))), BuildStatus::Unofficial);
        assert_eq!(check(None, Some(dir.join("build.sig"))), BuildStatus::Unknown);
    }
}
