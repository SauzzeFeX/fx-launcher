//! What the speed test reads from Windows about the line: the adapter's
//! byte counters, whether the connection is metered, and the local hour.
//! All local; nothing here is sent anywhere.

use windows::Win32::Networking::NetworkListManager::{INetworkCostManager, NetworkListManager};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

/// Bytes the adapter has received and sent since Windows started, all
/// programs together. None when the adapter can't be read.
pub fn octets(index: u32) -> Option<(u64, u64)> {
    crate::netinfo::if_row(index).map(|r| (r.InOctets, r.OutOctets))
}

const COST_UNRESTRICTED: u32 = 0x1;
const COST_FIXED: u32 = 0x2;
const COST_VARIABLE: u32 = 0x4;
const COST_OVER_LIMIT: u32 = 0x1_0000;
const COST_ROAMING: u32 = 0x4_0000;
const COST_NEAR_LIMIT: u32 = 0x8_0000;

/// Metered or not, from Windows' cost flags. None: Windows doesn't know.
pub fn metered_from(cost: u32) -> Option<bool> {
    if cost & (COST_FIXED | COST_VARIABLE | COST_OVER_LIMIT | COST_ROAMING | COST_NEAR_LIMIT) != 0 {
        Some(true)
    } else if cost & COST_UNRESTRICTED != 0 {
        Some(false)
    } else {
        None
    }
}

/// Whether Windows says the internet connection is metered (Settings >
/// Network > Metered connection, or a phone hotspot). Needs no admin and
/// no location permission. Blocking: run it off the async workers.
pub fn metered() -> Option<bool> {
    unsafe {
        // This thread may already be in another COM mode; either way the call below works.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let m: INetworkCostManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok()?;
        let mut cost = 0u32;
        m.GetCost(&mut cost, std::ptr::null()).ok()?;
        metered_from(cost)
    }
}

/// This PC's clock: year, month, day and hour (0 to 23). The hour feeds the
/// "evenings are slower" pattern, the date the export's file name.
pub fn local_time() -> (u16, u8, u8, u8) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (t.wYear, t.wMonth as u8, t.wDay as u8, t.wHour.min(23) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cost_flags() {
        assert_eq!(metered_from(COST_UNRESTRICTED), Some(false));
        assert_eq!(metered_from(COST_FIXED), Some(true));
        assert_eq!(metered_from(COST_VARIABLE | COST_ROAMING), Some(true));
        assert_eq!(metered_from(COST_UNRESTRICTED | COST_NEAR_LIMIT), Some(true));
        assert_eq!(metered_from(0), None);
    }

    /// Local only. The shell agents run in is elevated, so this doesn't
    /// prove the read works without admin: that's a hand check.
    #[test]
    #[ignore]
    fn live_link() {
        println!("metered {:?}, hour {}", metered(), local_time().3);
        let i = crate::netinfo::route_index(None).unwrap();
        println!("counters readable: {}", octets(i).is_some());
    }
}
