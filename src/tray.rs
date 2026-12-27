//! App tray icons.
//!
//! Apps add tray icons by messaging the window named "Shell_TrayWnd". We put a window
//! with that name in front of Explorer's, note what goes by, and pass every message on,
//! so the normal tray stays correct too.
use crate::apps;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::*};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

static HOST: AtomicIsize = AtomicIsize::new(0);
static CHANGED: AtomicBool = AtomicBool::new(false);
static ICONS: Mutex<Vec<Icon>> = Mutex::new(vec![]);
static APP: Mutex<Option<AppHandle>> = Mutex::new(None);

#[derive(Clone, Default, Debug)]
struct Icon {
    hwnd: isize,
    uid: u32,
    guid: Option<[u8; 16]>,
    callback: u32,
    version: u32,
    tip: String,
    hidden: bool,
    png: String,
    rev: u32,
}
#[derive(Serialize, Clone)]
pub struct View {
    id: String,
    tip: String,
    png: String,
}

pub fn is_ours(h: HWND) -> bool {
    !h.is_invalid() && h.0 as isize == HOST.load(Relaxed)
}

#[derive(Debug, PartialEq, Default)]
pub struct Note {
    pub msg: u32,
    pub hwnd: u32,
    pub uid: u32,
    pub flags: u32,
    pub callback: u32,
    pub icon: u32,
    pub tip: String,
    pub state: u32,
    pub mask: u32,
    pub version: u32,
    pub guid: [u8; 16],
}

/// The message always uses the 32-bit layout, whatever the sender is.
pub fn parse(b: &[u8]) -> Option<Note> {
    let u = |o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).unwrap_or(0);
    if b.len() < 32 || u(0) != 0x3475_3423 {
        return None;
    }
    let tip: Vec<u16> = b
        .get(32..288)
        .unwrap_or(&[])
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|c| *c != 0)
        .collect();
    let mut guid = [0; 16];
    if let Some(g) = b.get(944..960) {
        guid.copy_from_slice(g);
    }
    Some(Note {
        msg: u(4),
        hwnd: u(12),
        uid: u(16),
        flags: u(20),
        callback: u(24),
        icon: u(28),
        tip: String::from_utf16_lossy(&tip),
        state: u(288),
        mask: u(292),
        version: u(808),
        guid,
    })
}

/// Windows' own volume, network and battery icons; the dock menu has its own.
fn builtin(g: &[u8; 16]) -> bool {
    let id = u32::from_le_bytes([g[0], g[1], g[2], g[3]]);
    (0x7820_AE73..=0x7820_AE77).contains(&id)
}

fn handle(n: Note) -> bool {
    const ICON: u32 = 2;
    const MESSAGE: u32 = 1;
    const TIP: u32 = 4;
    const STATE: u32 = 8;
    const GUID: u32 = 0x20;
    let guid = (n.flags & GUID != 0).then_some(n.guid);
    if guid.as_ref().is_some_and(builtin) {
        return false;
    }
    let hwnd = n.hwnd as i32 as isize;
    let mut list = ICONS.lock().unwrap();
    let at = list.iter().position(|i| match (&guid, &i.guid) {
        (Some(a), Some(b)) => a == b,
        _ => i.hwnd == hwnd && i.uid == n.uid,
    });
    match n.msg {
        0 | 1 => {
            let i = match at {
                Some(i) => i,
                None if n.msg == 0 || n.flags & ICON != 0 => {
                    list.push(Icon { hwnd, uid: n.uid, guid, ..Default::default() });
                    list.len() - 1
                }
                None => return false,
            };
            let it = &mut list[i];
            let was = (it.callback, it.tip.clone(), it.hidden, it.rev);
            it.hwnd = hwnd;
            it.uid = n.uid;
            if n.flags & MESSAGE != 0 {
                it.callback = n.callback;
            }
            if n.flags & TIP != 0 {
                it.tip = n.tip;
            }
            if n.flags & STATE != 0 && n.mask & 1 != 0 {
                it.hidden = n.state & 1 != 0;
            }
            if n.flags & ICON != 0 {
                if let Some(p) = icon_url(HICON(n.icon as i32 as isize as *mut _)) {
                    if p != it.png {
                        it.png = p;
                        it.rev += 1;
                    }
                }
            }
            if was.0 != it.callback {
                crate::log!("tray", "{} #{} takes clicks as {:#x}", apps::owner(HWND(hwnd as *mut _)), n.uid, it.callback);
            }
            was != (it.callback, it.tip.clone(), it.hidden, it.rev)
        }
        2 => at.map(|i| list.remove(i)).is_some(),
        4 => {
            if let Some(i) = at {
                list[i].version = n.version;
                crate::log!("tray", "{} #{} uses version {}", apps::owner(HWND(hwnd as *mut _)), n.uid, n.version);
            }
            false
        }
        _ => false,
    }
}

