//! Win32 helpers: resolving .lnk shortcuts and extracting exe icons as PNG.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Result};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, PrivateExtractIconsW, HICON, ICONINFO};

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub struct LinkInfo {
    pub target: PathBuf,
    pub args: Option<String>,
    pub working_dir: Option<String>,
}

/// Resolves a `.lnk` file to its target. Must be called from a thread where
/// blocking is fine (COM is initialised per call; repeated init is harmless).
pub fn resolve_lnk(lnk: &Path) -> Result<LinkInfo> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let pf: IPersistFile = link.cast()?;
        let w = wide(lnk.as_os_str());
        pf.Load(PCWSTR(w.as_ptr()), STGM_READ)?;
        let mut buf = [0u16; 1024];
        link.GetPath(&mut buf, std::ptr::null_mut(), 0)?;
        let target = from_wide(&buf);
        if target.is_empty() {
            return Err(anyhow!("shortcut has no file target"));
        }
        let mut abuf = [0u16; 2048];
        let args = link.GetArguments(&mut abuf).ok().map(|_| from_wide(&abuf)).filter(|s| !s.trim().is_empty());
        let mut wbuf = [0u16; 1024];
        let working_dir = link
            .GetWorkingDirectory(&mut wbuf)
            .ok()
            .map(|_| from_wide(&wbuf))
            .filter(|s| !s.trim().is_empty());
        Ok(LinkInfo { target: PathBuf::from(target), args, working_dir })
    }
}

/// Largest frame width in an icon directory (ICONDIR for .ico files,
/// GRPICONDIR for exe resources; both store width as a byte, 0 = 256).
fn max_frame_size(dir: &[u8], entry_len: usize) -> Option<u32> {
    let count = u16::from_le_bytes(dir.get(4..6)?.try_into().ok()?) as usize;
    (0..count)
        .filter_map(|i| dir.get(6 + i * entry_len).copied())
        .map(|b| if b == 0 { 256 } else { b as u32 })
        .max()
}

/// The biggest icon size the file actually contains, so we can extract it
/// without Windows stretching a small icon up to 256px (which looks blurry).
fn native_icon_size(source: &Path) -> Option<u32> {
    let is_ico = source.extension().is_some_and(|e| e.eq_ignore_ascii_case("ico"));
    if is_ico {
        let mut head = vec![0u8; 6 + 16 * 64];
        use std::io::Read;
        let n = std::fs::File::open(source).ok()?.read(&mut head).ok()?;
        return max_frame_size(&head[..n], 16);
    }
    use windows::core::BOOL;
    use windows::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows::Win32::System::LibraryLoader::{
        EnumResourceNamesW, FindResourceW, LoadLibraryExW, LoadResource, LockResource, SizeofResource,
        LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE,
    };
    use windows::Win32::UI::WindowsAndMessaging::RT_GROUP_ICON;

    // Reads the first icon group, the same one PrivateExtractIconsW uses for index 0.
    unsafe extern "system" fn first_group(module: HMODULE, kind: PCWSTR, name: PCWSTR, out: isize) -> BOOL {
        let out = &mut *(out as *mut Option<u32>);
        let res = FindResourceW(Some(module), name, kind);
        if !res.is_invalid() {
            let len = SizeofResource(Some(module), res) as usize;
            if let Ok(h) = LoadResource(Some(module), res) {
                let ptr = LockResource(h) as *const u8;
                if !ptr.is_null() && len >= 6 {
                    *out = max_frame_size(std::slice::from_raw_parts(ptr, len), 14);
                }
            }
        }
        BOOL(0) // stop after the first group
    }

    let w = wide(source.as_os_str());
    unsafe {
        let module = LoadLibraryExW(PCWSTR(w.as_ptr()), None, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE).ok()?;
        let mut size: Option<u32> = None;
        let _ = EnumResourceNamesW(Some(module), RT_GROUP_ICON, Some(first_group), &mut size as *mut _ as isize);
        let _ = FreeLibrary(module);
        size
    }
}

