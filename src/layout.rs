//! Three windows per monitor: home (behind everything), the bar (on top, with its strip
//! reserved so maximized apps stop at it) and the dock (on top, usually hidden).
use crate::screens::{self, Dock, Screen, SCREENS};
use crate::{config::Edge, monitors::Mon, taskbar, Shared};
use std::collections::{HashMap, HashSet};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Default)]
pub struct Layout {
    placed: HashMap<String, RECT>,
    appbars: HashSet<isize>,
    explorer: isize,
}

pub fn hwnd(w: &WebviewWindow) -> Option<HWND> {
    w.hwnd().ok().map(|h| HWND(h.0 as *mut _))
}

/// Keeps home at the back, and gives the taskbar back if Windows is shutting down.
unsafe extern "system" fn home_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    if m == WM_WINDOWPOSCHANGING {
        let p = &mut *(lp.0 as *mut WINDOWPOS);
        p.hwndInsertAfter = HWND_BOTTOM;
        p.flags &= !SWP_NOZORDER;
    }
    if m == WM_ENDSESSION && wp.0 != 0 {
        taskbar::restore();
    }
    DefSubclassProc(h, m, wp, lp)
}

pub fn rect_of(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    r
}

pub fn place(h: HWND, r: RECT, after: HWND) {
    let fl = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    // Twice: crossing to a monitor with other scaling resizes the window once itself.
    for _ in 0..2 {
        unsafe {
            let _ = SetWindowPos(h, Some(after), r.left, r.top, r.right - r.left, r.bottom - r.top, fl);
        }
    }
}

/// Show and hide always go through these two. The window library keeps its own idea of
/// what's visible and quietly skips a hide it thinks isn't needed, which leaves an
/// invisible window on top eating clicks.
pub fn show(h: HWND) {
    unsafe {
        let _ = ShowWindow(h, SW_SHOW);
    }
}
pub fn hide(h: HWND) {
    unsafe {
        let _ = ShowWindow(h, SW_HIDE);
    }
}
pub fn visible(h: HWND) -> bool {
    unsafe { IsWindowVisible(h).as_bool() }
}
/// Is this one of Frosty's own windows?
pub fn find_ours(h: HWND) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid == std::process::id()
}
pub fn find(app: &AppHandle, label: &str) -> Option<HWND> {
    app.get_webview_window(label).and_then(|w| hwnd(&w))
}

/// Draw everything on the graphics card, including the painting step that Chromium
/// otherwise sometimes leaves to the processor. Every window must use the same flags.
pub const GPU_FLAGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,HardwareMediaKeyHandling --autoplay-policy=no-user-gesture-required \
    --enable-gpu-rasterization --enable-zero-copy --ignore-gpu-blocklist";

/// Sends an event only to the kinds of window that use it, so the rest can stay asleep.
pub fn tell<T: serde::Serialize + Clone>(app: &AppHandle, kinds: &[&str], event: &str, what: T) {
    for label in app.webview_windows().keys() {
        if kinds.contains(&label.split('-').next().unwrap_or("")) {
            let _ = app.emit_to(label.as_str(), event, what.clone());
        }
    }
}

