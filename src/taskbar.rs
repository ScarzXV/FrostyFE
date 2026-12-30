//! Hiding the Windows taskbar, and making sure it always comes back.
use crate::config;
use std::{fs, os::windows::process::CommandExt, path::PathBuf};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn state_path() -> PathBuf {
    config::dir().join("taskbar-state.txt")
}

pub fn class_of(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

fn bars() -> Vec<HWND> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let c = class_of(h);
        if (c == "Shell_TrayWnd" || c == "Shell_SecondaryTrayWnd") && !crate::tray::is_ours(h) {
            (*(l.0 as *mut Vec<HWND>)).push(h);
        }
        TRUE
    }
    let mut v: Vec<HWND> = vec![];
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

/// Explorer's own taskbar window, even while our tray host shares its class name.
pub fn explorer_tray() -> HWND {
    let mut after = None;
    while let Ok(h) = unsafe { FindWindowExW(None, after, w!("Shell_TrayWnd"), PCWSTR::null()) } {
        if h.is_invalid() {
            break;
        }
        if !crate::tray::is_ours(h) {
            return h;
        }
        after = Some(h);
    }
    HWND::default()
}

fn abd() -> APPBARDATA {
    APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: explorer_tray(),
        ..Default::default()
    }
}
fn get_state() -> u32 {
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut abd()) as u32 }
}
fn set_state(s: u32) {
    let mut d = abd();
    d.lParam = LPARAM(s as isize);
    unsafe {
        SHAppBarMessage(ABM_SETSTATE, &mut d);
    }
}
fn original_state() -> Option<u32> {
    fs::read_to_string(state_path()).ok()?.trim().parse().ok()
}

/// Hide it. Auto-hide is switched on too, so Windows gives its space back.
pub fn hide() {
    if original_state().is_none() {
        let _ = fs::create_dir_all(config::dir());
        // Without a saved state there would be no way back, so don't hide.
        if fs::write(state_path(), get_state().to_string()).is_err() {
            return;
        }
    }
    set_state(ABS_AUTOHIDE);
    rehide();
}

/// Explorer brings the taskbar back after a restart; this puts it away again.
pub fn rehide() {
    for h in bars() {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                if get_state() & ABS_AUTOHIDE == 0 {
                    set_state(ABS_AUTOHIDE);
                }
                let _ = ShowWindowAsync(h, SW_HIDE);
            }
        }
    }
}

/// Show it with the auto-hide setting it had before.
pub fn show() {
    if let Some(s) = original_state() {
        set_state(s);
    }
    for h in bars() {
        unsafe {
            let _ = ShowWindowAsync(h, SW_SHOWNOACTIVATE);
        }
    }
}

/// The list that draws the desktop icons.
fn desktop_icons() -> Option<HWND> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        if let Ok(v) = FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), PCWSTR::null()) {
            if let Ok(i) = FindWindowExW(Some(v), None, w!("SysListView32"), PCWSTR::null()) {
                *(l.0 as *mut Option<HWND>) = Some(i);
                return FALSE;
            }
        }
        TRUE
    }
    let mut out = None;
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut out as *mut _ as isize));
    }
    out
}
fn icons_flag() -> PathBuf {
    config::dir().join("desktop-icons-hidden.txt")
}
/// Only ever un-hides icons that FrostyFE hid.
pub fn set_desktop_icons(visible: bool) {
    let Some(h) = desktop_icons() else { return };
    unsafe {
        if visible {
            if icons_flag().exists() {
                let _ = ShowWindowAsync(h, SW_SHOWNOACTIVATE);
                let _ = fs::remove_file(icons_flag());
            }
        } else if IsWindowVisible(h).as_bool() && fs::write(icons_flag(), "").is_ok() {
            let _ = ShowWindowAsync(h, SW_HIDE);
        }
    }
}

pub fn restore() {
    set_desktop_icons(true);
    show();
    let _ = fs::remove_file(state_path());
}

/// A second copy of the app that waits for the first to end, however it ends.
pub fn spawn_watchdog() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe)
            .args(["--watchdog", &std::process::id().to_string()])
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn();
    }
}

pub fn watchdog(pid: u32) {
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            WaitForSingleObject(h, INFINITE);
            let mut code = 0;
            let _ = GetExitCodeProcess(h, &mut code);
            let _ = CloseHandle(h);
            crate::ending::over(code);
        }
    }
    restore();
    crate::audio::restore();
}
