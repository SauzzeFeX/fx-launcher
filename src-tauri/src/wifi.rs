//! Wi-Fi readings that don't need location access. Windows 11 24H2 puts the
//! network name, nearby networks and scanning behind location permission, so
//! FX reads only the signal strength, the link's frame counters and "a scan
//! finished" events. It never reads the network name or access point, never
//! lists networks and never starts a scan. The one Wi-Fi setting FX can
//! change, the opt-in scan hold, lives in `modules::wifihold`. If Windows
//! ever answers "access denied", Wi-Fi readings stop for the rest of the run,
//! so the player is never asked twice.

use std::ffi::c_void;
use std::mem::{offset_of, size_of};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use windows::core::GUID;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::{GetBestInterface, GetIfEntry2, MIB_IF_ROW2};
use windows::Win32::NetworkManagement::WiFi::{
    wlan_interface_state_connected, wlan_intf_opcode_rssi, wlan_intf_opcode_statistics, wlan_notification_acm_scan_complete,
    wlan_notification_acm_scan_fail, WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle, WlanQueryInterface,
    WlanRegisterNotification, L2_NOTIFICATION_DATA, WLAN_INTERFACE_INFO, WLAN_INTERFACE_INFO_LIST, WLAN_INTF_OPCODE,
    WLAN_NOTIFICATION_SOURCE_ACM, WLAN_NOTIFICATION_SOURCE_NONE, WLAN_PHY_FRAME_STATISTICS, WLAN_STATISTICS,
};

static DENIED: AtomicBool = AtomicBool::new(false);
const ERROR_ACCESS_DENIED: u32 = 5;
const IF_TYPE_IEEE80211: u32 = 71;
/// Frames a second needed before a retry share means anything.
const MIN_FRAMES: u64 = 20;

/// One second of Wi-Fi readings.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Second {
    /// Signal strength, dBm (about -30 excellent to -90 unusable).
    pub rssi: Option<i32>,
    /// Share of frames sent this second that needed a retry or failed, 0-100.
    pub retry: Option<f32>,
    /// Background scans for networks that finished this second.
    pub scans: u32,
}

/// The link's frame counters, all radios added up.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Counters {
    pub sent: u64,
    pub retried: u64,
    pub failed: u64,
}

/// None after a counter reset (reconnect, roam) or with too little traffic.
pub fn retry_share(prev: Counters, now: Counters) -> Option<f32> {
    let sent = now.sent.checked_sub(prev.sent)?;
    let retried = now.retried.checked_sub(prev.retried)?;
    let failed = now.failed.checked_sub(prev.failed)?;
    (sent >= MIN_FRAMES).then(|| ((retried + failed) as f64 / (sent + failed) as f64 * 100.0).min(100.0) as f32)
}

/// Drivers that don't support the reading answer 0.
pub fn valid_rssi(v: i32) -> Option<i32> {
    (-110..=-1).contains(&v).then_some(v)
}

/// "strong", "fair" or "weak".
pub fn signal(rssi: i32) -> &'static str {
    match rssi {
        -60.. => "strong",
        -70..=-61 => "fair",
        _ => "weak",
    }
}

fn is_scan(code: u32) -> bool {
    code == wlan_notification_acm_scan_complete.0 as u32 || code == wlan_notification_acm_scan_fail.0 as u32
}

/// True on success. Access denied turns Wi-Fi readings off for good.
fn latch(flag: &AtomicBool, code: u32) -> bool {
    if code == ERROR_ACCESS_DENIED {
        flag.store(true, Ordering::SeqCst);
    }
    code == 0
}

fn ok(code: u32) -> bool {
    latch(&DENIED, code)
}

/// The Wi-Fi adapter internet traffic leaves through, or None (a cable, no
/// connection). Reads the routing table only; nothing is sent.
pub fn route_guid() -> Option<GUID> {
    let mut idx = 0u32;
    // 1.1.1.1 (the same in either byte order).
    if unsafe { GetBestInterface(u32::from_ne_bytes([1, 1, 1, 1]), &mut idx) } != 0 {
        return None;
    }
    let mut row = MIB_IF_ROW2 { InterfaceIndex: idx, ..Default::default() };
    if unsafe { GetIfEntry2(&mut row) }.0 != 0 {
        return None;
    }
    (row.Type == IF_TYPE_IEEE80211).then_some(row.InterfaceGuid)
}