fn bits(dc: HDC, b: HBITMAP, w: i32, h: i32) -> Option<Vec<u8>> {
    let mut px = vec![0u8; (w * h * 4) as usize];
    let mut bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let n = unsafe { GetDIBits(dc, b, 0, h as u32, Some(px.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS) };
    (n > 0).then_some(px)
}

pub fn icon_url(i: HICON) -> Option<String> {
    unsafe {
        let mut inf = ICONINFO::default();
        GetIconInfo(i, &mut inf).ok()?;
        let r = (|| {
            if inf.hbmColor.is_invalid() {
                return None;
            }
            let mut m = BITMAP::default();
            GetObjectW(inf.hbmColor.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut m as *mut _ as *mut _));
            let (w, h) = (m.bmWidth, m.bmHeight);
            if !(1..=256).contains(&w) || !(1..=256).contains(&h) {
                return None;
            }
            let dc = GetDC(None);
            let color = bits(dc, inf.hbmColor, w, h);
            let mask = bits(dc, inf.hbmMask, w, h);
            ReleaseDC(None, dc);
            let mut px = color?;
            // Old-style icons keep their transparency in a separate mask.
            if px.chunks(4).all(|c| c[3] == 0) {
                if let Some(m) = mask {
                    for (c, m) in px.chunks_mut(4).zip(m.chunks(4)) {
                        c[3] = if m[0] == 0 { 255 } else { 0 };
                    }
                }
            }
            apps::encode(px, w as u32, h as u32, false)
        })();
        let _ = DeleteObject(inf.hbmColor.into());
        let _ = DeleteObject(inf.hbmMask.into());
        r
    }
}

/// Full paths of the programs that have a tray icon, lowercase.
pub fn owners() -> Vec<String> {
    let hs: Vec<isize> = ICONS.lock().unwrap().iter().map(|i| i.hwnd).collect();
    let mut v: Vec<String> = hs.into_iter().map(|h| apps::program(HWND(h as *mut _))).filter(|p| p.contains('\\')).collect();
    v.sort();
    v.dedup();
    v
}

pub fn view() -> Vec<View> {
    let mut l = ICONS.lock().unwrap();
    // Crashed apps never say goodbye.
    l.retain(|i| unsafe { IsWindow(Some(HWND(i.hwnd as *mut _))).as_bool() });
    l.iter()
        .filter(|i| !i.hidden && !i.png.is_empty())
        .map(|i| View { id: key(i), tip: i.tip.clone(), png: i.png.clone() })
        .collect()
}
fn key(i: &Icon) -> String {
    format!("{}:{}", i.hwnd, i.uid)
}

