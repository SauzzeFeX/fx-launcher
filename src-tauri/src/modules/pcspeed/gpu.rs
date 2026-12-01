//! Graphics card link: PCIe lanes in use now against the most the card can
//! use, read from the card's device properties (SetupAPI, no admin, nothing
//! sent to the card). Only a narrower link is a finding (usually the wrong
//! slot); link speed drops on its own while the card idles, so it is shown
//! but never judged. No render benchmark.
//!
//! Known limit (hand check owed): some cards sit behind a PCIe bridge of their
//! own, and the graphics device then reports its link to that bridge, which
//! can read full width whatever slot the card is in. FX doesn't walk up to
//! the bridge.

use serde::{Deserialize, Serialize};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::*;
use windows::Win32::Foundation::DEVPROPKEY;

/// `DEVPKEY_PciDevice_*` (pciprop.h).
const PCI: windows::core::GUID = windows::core::GUID::from_u128(0x3ab22e31_8264_4b4e_9af5_a8d2d8e33e62);
const CUR_SPEED: DEVPROPKEY = DEVPROPKEY { fmtid: PCI, pid: 9 };
const CUR_WIDTH: DEVPROPKEY = DEVPROPKEY { fmtid: PCI, pid: 10 };
const MAX_SPEED: DEVPROPKEY = DEVPROPKEY { fmtid: PCI, pid: 11 };
const MAX_WIDTH: DEVPROPKEY = DEVPROPKEY { fmtid: PCI, pid: 12 };

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub name: String,
    /// Lanes in use now and the most the card can use (x1–x16).
    pub width: u32,
    pub max_width: u32,
    /// PCIe generation now and at most (1 = 2.5 GT/s … 5 = 32 GT/s); 0 when unknown.
    pub speed: u32,
    pub max_speed: u32,
}

fn prop_u32(set: HDEVINFO, dev: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<u32> {
    let mut ty = DEVPROPTYPE(0);
    let mut buf = [0u8; 4];
    unsafe { SetupDiGetDevicePropertyW(set, dev, key, &mut ty, Some(&mut buf), None, 0) }.ok()?;
    (ty == DEVPROP_TYPE_UINT32).then(|| u32::from_le_bytes(buf))
}

fn prop_string(set: HDEVINFO, dev: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<String> {
    let mut ty = DEVPROPTYPE(0);
    let mut buf = [0u8; 512];
    let mut need = 0u32;
    unsafe { SetupDiGetDevicePropertyW(set, dev, key, &mut ty, Some(&mut buf), Some(&mut need), 0) }.ok()?;
    if ty != DEVPROP_TYPE_STRING {
        return None;
    }
    let units: Vec<u16> = buf[..(need as usize).min(buf.len())].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&u| u != 0).collect();
    Some(String::from_utf16_lossy(&units).trim().to_string())
}

/// Every present display adapter that reports a PCIe link. Integrated
/// graphics and virtual adapters usually report none and are left out.
pub fn links() -> Vec<Link> {
    let mut out = Vec::new();
    let Ok(set) = (unsafe { SetupDiGetClassDevsW(Some(&GUID_DEVCLASS_DISPLAY), None, None, DIGCF_PRESENT) }) else {
        return out;
    };
    for i in 0..32 {
        let mut dev = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
        if unsafe { SetupDiEnumDeviceInfo(set, i, &mut dev) }.is_err() {
            break;
        }
        let (Some(width), Some(max_width)) = (prop_u32(set, &dev, &CUR_WIDTH), prop_u32(set, &dev, &MAX_WIDTH)) else { continue };
        if width == 0 || max_width == 0 {
            continue;
        }
        let name = prop_string(set, &dev, &DEVPKEY_Device_FriendlyName)
            .or_else(|| prop_string(set, &dev, &DEVPKEY_Device_DeviceDesc))
            .unwrap_or_else(|| "Graphics card".into());
        out.push(Link {
            name,
            width,
            max_width,
            speed: prop_u32(set, &dev, &CUR_SPEED).unwrap_or(0),
            max_speed: prop_u32(set, &dev, &MAX_SPEED).unwrap_or(0),
        });
    }
    unsafe {
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    out
}

/// "PCIe 4.0" for generation 4.
pub fn gen_text(g: u32) -> Option<String> {
    (1..=6).contains(&g).then(|| format!("PCIe {g}.0"))
}