/// Whether the adapter `guid` is connected, asked through an open WLAN handle.
pub(crate) fn connected(handle: HANDLE, guid: &GUID) -> bool {
    connected_by(handle, guid, ok)
}

/// Same, without turning Wi-Fi readings off on access denied (the scan
/// hold's own handle must not affect them).
pub(crate) fn connected_quiet(handle: HANDLE, guid: &GUID) -> bool {
    connected_by(handle, guid, |code| code == 0)
}

fn connected_by(handle: HANDLE, guid: &GUID, ok: fn(u32) -> bool) -> bool {
    let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    if !ok(unsafe { WlanEnumInterfaces(handle, None, &mut list) }) || list.is_null() {
        return false;
    }
    let n = unsafe { (*list).dwNumberOfItems } as usize;
    let first = unsafe { std::ptr::addr_of!((*list).InterfaceInfo) } as *const WLAN_INTERFACE_INFO;
    let found = (0..n).any(|i| {
        let info = unsafe { &*first.add(i) };
        info.InterfaceGuid == *guid && info.isState == wlan_interface_state_connected
    });
    unsafe { WlanFreeMemory(list as *const c_void) };
    found
}

/// The Wi-Fi adapter's model name and driver version, for the Wi-Fi log:
/// the adapter internet traffic leaves through, else the first one. Reads
/// the interface list and the adapter's driver entry only; never the network
/// name. Unchecked text: the log decides what it keeps.
pub fn adapter() -> Option<(String, Option<String>)> {
    let (mut ver, mut handle) = (0u32, HANDLE::default());
    if unsafe { WlanOpenHandle(2, None, &mut ver, &mut handle) } != 0 {
        return None;
    }
    let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    let mut found = None;
    if unsafe { WlanEnumInterfaces(handle, None, &mut list) } == 0 && !list.is_null() {
        let n = unsafe { (*list).dwNumberOfItems } as usize;
        let first = unsafe { std::ptr::addr_of!((*list).InterfaceInfo) } as *const WLAN_INTERFACE_INFO;
        let infos: Vec<&WLAN_INTERFACE_INFO> = (0..n).map(|i| unsafe { &*first.add(i) }).collect();
        let route = route_guid();
        found = infos.iter().find(|i| Some(i.InterfaceGuid) == route).or(infos.first()).map(|i| {
            let d = &i.strInterfaceDescription;
            (String::from_utf16_lossy(&d[..d.iter().position(|&c| c == 0).unwrap_or(d.len())]), i.InterfaceGuid)
        });
        unsafe { WlanFreeMemory(list as *const c_void) };
    }
    unsafe { WlanCloseHandle(handle, None) };
    let (model, guid) = found?;
    Some((model, driver_version(&guid)))
}

/// "{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}", as the registry writes it.
fn guid_text(g: &GUID) -> String {
    let d = g.data4;
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        g.data1, g.data2, g.data3, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
    )
}

/// The driver version from the network adapter's entry under the network
/// device class (readable without admin).
fn driver_version(guid: &GUID) -> Option<String> {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
    let id = guid_text(guid);
    let class = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SYSTEM\CurrentControlSet\Control\Class\{4d36e972-e325-11ce-bfc1-08002be10318}")
        .ok()?;
    class.enum_keys().flatten().find_map(|name| {
        let key = class.open_subkey(&name).ok()?;
        let cfg: String = key.get_value("NetCfgInstanceId").ok()?;
        if !cfg.eq_ignore_ascii_case(&id) {
            return None;
        }
        key.get_value::<String, _>("DriverVersion").ok()
    })
}

struct Watch {
    guid: GUID,
    scans: AtomicU32,
}