/// Extracts the largest icon the file really has (up to 256px) from an
/// exe/dll/ico, writes it as a PNG, and returns its pixel size.
pub fn extract_icon_png(source: &Path, out: &Path) -> Result<u32> {
    let w = wide(source.as_os_str());
    if w.len() > 260 {
        return Err(anyhow!("path too long for icon extraction"));
    }
    let mut name = [0u16; 260];
    name[..w.len()].copy_from_slice(&w);
    let size = native_icon_size(source).unwrap_or(256).clamp(16, 256) as i32;

    unsafe {
        let mut icons = [HICON::default(); 1];
        let mut id = 0u32;
        let n = PrivateExtractIconsW(&name, 0, size, size, Some(&mut icons), Some(&mut id), 0);
        if n == 0 || n == u32::MAX || icons[0].is_invalid() {
            return Err(anyhow!("no icon in {}", source.display()));
        }
        let hicon = icons[0];
        let result = icon_to_rgba(hicon);
        let _ = DestroyIcon(hicon);
        let (width, height, rgba) = result?;

        if let Some(dir) = out.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = std::fs::File::create(out)?;
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header()?;
        writer.write_image_data(&rgba)?;
        Ok(width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_frame_sizes() {
        // ICONDIR: reserved, type=1, count=2; entries 16 bytes each, width first.
        let mut ico = vec![0, 0, 1, 0, 2, 0];
        ico.extend([48u8].iter().chain([0u8; 15].iter()));
        ico.extend([0u8].iter().chain([0u8; 15].iter())); // 0 = 256
        assert_eq!(max_frame_size(&ico, 16), Some(256));
        assert_eq!(max_frame_size(&ico[..22], 16), Some(48));
        assert_eq!(max_frame_size(&[0, 0], 16), None);
    }

    #[test]
    fn native_size_of_a_system_exe() {
        // notepad.exe ships a 256px icon on every supported Windows.
        let p = Path::new(r"C:\Windows\System32\notepad.exe");
        if p.exists() {
            assert_eq!(native_icon_size(p), Some(256));
        }
    }
}

unsafe fn icon_to_rgba(hicon: HICON) -> Result<(u32, u32, Vec<u8>)> {
    let mut info = ICONINFO::default();
    GetIconInfo(hicon, &mut info)?;
    let color = info.hbmColor;
    let mask = info.hbmMask;
    let cleanup = || {
        if !color.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(color.0));
        }
        if !mask.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(mask.0));
        }
    };
    if color.is_invalid() {
        cleanup();
        return Err(anyhow!("monochrome icons are not supported"));
    }
    let mut bm = BITMAP::default();
    if GetObjectW(HGDIOBJ(color.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _)) == 0 {
        cleanup();
        return Err(anyhow!("GetObject failed"));
    }
    let (w, h) = (bm.bmWidth, bm.bmHeight);
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let dc = CreateCompatibleDC(None);
    let lines = GetDIBits(dc, color, 0, h as u32, Some(buf.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS);
    let _ = DeleteDC(dc);
    cleanup();
    if lines == 0 {
        return Err(anyhow!("GetDIBits failed"));
    }
    // BGRA -> RGBA. Old icons carry no alpha channel; treat them as opaque.
    let has_alpha = buf.chunks_exact(4).any(|p| p[3] != 0);
    for px in buf.chunks_exact_mut(4) {
        px.swap(0, 2);
        if !has_alpha {
            px[3] = 255;
        }
    }
    Ok((w as u32, h as u32, buf))
}

/// Opens a file, URI or shortcut through the shell (handles protocol
/// handlers such as `steam://`, `.lnk` files and UAC elevation prompts).
pub fn shell_open(target: &str, args: Option<&str>, dir: Option<&str>) -> Result<()> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let file = wide(OsStr::new(target));
    let params = args.map(|a| wide(OsStr::new(a)));
    let directory = dir.map(|d| wide(OsStr::new(d)));
    let op = wide(OsStr::new("open"));
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let r = ShellExecuteW(
            None,
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            params.as_ref().map_or(PCWSTR::null(), |p| PCWSTR(p.as_ptr())),
            directory.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            SW_SHOWNORMAL,
        );
        // Values <= 32 are error codes.
        if (r.0 as isize) <= 32 {
            return Err(anyhow!("the shell could not open {target} (code {})", r.0 as isize));
        }
    }
    Ok(())
}

