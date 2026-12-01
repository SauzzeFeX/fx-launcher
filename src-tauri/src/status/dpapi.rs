//! Windows Data Protection (DPAPI) for the Battle.net client secret.
//! The blob only opens for the same Windows user on the same PC.

use windows::core::PCWSTR;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

/// Extra input both calls need, so other programs using DPAPI for this
/// user can't open the blob by accident.
const ENTROPY: &[u8] = b"FX Launcher / game status / Battle.net key";

fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 }
}

/// Copies the output, wipes it when asked, and frees it.
///
/// SAFETY: `out` must come from a successful CryptProtectData /
/// CryptUnprotectData call.
unsafe fn take(out: CRYPT_INTEGER_BLOB, wipe: bool) -> Vec<u8> {
    let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
    if wipe {
        for i in 0..out.cbData as usize {
            std::ptr::write_volatile(out.pbData.add(i), 0);
        }
    }
    let _ = LocalFree(Some(HLOCAL(out.pbData.cast())));
    v
}

pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    let input = blob(data);
    let entropy = blob(ENTROPY);
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: input buffers outlive the call; `out` is freed by `take`.
    unsafe {
        CryptProtectData(&input, PCWSTR::null(), Some(&entropy), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        Some(take(out, false))
    }
}

pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    let input = blob(data);
    let entropy = blob(ENTROPY);
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: as in `protect`; the plain copy in Windows' buffer is wiped.
    unsafe {
        CryptUnprotectData(&input, None, Some(&entropy), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        Some(take(out, true))
    }
}

pub fn to_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn from_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_for_this_user() {
        let plain = b"invented-test-value-123";
        let sealed = protect(plain).unwrap();
        assert_ne!(sealed.as_slice(), plain.as_slice());
        assert!(!to_hex(&sealed).contains(&to_hex(plain)));
        assert_eq!(unprotect(&sealed).unwrap(), plain);
        assert!(unprotect(b"not a blob").is_none());
    }

    #[test]
    fn hex() {
        assert_eq!(to_hex(&[0, 15, 255]), "000fff");
        assert_eq!(from_hex("000fff"), Some(vec![0, 15, 255]));
        assert_eq!(from_hex("0"), None);
        assert_eq!(from_hex("zz"), None);
    }
}