unsafe extern "system" fn on_note(data: *mut L2_NOTIFICATION_DATA, ctx: *mut c_void) {
    if data.is_null() || ctx.is_null() {
        return;
    }
    let (d, w) = unsafe { (&*data, &*(ctx as *const Watch)) };
    if d.NotificationSource == WLAN_NOTIFICATION_SOURCE_ACM && is_scan(d.NotificationCode) && d.InterfaceGuid == w.guid {
        w.scans.fetch_add(1, Ordering::Relaxed);
    }
}

/// Reads one Wi-Fi adapter. Lives on one thread.
pub struct Probe {
    handle: HANDLE,
    pub guid: GUID,
    /// Shared with the notification callback; released after the handle closes.
    watch: Option<*const Watch>,
    last: Option<Counters>,
    seen: u32,
}

impl Probe {
    /// None unless internet traffic goes over a connected Wi-Fi adapter and
    /// Windows allows the readings. `scans` also counts background scans.
    pub fn open(scans: bool) -> Option<Probe> {
        if DENIED.load(Ordering::SeqCst) {
            return None;
        }
        let guid = route_guid()?;
        let (mut ver, mut handle) = (0u32, HANDLE::default());
        if !ok(unsafe { WlanOpenHandle(2, None, &mut ver, &mut handle) }) {
            return None;
        }
        let mut p = Probe { handle, guid, watch: None, last: None, seen: 0 };
        if !p.connected() {
            return None;
        }
        if scans {
            let w = Arc::into_raw(Arc::new(Watch { guid, scans: AtomicU32::new(0) }));
            let code = unsafe { WlanRegisterNotification(handle, WLAN_NOTIFICATION_SOURCE_ACM, false, Some(on_note), Some(w as *const c_void), None, None) };
            if ok(code) {
                p.watch = Some(w);
            } else {
                drop(unsafe { Arc::from_raw(w) });
            }
        }
        Some(p)
    }

    fn connected(&self) -> bool {
        connected(self.handle, &self.guid)
    }

    /// Runs `f` on the answer to `opcode` (with its size) and frees it.
    fn query<T>(&self, opcode: WLAN_INTF_OPCODE, f: impl FnOnce(*const u8, usize) -> Option<T>) -> Option<T> {
        if DENIED.load(Ordering::SeqCst) {
            return None;
        }
        let (mut size, mut data) = (0u32, std::ptr::null_mut::<c_void>());
        if !ok(unsafe { WlanQueryInterface(self.handle, &self.guid, opcode, None, &mut size, &mut data, None) }) || data.is_null() {
            return None;
        }
        let out = f(data as *const u8, size as usize);
        unsafe { WlanFreeMemory(data) };
        out
    }

    fn rssi(&self) -> Option<i32> {
        self.query(wlan_intf_opcode_rssi, |p, n| (n >= size_of::<i32>()).then(|| unsafe { (p as *const i32).read_unaligned() }))
            .and_then(valid_rssi)
    }

    fn counters(&self) -> Option<Counters> {
        self.query(wlan_intf_opcode_statistics, |p, n| {
            let base = offset_of!(WLAN_STATISTICS, PhyCounters);
            let each = size_of::<WLAN_PHY_FRAME_STATISTICS>();
            if n < base {
                return None;
            }
            let phys = unsafe { (*(p as *const WLAN_STATISTICS)).dwNumberOfPhys } as usize;
            let phys = phys.min((n - base) / each);
            if phys == 0 {
                return None;
            }
            let mut c = Counters::default();
            for i in 0..phys {
                let s = unsafe { (p.add(base + i * each) as *const WLAN_PHY_FRAME_STATISTICS).read_unaligned() };
                c.sent += s.ullTransmittedFrameCount;
                c.retried += s.ullRetryCount;
                c.failed += s.ullFailedCount;
            }
            Some(c)
        })
    }