/// Runs `exe args` as administrator: Windows shows its permission prompt,
/// then this waits (up to `timeout`) and returns the exit code. Saying no
/// to the prompt returns an error that says so.
/// `run_elevated` stopped waiting, but the process may still be working.
#[derive(Debug)]
pub struct StillRunning;

impl std::fmt::Display for StillRunning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the change is taking too long. Run the PC check again in a minute to see if it went through")
    }
}

impl std::error::Error for StillRunning {}

pub fn run_elevated(exe: &str, args: &str, timeout: std::time::Duration) -> Result<u32> {
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    // Backstop: callers check first, for their own wording.
    if !admin_allowed() {
        return Err(anyhow!(ADMIN_BLOCKED));
    }
    let file = wide(OsStr::new(exe));
    let params = wide(OsStr::new(args));
    let verb = wide(OsStr::new("runas"));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Err(e) = ShellExecuteExW(&mut info) {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                return Err(anyhow!("Windows asked for permission and it wasn't given, so nothing was changed."));
            }
            return Err(anyhow!("couldn't start the change: {e}"));
        }
        let h = info.hProcess;
        if h.is_invalid() {
            return Err(anyhow!("couldn't follow the change after starting it"));
        }
        let waited = WaitForSingleObject(h, timeout.as_millis().min(u32::MAX as u128) as u32);
        let mut code = 0u32;
        let got = GetExitCodeProcess(h, &mut code);
        let _ = CloseHandle(h);
        if waited != WAIT_OBJECT_0 {
            return Err(StillRunning.into());
        }
        got.map_err(|e| anyhow!("couldn't read the result: {e}"))?;
        Ok(code)
    }
}

/// Opens Explorer with the file selected.
pub fn reveal_in_explorer(path: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    let target = if path.exists() { path.to_path_buf() } else { path.parent().map(Path::to_path_buf).unwrap_or_default() };
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", target.display()))
        .spawn()?;
    Ok(())
}

/// One monitor attached to the desktop.
pub struct DisplayInfo {
    pub width: u32,
    pub height: u32,
    pub current_hz: u32,
    /// Highest refresh rate the monitor offers at the current resolution.
    pub max_hz: u32,
}

/// Lists active monitors with their current and best refresh rate (read-only).
pub fn displays() -> Vec<DisplayInfo> {
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayDevicesW, EnumDisplaySettingsW, DEVMODEW, DISPLAY_DEVICEW, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP,
        ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE,
    };
    let mut out = Vec::new();
    unsafe {
        for i in 0..16u32 {
            let mut dd = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
            if !EnumDisplayDevicesW(PCWSTR::null(), i, &mut dd, 0).as_bool() {
                break;
            }
            if !dd.StateFlags.contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP) {
                continue;
            }
            let name = PCWSTR(dd.DeviceName.as_ptr());
            let mut cur = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
            if !EnumDisplaySettingsW(name, ENUM_CURRENT_SETTINGS, &mut cur).as_bool() {
                continue;
            }
            let (w, h) = (cur.dmPelsWidth, cur.dmPelsHeight);
            let mut max_hz = cur.dmDisplayFrequency;
            for j in 0..2000u32 {
                let mut m = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
                if !EnumDisplaySettingsW(name, ENUM_DISPLAY_SETTINGS_MODE(j), &mut m).as_bool() {
                    break;
                }
                if m.dmPelsWidth == w && m.dmPelsHeight == h {
                    max_hz = max_hz.max(m.dmDisplayFrequency);
                }
            }
            out.push(DisplayInfo { width: w, height: h, current_hz: cur.dmDisplayFrequency, max_hz });
        }
    }
    out
}