/// Makes sure the bar is really on top. A window that isn't "always on top" should never be
/// above it; if one is, the bar has lost its place and gets it back.
pub fn check_bars(app: &AppHandle, seen: &mut HashMap<usize, isize>) {
    let bars: Vec<(usize, RECT)> = SCREENS.lock().unwrap().iter().enumerate().filter(|(_, s)| s.bar_state == Dock::Shown).map(|(i, s)| (i, s.bar)).collect();
    for (i, r) in bars {
        let Some(bar) = find(app, &format!("bar-{i}")) else { continue };
        let (w, t) = (r.right - r.left, r.bottom - r.top);
        let over = [0.02, 0.5, 0.97].iter().find_map(|f| unsafe {
            let along = |len: i32| (len as f64 * f) as i32;
            let p = if t > w { POINT { x: r.left + w / 2, y: r.top + along(t) } } else { POINT { x: r.left + along(w), y: r.top + t / 2 } };
            let h = GetAncestor(WindowFromPoint(p), GA_ROOT);
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            (h != bar && pid != std::process::id() && !h.is_invalid()).then_some(h)
        });
        let Some(h) = over else {
            seen.remove(&i);
            continue;
        };
        let top = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } & WS_EX_TOPMOST.0 as isize != 0;
        if seen.insert(i, h.0 as isize) != Some(h.0 as isize) {
            crate::log!("layout", "bar {i} is under {} ({}), always on top: {top}", crate::apps::owner(h), taskbar::class_of(h));
        }
        if !top {
            unsafe {
                let _ = ShowWindow(bar, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(bar, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                let _ = SetWindowPos(bar, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
}

/// Over a live wallpaper, home is a line of pixels short too, for the same reason as the stage.
fn home_rect(m: RECT, see: bool) -> RECT {
    if see { crate::stage::stage_rect(m) } else { m }
}

/// Lets the mouse through to whatever is behind a window.
pub fn click_through(h: HWND, on: bool) {
    let bits = (WS_EX_TRANSPARENT | WS_EX_LAYERED).0 as isize;
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        SetWindowLongPtrW(h, GWL_EXSTYLE, if on { ex | bits } else { ex & !bits });
    }
}

/// No taskbar button, no border, no corners: just what the page draws.
pub fn plain(h: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) | WS_EX_TOOLWINDOW.0 as isize;
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !(WS_EX_APPWINDOW.0 as isize));
    }
    crate::stage::borderless(h);
}

fn ensure(app: &AppHandle, label: &str, topmost: bool) -> Option<HWND> {
    if let Some(w) = app.get_webview_window(label) {
        return hwnd(&w);
    }
    let w = WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
        .title("FrostyFE")
        .decorations(false)
        .shadow(false)
        .transparent(true)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(topmost)
        .additional_browser_args(GPU_FLAGS)
        .focusable(false)
        .focused(false)
        .visible(false)
        .build()
        .ok()?;
    let h = hwnd(&w)?;
    plain(h);
    unsafe {
        SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) | WS_EX_NOACTIVATE.0 as isize);
    }
    if !topmost {
        let raw = h.0 as isize;
        let _ = app.run_on_main_thread(move || unsafe {
            let _ = SetWindowSubclass(HWND(raw as *mut _), Some(home_proc), 1, 0);
        });
    }
    Some(h)
}

/// Where the bar goes when it doesn't reserve its strip.
fn strip(m: &Mon, edge: Edge, height: f64) -> RECT {
    let px = (height * m.scale).round() as i32;
    screens::slice(&m.rect, edge, px)
}

fn abd(h: HWND) -> APPBARDATA {
    APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: h,
        uCallbackMessage: WM_APP + 77,
        ..Default::default()
    }
}

impl Layout {
    /// Reserves a strip along an edge and returns where it ended up.
    fn reserve(&mut self, h: HWND, m: &Mon, edge: Edge, px: i32) -> RECT {
        let mut d = abd(h);
        unsafe {
            if self.appbars.insert(h.0 as isize) {
                SHAppBarMessage(ABM_NEW, &mut d);
            }
            d.uEdge = match edge {
                Edge::Top => ABE_TOP,
                Edge::Bottom => ABE_BOTTOM,
                Edge::Left => ABE_LEFT,
                Edge::Right => ABE_RIGHT,
            };
            d.rc = m.rect;
            let fit = |rc: &mut RECT| *rc = screens::slice(rc, edge, px);
            fit(&mut d.rc);
            SHAppBarMessage(ABM_QUERYPOS, &mut d);
            fit(&mut d.rc);
            SHAppBarMessage(ABM_SETPOS, &mut d);
        }
        d.rc
    }