    /// This second's readings. Call about once a second. None once readings
    /// were refused, or when the adapter gave nothing (no longer connected).
    pub fn read(&mut self) -> Option<Second> {
        if DENIED.load(Ordering::SeqCst) {
            return None;
        }
        let now = self.counters();
        let rssi = self.rssi();
        let retry = self.last.zip(now).and_then(|(a, b)| retry_share(a, b));
        self.last = now;
        let scans = self.watch.map_or(0, |w| {
            let total = unsafe { &*w }.scans.load(Ordering::Relaxed);
            let n = total.wrapping_sub(self.seen);
            self.seen = total;
            n
        });
        (rssi.is_some() || now.is_some()).then_some(Second { rssi, retry, scans })
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        unsafe {
            if self.watch.is_some() {
                // Result ignored: closing the handle below unregisters too.
                WlanRegisterNotification(self.handle, WLAN_NOTIFICATION_SOURCE_NONE, true, None, None, None, None);
            }
            // Closing discards pending notifications; Windows doesn't spell
            // out that it waits for one already running, so a late callback
            // is the one theoretical risk (it only bumps a counter).
            WlanCloseHandle(self.handle, None);
            if let Some(w) = self.watch.take() {
                drop(Arc::from_raw(w));
            }
        }
    }
}

/// Signal strength right now, when internet traffic goes over Wi-Fi.
pub fn signal_now() -> Option<i32> {
    Probe::open(false)?.read()?.rssi
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(sent: u64, retried: u64, failed: u64) -> Counters {
        Counters { sent, retried, failed }
    }

    #[test]
    fn retry_share_needs_traffic_and_survives_resets() {
        assert_eq!(retry_share(c(1000, 100, 0), c(1100, 110, 0)), Some(10.0));
        // Failed frames count as tries that didn't get through.
        assert_eq!(retry_share(c(0, 0, 0), c(90, 0, 10)), Some(10.0));
        // Too little traffic to judge.
        assert_eq!(retry_share(c(1000, 100, 0), c(1010, 105, 0)), None);
        // Counters start over after a reconnect or roam.
        assert_eq!(retry_share(c(1000, 100, 0), c(50, 5, 0)), None);
    }

    #[test]
    fn signal_words_and_unsupported_readings() {
        assert_eq!(valid_rssi(0), None);
        assert_eq!(valid_rssi(-200), None);
        assert_eq!(valid_rssi(-55), Some(-55));
        assert_eq!(signal(-45), "strong");
        assert_eq!(signal(-60), "strong");
        assert_eq!(signal(-65), "fair");
        assert_eq!(signal(-71), "weak");
    }

    #[test]
    fn access_denied_switches_readings_off() {
        let flag = AtomicBool::new(false);
        assert!(latch(&flag, 0));
        assert!(!latch(&flag, 50), "not supported");
        assert!(!flag.load(Ordering::SeqCst));
        assert!(!latch(&flag, ERROR_ACCESS_DENIED));
        assert!(flag.load(Ordering::SeqCst));
    }

    /// Live: prints what this PC reports. `cargo test -- --ignored live_wifi --nocapture`
    #[test]
    #[ignore]
    fn live_wifi() {
        println!("route over Wi-Fi: {}", route_guid().is_some());
        if let Some(mut p) = Probe::open(true) {
            for _ in 0..3 {
                std::thread::sleep(std::time::Duration::from_secs(1));
                println!("{:?}", p.read());
            }
        }
        println!("signal now: {:?}, denied: {}", signal_now(), DENIED.load(Ordering::SeqCst));
        println!("adapter: {:?}", adapter());
    }

    #[test]
    fn guids_read_as_the_registry_writes_them() {
        let g = GUID::from_values(0x0a1b2c3d, 0x4e5f, 0x6071, [0x82, 0x93, 0xa4, 0xb5, 0xc6, 0xd7, 0xe8, 0xf9]);
        assert_eq!(guid_text(&g), "{0A1B2C3D-4E5F-6071-8293-A4B5C6D7E8F9}");
    }

    #[test]
    fn only_finished_scans_count() {
        assert!(is_scan(7) && is_scan(8));
        assert!(!is_scan(26), "a list refresh follows a scan; counting it would double up");
        assert!(!is_scan(10));
    }
}