/// Re-applies the mouse acceleration settings live (after the registry
/// values were changed), so no sign-out is needed.
pub fn apply_mouse_accel(speed: i32, threshold1: i32, threshold2: i32) -> Result<()> {
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPIF_SENDCHANGE, SPI_SETMOUSE};
    let mut v = [threshold1, threshold2, speed];
    unsafe { SystemParametersInfoW(SPI_SETMOUSE, 0, Some(v.as_mut_ptr() as *mut _), SPIF_SENDCHANGE)? };
    Ok(())
}

/// True when the PC runs on battery right now (laptops).
pub fn on_battery() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s = SYSTEM_POWER_STATUS::default();
    // ACLineStatus 0 = offline; BatteryFlag 128 = no system battery.
    unsafe { GetSystemPowerStatus(&mut s).is_ok() && s.ACLineStatus == 0 && s.BatteryFlag != 128 }
}

/// Brings an FX window to the front without faking input. Tauri's own
/// `set_focus` falls back to a synthetic Alt key press (SendInput) when
/// Windows refuses, which a game in the foreground would receive. Here a
/// refusal just leaves the window shown behind (Windows flashes its taskbar
/// button instead).
pub fn focus<R: tauri::Runtime>(w: &tauri::WebviewWindow<R>) {
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    if let Ok(h) = w.hwnd() {
        let _ = unsafe { SetForegroundWindow(windows::Win32::Foundation::HWND(h.0)) };
    }
}

/// What FX says when it won't do a change for the whole PC.
pub const ADMIN_BLOCKED: &str =
    "FX isn't installed in Program Files, so it can't safely change settings for the whole PC. To use these, uninstall FX, then install it again and choose all users.";

pub(crate) fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

/// `exe` sits inside one of `dirs` (paths already canonical; case ignored).
pub(crate) fn inside(exe: &Path, dirs: &[PathBuf]) -> bool {
    let exe = exe.to_string_lossy().to_lowercase();
    dirs.iter().any(|d| {
        let d = d.to_string_lossy().to_lowercase();
        let d = d.trim_end_matches('\\');
        !d.is_empty() && exe.strip_prefix(d).is_some_and(|rest| rest.starts_with('\\') && rest.len() > 1)
    })
}

/// FX runs from Program Files, where only an administrator can change its
/// files. Only then may it ask Windows to run its own code (or a command it
/// built) as administrator: a copy in the user's own folders could have been
/// swapped by any program the user runs. A path check, not a check of the
/// folder's permissions.
pub fn install_protected() -> bool {
    use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX64};
    let Some(exe) = std::env::current_exe().ok().and_then(|e| std::fs::canonicalize(e).ok()) else { return false };
    let dirs: Vec<PathBuf> = [&FOLDERID_ProgramFiles, &FOLDERID_ProgramFilesX64]
        .into_iter()
        .filter_map(known_folder)
        .filter_map(|d| std::fs::canonicalize(d).ok())
        .collect();
    inside(&exe, &dirs)
}

/// Whole-PC changes are allowed: FX is installed for all users, or this is a
/// development build.
pub fn admin_allowed() -> bool {
    cfg!(debug_assertions) || install_protected()
}

#[cfg(test)]
mod gate_tests {
    use super::*;

    #[test]
    fn inside_matches_whole_folder_names_only() {
        let pf = [PathBuf::from(r"\\?\C:\Program Files")];
        assert!(inside(Path::new(r"\\?\C:\Program Files\FX Launcher\FX Launcher.exe"), &pf));
        assert!(inside(Path::new(r"\\?\c:\program files\fx launcher\fx launcher.exe"), &pf));
        assert!(!inside(Path::new(r"\\?\C:\Program Files Evil\FX Launcher.exe"), &pf));
        assert!(!inside(Path::new(r"\\?\C:\Users\a\AppData\Local\FX Launcher\FX Launcher.exe"), &pf));
        assert!(!inside(Path::new(r"\\?\C:\Program Files"), &pf));
        assert!(!inside(Path::new(r"\\?\C:\Program Files\"), &pf));
        assert!(!inside(Path::new(r"\\?\C:\x.exe"), &[]));
    }

    #[test]
    fn a_test_build_is_not_installed() {
        assert!(!install_protected(), "cargo test runs from target, not Program Files");
        assert!(admin_allowed(), "debug builds skip the gate");
    }
}
