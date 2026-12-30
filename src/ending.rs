//! Why Frosty closed, for the log: so "it just disappeared" has an answer next time. And
//! putting things right before Windows itself shuts down.
use crate::config;
use std::path::PathBuf;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount64};
use windows::Win32::UI::WindowsAndMessaging::*;

fn path() -> PathBuf {
    config::dir().join("last-close.txt")
}
fn now() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}
/// Closing on purpose.
pub fn note(why: &str) {
    let _ = std::fs::write(path(), format!("{}\t{why}", now()));
}
/// Written by the watchdog when Frosty is gone, unless Frosty said why itself.
pub fn over(code: u32) {
    let said = std::fs::read_to_string(path()).unwrap_or_default();
    if said.starts_with("open") {
        let _ = std::fs::write(path(), format!("{}\t{}", now(), meaning(code)));
    }
}
fn meaning(code: u32) -> String {
    match code {
        0 => "it ended by itself, without closing properly".into(),
        1 => "another program ended it (Task Manager does this)".into(),
        0xC000_0005 => "it crashed (0xC0000005, bad memory access)".into(),
        0xC000_0409 | 0xC000_0374 => format!("it crashed ({code:#010X}, damaged memory)"),
        0x4001_0004 | 0xC000_013A => "Windows was closing everything".into(),
        c => format!("it stopped with code {c:#010X}"),
    }
}
/// Puts the last ending in the log and starts keeping track of this run.
pub fn last_time() {
    let said = std::fs::read_to_string(path()).unwrap_or_default();
    if let Some(l) = story(&said, unsafe { GetTickCount64() } / 1000) {
        crate::log!("app", "{l}");
    }
    let _ = std::fs::write(path(), format!("open\t{}", now()));
}
fn story(said: &str, up: u64) -> Option<String> {
    let (at, why) = said.split_once('\t')?;
    Some(match at {
        // Not even the watchdog got to say anything.
        "open" if up < 600 => format!("last time it was open from {why} until the PC restarted or lost power"),
        "open" => format!("last time it was open from {why}, and both it and its watchdog were ended"),
        _ => format!("last time it closed at {at}: {why}"),
    })
}

/// A window nobody sees, only there so Windows says when it's about to shut down.
pub fn listen() {
    unsafe extern "system" fn f(h: HWND, m: u32, a: WPARAM, l: LPARAM) -> LRESULT {
        match m {
            WM_QUERYENDSESSION => {
                note("Windows was signing out, restarting or shutting down");
                crate::log!("app", "Windows is closing everything");
                crate::audio::close();
                LRESULT(1)
            }
            WM_ENDSESSION => {
                if a.0 == 0 {
                    // Something stopped it, so carry on.
                    let _ = std::fs::write(path(), format!("open\t{}", now()));
                    crate::audio::send(crate::audio::Cmd::Open);
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(h, m, a, l),
        }
    }
    unsafe {
        let i = GetModuleHandleW(None).unwrap_or_default();
        let c = WNDCLASSW { lpfnWndProc: Some(f), hInstance: i.into(), lpszClassName: w!("FrostyFE-bye"), ..Default::default() };
        RegisterClassW(&c);
        let _ = CreateWindowExW(WS_EX_TOOLWINDOW, w!("FrostyFE-bye"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(i.into()), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn says_why() {
        assert_eq!(story("2026-12-30 03:46:56\tClose Frosty in the menu", 5000).unwrap(), "last time it closed at 2026-12-30 03:46:56: Close Frosty in the menu");
        assert!(story("open\t2026-12-30 01:27:00", 60).unwrap().ends_with("until the PC restarted or lost power"));
        assert!(story("open\t2026-12-30 01:27:00", 90_000).unwrap().contains("watchdog"));
        assert_eq!(story("", 1), None);
        assert!(meaning(0xC000_0005).contains("crashed") && meaning(1).contains("Task Manager"));
    }
}