/// Passes a click to the app the way the real tray would.
pub fn click(id: &str, button: &str) {
    let Some(i) = ICONS.lock().unwrap().iter().find(|i| key(i) == id).cloned() else {
        crate::log!("WARN", "tray click on an icon that's gone");
        return;
    };
    let h = HWND(i.hwnd as *mut _);
    let who = apps::owner(h);
    if i.callback == 0 {
        // It only ever updated its picture and never said where clicks go.
        crate::log!("WARN", "tray {button} click: {who} #{} gave no click address; asking again", i.uid);
        return ask_again(h);
    }
    let mut sent = vec![];
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        apps::allow_foreground();
        // The app needs permission to come forward, or its menu closes the moment it opens.
        let allowed = AllowSetForegroundWindow(pid).is_ok();
        let mut send = |m: u32| {
            let (w, l) = pack(&i, m, p);
            sent.push(SendNotifyMessageW(h, i.callback, WPARAM(w), LPARAM(l)).is_ok());
        };
        send(WM_MOUSEMOVE);
        match button {
            "right" => {
                send(WM_RBUTTONDOWN);
                std::thread::sleep(std::time::Duration::from_millis(15));
                send(WM_RBUTTONUP);
                if i.version >= 3 {
                    send(WM_CONTEXTMENU);
                }
            }
            "double" => {
                send(WM_LBUTTONDBLCLK);
                send(WM_LBUTTONUP);
            }
            _ => {
                send(WM_LBUTTONDOWN);
                std::thread::sleep(std::time::Duration::from_millis(15));
                send(WM_LBUTTONUP);
                if i.version >= 3 {
                    send(WM_USER); // NIN_SELECT
                }
            }
        }
        crate::log!("tray", "{button} click to {who} #{} via {:#x} v{}: sent {sent:?}, may come forward {allowed}", i.uid, i.callback, i.version);
        std::thread::sleep(std::time::Duration::from_millis(350));
        crate::log!("tray", "after the click, in front: {}", apps::owner(GetForegroundWindow()));
    }
}
/// Version 4 icons want the position too, packed differently.
fn pack(i: &Icon, m: u32, p: POINT) -> (usize, isize) {
    if i.version >= 4 {
        ((p.x as u16 as u32 | (p.y as u16 as u32) << 16) as usize, (m & 0xFFFF | i.uid << 16) as isize)
    } else {
        (i.uid as usize, m as isize)
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_COPYDATA if l.0 != 0 => {
            let d = &*(l.0 as *const COPYDATASTRUCT);
            let mut ours = false;
            if d.dwData == 1 && !d.lpData.is_null() {
                if let Some(n) = parse(std::slice::from_raw_parts(d.lpData as *const u8, d.cbData as usize)) {
                    ours = true;
                    if handle(n) {
                        CHANGED.store(true, Relaxed);
                    }
                }
            }
            let mut out = 0usize;
            let real = crate::taskbar::explorer_tray();
            if !real.is_invalid() {
                SendMessageTimeoutW(real, m, w, l, SMTO_ABORTIFHUNG, 3000, Some(&mut out));
            }
            // Explorer says no to an icon it already has; the app shouldn't hear that.
            LRESULT(if ours { 1 } else { out as isize })
        }
        // Some apps update their icon many times a second; pass it on calmly.
        WM_TIMER if w.0 == 2 => {
            if CHANGED.swap(false, Relaxed) {
                if let Some(a) = APP.lock().unwrap().as_ref() {
                    let _ = a.emit_to("panel", "tray", ());
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            // Stay first in line for the name.
            if FindWindowW(w!("Shell_TrayWnd"), None).map(|f| f != h).unwrap_or(true) {
                let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            LRESULT(0)
        }
        // Everything else meant for the taskbar goes to the taskbar.
        _ if m == WM_COMMAND || (WM_USER..0xC000).contains(&m) => {
            let real = crate::taskbar::explorer_tray();
            let mut out = 0usize;
            if !real.is_invalid() {
                SendMessageTimeoutW(real, m, w, l, SMTO_ABORTIFHUNG, 1000, Some(&mut out));
            }
            LRESULT(out as isize)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// Apps answer this by adding their icons again, click address included.
fn ask_again(to: HWND) {
    unsafe {
        let _ = SendNotifyMessageW(to, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0));
    }
}

/// Starts collecting icons, once. Safe to call again.
pub fn start(app: &AppHandle) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| spawn(Some(app.clone())));
}
pub fn spawn(app: Option<AppHandle>) {
    *APP.lock().unwrap() = app;
    std::thread::spawn(|| unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: w!("Shell_TrayWnd"), ..Default::default() };
        if RegisterClassW(&wc) == 0 {
            return;
        }
        let Ok(h) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            w!("Shell_TrayWnd"),
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(inst),
            None,
        ) else {
            return;
        };
        HOST.store(h.0 as isize, Relaxed);
        let _ = ChangeWindowMessageFilterEx(h, WM_COPYDATA, MSGFLT_ALLOW, None);
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        SetTimer(Some(h), 1, 1000, None);
        SetTimer(Some(h), 2, 400, None);
        crate::log!("tray", "host ready, first in line: {}", FindWindowW(w!("Shell_TrayWnd"), None).is_ok_and(|f| f == h));
        ask_again(HWND_BROADCAST);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn packet(msg: u32, uid: u32, flags: u32, tip: &str) -> Vec<u8> {
        let mut b = vec![0u8; 964];
        let mut put = |o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        put(0, 0x3475_3423);
        put(4, msg);
        put(12, 0xABC);
        put(16, uid);
        put(20, flags);
        put(24, 0x401);
        put(808, 4);
        for (i, c) in tip.encode_utf16().enumerate() {
            b[32 + i * 2..34 + i * 2].copy_from_slice(&c.to_le_bytes());
        }
        b
    }
    #[test]
    fn reads_messages() {
        let n = parse(&packet(0, 7, 5, "Discord")).unwrap();
        assert_eq!((n.hwnd, n.uid, n.callback, n.tip.as_str()), (0xABC, 7, 0x401, "Discord"));
        assert!(parse(&[0; 964]).is_none());
        assert!(parse(&packet(0, 1, 0, "")[..20]).is_none());
        assert!(parse(&packet(0, 1, 0, "")[..100]).is_some()); // short but safe
    }
    #[test]
    fn add_change_remove() {
        let count = || ICONS.lock().unwrap().iter().filter(|i| i.uid == 99).count();
        assert!(handle(parse(&packet(0, 99, 5, "a")).unwrap()));
        handle(parse(&packet(4, 99, 0, "")).unwrap());
        assert!(handle(parse(&packet(1, 99, 4, "b")).unwrap()));
        {
            let l = ICONS.lock().unwrap();
            let i = l.iter().find(|i| i.uid == 99).unwrap();
            assert_eq!((i.version, i.tip.as_str()), (4, "b"));
        }
        assert_eq!(count(), 1);
        assert!(handle(parse(&packet(2, 99, 0, "")).unwrap()));
        assert_eq!(count(), 0);
    }

    /// End to end: an app adds an icon through the host window, then gets the click.
    #[test]
    fn click_reaches_the_app() {
        static GOT: Mutex<Vec<(usize, isize)>> = Mutex::new(vec![]);
        unsafe extern "system" fn app(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if m == 0x401 {
                GOT.lock().unwrap().push((w.0, l.0));
            }
            DefWindowProcW(h, m, w, l)
        }
        unsafe {
            spawn(None);
            let wc = WNDCLASSW { lpfnWndProc: Some(app), lpszClassName: w!("FrostyTestApp"), ..Default::default() };
            RegisterClassW(&wc);
            let h = CreateWindowExW(Default::default(), w!("FrostyTestApp"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, None, None).unwrap();
            for _ in 0..100 {
                if HOST.load(Relaxed) != 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let host = FindWindowW(w!("Shell_TrayWnd"), None).unwrap();
            assert!(is_ours(host));
            assert!(!is_ours(crate::taskbar::explorer_tray()));
            let tell = |mut b: Vec<u8>| {
                b[12..16].copy_from_slice(&(h.0 as usize as u32).to_le_bytes());
                let d = COPYDATASTRUCT { dwData: 1, cbData: b.len() as u32, lpData: b.as_mut_ptr() as *mut _ };
                SendMessageW(host, WM_COPYDATA, Some(WPARAM(h.0 as usize)), Some(LPARAM(&d as *const _ as isize)))
            };
            assert_eq!(tell(packet(0, 5, 5, "Test")).0, 1);
            let id = format!("{}:5", h.0 as isize);
            let pump = || {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                std::mem::take(&mut *GOT.lock().unwrap())
            };
            // SendNotifyMessage waits when the window is on the caller's thread, so click from another.
            let press = |b: &'static str| {
                let id = id.clone();
                let t = std::thread::spawn(move || click(&id, b));
                while !t.is_finished() {
                    let mut m = MSG::default();
                    while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&m);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                pump()
            };
            let old: Vec<isize> = press("left").iter().map(|x| x.1).collect();
            assert_eq!(old, [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP].map(|m| m as isize));
            tell(packet(4, 5, 0, "")); // now version 4
            let new: Vec<isize> = press("right").iter().map(|x| x.1).collect();
            let want = [WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU].map(|m| (m | 5 << 16) as isize);
            assert_eq!(new, want);
            assert_eq!(tell(packet(2, 5, 0, "")).0, 1);
            assert!(ICONS.lock().unwrap().iter().all(|i| i.uid != 5));
        }
    }
}