    pub fn apply(&mut self, app: &AppHandle, mons: &[Mon]) {
        let (cfg, see) = {
            let st = app.state::<Shared>();
            let s = st.lock().unwrap();
            (s.config.clone(), s.wallpaper)
        };
        // A restarted Explorer has forgotten the reserved strips.
        let ex = taskbar::explorer_tray().0 as isize;
        if ex != self.explorer {
            self.appbars.clear();
            self.explorer = ex;
        }
        // Drop windows for monitors that went away.
        for (label, w) in app.webview_windows() {
            if index(&label).is_some_and(|i| i >= mons.len()) {
                if let Some(h) = hwnd(&w) {
                    if self.appbars.remove(&(h.0 as isize)) {
                        release(h);
                    }
                }
                self.placed.remove(&label);
                let _ = w.destroy();
            }
        }
        let old = SCREENS.lock().unwrap().clone();
        let mut fresh = vec![];
        for (i, m) in mons.iter().enumerate() {
            let label = |k: &str| format!("{k}-{i}");
            let (Some(home), Some(bar), Some(dock)) =
                (ensure(app, &label("home"), false), ensure(app, &label("bar"), true), ensure(app, &label("dock"), true))
            else {
                continue;
            };
            let br = if cfg.bar.auto_hide {
                if self.appbars.remove(&(bar.0 as isize)) {
                    release(bar);
                }
                strip(m, cfg.bar.edge, cfg.bar.height)
            } else {
                self.reserve(bar, m, cfg.bar.edge, (cfg.bar.height * m.scale).round() as i32)
            };
            // With the taskbar gone, maximized apps would fill the whole monitor. Wallpaper
            // Engine takes that for a fullscreen app and freezes the wallpaper, and Frosty
            // would keep the dock away. One line of pixels at the dock's edge prevents both.
            if cfg.bar.auto_hide || cfg.bar.edge != cfg.dock.edge {
                self.reserve(dock, m, cfg.dock.edge, 1);
            }
            let hr = home_rect(m.rect, see);
            place(bar, br, HWND_TOPMOST);
            place(home, hr, HWND_BOTTOM);
            self.placed.insert(label("home"), hr);
            self.placed.insert(label("bar"), br);
            let was = old.get(i);
            let s = Screen {
                mon: m.clone(),
                bar: br,
                bar_hwnd: bar.0 as isize,
                bar_state: was.map(|w| w.bar_state.clone()).unwrap_or(Dock::Hidden),
                bar_boxes: was.map(|w| w.bar_boxes.clone()).unwrap_or_default(),
                bar_rest: None,
                dock_rest: None,
                home_hwnd: home.0 as isize,
                tiles: was.map(|w| w.tiles.clone()).unwrap_or_default(),
                clear: was.is_some_and(|w| w.clear && w.home_hwnd == home.0 as isize),
                game: was.map(|w| w.game).unwrap_or(false),
                dock_hwnd: dock.0 as isize,
                dock_w: was.map(|w| w.dock_w).unwrap_or(400.0),
                dock: was.map(|w| w.dock.clone()).unwrap_or(Dock::Hidden),
                full: was.map(|w| w.full).unwrap_or(false),
            };
            screens::place_dock(&s, &cfg);
            unsafe {
                let _ = ShowWindow(home, SW_SHOWNOACTIVATE);
            }
            fresh.push(s);
            for k in ["home", "bar", "dock"] {
                let geom = serde_json::json!({ "w": m.w() as f64 / m.scale, "h": m.h() as f64 / m.scale });
                app.state::<Shared>().lock().unwrap().geom.insert(label(k), geom.clone());
                let _ = app.emit_to(label(k).as_str(), "geom", geom);
            }
        }
        for (i, s) in fresh.iter().enumerate() {
            let r = s.mon.rect;
            crate::log!("layout", "monitor {i}: {}x{} at {},{} scale {} bar {:?}", s.mon.w(), s.mon.h(), r.left, r.top, s.mon.scale, s.bar);
        }
        *SCREENS.lock().unwrap() = fresh;
    }

    pub fn ready(&self) -> bool {
        !self.placed.is_empty()
    }

    /// Puts back anything that moved or vanished (Explorer restarts, sleep, driver resets).
    pub fn repair(&mut self, app: &AppHandle, mons: &[Mon]) {
        let find = |l: &str| app.get_webview_window(l).and_then(|w| hwnd(&w));
        let bad = self.placed.iter().any(|(label, want)| find(label).map(rect_of) != Some(*want))
            || (0..mons.len()).any(|i| find(&format!("dock-{i}")).is_none());
        let ex = taskbar::explorer_tray().0 as isize;
        if bad || (ex != 0 && ex != self.explorer) {
            self.apply(app, mons);
        }
    }

    /// Notes which monitors have a fullscreen app, and whether it's a game. The thread that
    /// watches the mouse keeps the bar and dock out of its way.
    pub fn set_full(&mut self, full: &[(bool, bool)]) {
        for (i, (f, g)) in full.iter().enumerate() {
            let changed = SCREENS.lock().unwrap().get_mut(i).is_some_and(|s| {
                s.game = *g;
                std::mem::replace(&mut s.full, *f) != *f
            });
            if changed {
                crate::log!("layout", "monitor {i} fullscreen app: {f}, game: {g}");
            }
        }
    }
}

pub fn index(label: &str) -> Option<usize> {
    let (k, i) = label.split_once('-')?;
    ["home", "bar", "dock"].contains(&k).then(|| i.parse().ok())?
}

pub fn release(h: HWND) {
    unsafe {
        SHAppBarMessage(ABM_REMOVE, &mut abd(h));
    }
}
