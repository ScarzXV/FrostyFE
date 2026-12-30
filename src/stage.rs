//! The full-screen layer that holds Start, Search and Tasks, and the small pop-up panel.
use crate::{apps, capture, config, config::Edge, layout, monitors, screens, vitals, Shared};
use serde_json::json;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Clear space around the panel for its shadow, in unscaled pixels.
const PAD: f64 = 34.0;

#[derive(Debug)]
pub struct Panel {
    key: String,
    open: bool,
    /// Bumped on every open and close, so late steps of an old one are ignored.
    turn: u32,
    x: i32,
    y: i32,
    /// The side its opener is on. It opens away from there.
    from: Edge,
    mon: Option<monitors::Mon>,
    closed: Option<(String, Instant)>,
}
impl Default for Panel {
    fn default() -> Self {
        Panel { key: String::new(), open: false, turn: 0, x: 0, y: 0, from: Edge::Top, mon: None, closed: None }
    }
}
impl Panel {
    pub fn is_open(&self) -> bool {
        self.open
    }
}
#[derive(Default, Debug)]
pub struct Stage {
    pub open: bool,
    turn: u32,
    page: String,
    mon: usize,
    since: Option<Instant>,
}

impl Stage {
    pub fn set_page(&mut self, page: String) {
        self.page = page;
    }
}

/// Brings a window forward and makes sure it really got there.
fn take_front(h: HWND, what: &str) {
    for n in 0..6 {
        unsafe {
            apps::allow_foreground();
            let _ = SetForegroundWindow(h);
            if GetForegroundWindow() == h {
                if n > 0 {
                    crate::log!(what, "came to the front on try {}", n + 1);
                }
                return;
            }
        }
        // Windows' own Start got in first and won't give way: close it, then try again.
        if n == 1 && windows_start(&apps::owner(unsafe { GetForegroundWindow() })) {
            crate::log!(what, "closing the Windows Start menu");
            crate::engine::press(windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE);
            std::thread::sleep(Duration::from_millis(60));
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    crate::log!("WARN", "{what} could not come to the front; {} is there", apps::owner(unsafe { GetForegroundWindow() }));
}
/// The Start menu and search that come with Windows.
fn windows_start(exe: &str) -> bool {
    matches!(exe, "startmenuexperiencehost.exe" | "searchhost.exe" | "searchapp.exe")
}

/// Set when Windows can blur what's behind the stage as it moves.
pub static BLUR: AtomicBool = AtomicBool::new(false);

/// The area the stage covers: the whole monitor but for one line of pixels, so Wallpaper
/// Engine doesn't take it for a fullscreen app and pause.
pub fn stage_rect(m: RECT) -> RECT {
    RECT { bottom: m.bottom - 1, ..m }
}
/// Puts away any pop-out that's on screen without being open. Should never find one.
pub fn sweep(app: &AppHandle, before: u32) -> u32 {
    let (stage, panel) = {
        let st = app.state::<Shared>();
        let s = st.lock().unwrap();
        (s.stage.open, s.panel.open)
    };
    let mut found = 0;
    for (l, open, bit) in [("stage", stage, 1), ("panel", panel, 2)] {
        if let Some(h) = layout::find(app, l).filter(|h| !open && layout::visible(*h)) {
            found |= bit;
            // Three looks in a row, or a quick close and reopen would count.
            if before & bit != 0 && before & (bit << 2) != 0 {
                crate::log!("WARN", "{l} was left on screen while closed; hiding it");
                layout::hide(h);
            }
        }
    }
    found | (before & 3) << 2
}
fn ours_in_front() -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    pid == std::process::id()
}

// ---------- stage ----------

/// Opens on the monitor given, or the one the mouse is on. Asking for the page that's
/// already showing closes it.
pub fn open(app: &AppHandle, page: &str, on: Option<usize>) {
    let i = on.unwrap_or_else(screens::at_cursor);
    crate::log!("stage", "open {page} on monitor {i}");
    let Some(m) = monitors::all().get(i).cloned() else { return };
    let turn = {
        let st = app.state::<Shared>();
        let mut s = st.lock().unwrap();
        if s.stage.open && s.stage.mon == i {
            if s.stage.page == page {
                drop(s);
                return close(app);
            }
            s.stage.page = page.into();
            drop(s);
            vitals::TASKS.store(page == "tasks", Relaxed);
            let _ = app.emit_to("stage", "page", page);
            return;
        }
        s.stage.page = page.into();
        s.stage.mon = i;
        s.stage.turn += 1;
        s.stage.turn
    };
    hide_panel(app);
    let Some(h) = layout::find(app, "stage") else {
        crate::log!("WARN", "the stage window is missing");
        return;
    };
    layout::hide(h); // still fading out, or moving from another monitor
    layout::place(h, stage_rect(m.rect), HWND_TOPMOST);
    vitals::TASKS.store(page == "tasks", Relaxed);
    let _ = app.emit_to("stage", "open", json!({ "page": page, "turn": turn }));
    let cfg = app.state::<Shared>().lock().unwrap().config.clone();
    crate::search::refresh(&cfg);
    // If the page never answers, reload it so the next try works.
    let a = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(2500));
        let stuck = {
            let st = a.state::<Shared>();
            let s = st.lock().unwrap();
            s.stage.turn == turn && !s.stage.open
        };
        if stuck {
            crate::log!("WARN", "the stage page did not answer; reloading it");
            if let Some(w) = a.get_webview_window("stage") {
                let _ = w.eval("location.reload()");
            }
        }
    });
}

/// The monitor it's on, or was last.
pub fn on(app: &AppHandle) -> usize {
    app.state::<Shared>().lock().unwrap().stage.mon
}
/// Opens a page, but leaves things alone if it's already showing.
pub fn come_back(app: &AppHandle, page: &str, on: usize) {
    let there = {
        let st = app.state::<Shared>();
        let s = st.lock().unwrap();
        s.stage.open && s.stage.page == page
    };
    if !there {
        open(app, page, Some(on));
    }
}

/// Opens the Files page at a folder. Unlike `open`, asking twice never closes it.
pub fn open_files(app: &AppHandle, path: &str, on: Option<usize>) {
    let _ = app.emit_to("stage", "goto", path);
    let there = {
        let st = app.state::<Shared>();
        let s = st.lock().unwrap();
        s.stage.open && s.stage.page == "files" && s.stage.mon == on.unwrap_or(s.stage.mon)
    };
    if !there {
        open(app, "files", on);
    }
}

/// The page has drawn itself, so it can be seen without a flash.
pub fn ready(app: &AppHandle, turn: u32) {
    let i = {
        let st = app.state::<Shared>();
        let mut s = st.lock().unwrap();
        if s.stage.turn != turn {
            return;
        }
        s.stage.open = true;
        s.stage.since = Some(Instant::now());
        s.stage.mon
    };
    let Some(h) = layout::find(app, "stage") else { return };
    layout::show(h);
    take_front(h, "stage");
    // The bar stays on top and usable.
    if let Some(b) = layout::find(app, &format!("bar-{i}")) {
        unsafe {
            let _ = SetWindowPos(b, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
    crate::log!("stage", "shown");
    let _ = app.emit_to(format!("home-{i}").as_str(), "glide", true);
}

pub fn close(app: &AppHandle) {
    let (i, turn) = {
        let st = app.state::<Shared>();
        let mut s = st.lock().unwrap();
        if !s.stage.open {
            return;
        }
        s.stage.open = false;
        s.stage.turn += 1;
        (s.stage.mon, s.stage.turn)
    };
    crate::log!("stage", "close");
    vitals::TASKS.store(false, Relaxed);
    let _ = app.emit_to("stage", "close", ());
    let _ = app.emit_to(format!("home-{i}").as_str(), "glide", false);
    let a = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(config::paced(260));
        // Unless it was opened again meanwhile.
        if a.state::<Shared>().lock().unwrap().stage.turn == turn {
            if let Some(h) = layout::find(&a, "stage") {
                layout::hide(h);
            }
        }
    });
}

// ---------- panel ----------

/// Frosty's desktop menu. One right-click can be noticed twice, by the page and by the thread
/// that watches the mouse, and a second opening would close it again.
pub fn desk_menu(app: &AppHandle, label: &str) {
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    if LAST.lock().unwrap().replace(Instant::now()).is_some_and(|t| t.elapsed() < Duration::from_millis(350)) {
        return;
    }
    open_panel(app, label, "desk", Some("frosty:".into()), 0.0, None, None);
}
/// `at` is the button's center along the calling window, in unscaled pixels. A widget gives
/// its top as well, and its editor opens right over it.
pub fn open_panel(app: &AppHandle, label: &str, kind: &str, id: Option<String>, at: f64, top: Option<f64>, size: Option<[f64; 2]>) {
    // Right-click menus open at the mouse; the rest open at their button.
    let menu = matches!(kind, "item" | "desk" | "create" | "apps" | "widgets") || (matches!(kind, "edit" | "mixer" | "eq") && label == "panel");
    let from_menu = menu && label == "panel"; // one menu leading to another stays put
    if menu && !from_menu {
        crate::desktop::clicked(label.starts_with("home").then(screens::cursor));
    }
    let i = if from_menu {
        let st = app.state::<Shared>();
        let m = st.lock().unwrap().panel.mon.clone();
        monitors::all().iter().position(|x| Some(x) == m.as_ref()).unwrap_or(0)
    } else if menu {
        screens::at_cursor()
    } else { layout::index(label).unwrap_or(usize::MAX) };
    let Some(m) = monitors::all().get(i).cloned() else { return };
    let Some(h) = app.get_webview_window(label).and_then(|w| layout::hwnd(&w)) else { return };
    let r = layout::rect_of(h);
    let c = screens::cursor();
    let key = if menu { format!("{kind}:{},{}", c.x, c.y) } else { format!("{kind}:{}:{i}", id.clone().unwrap_or_default()) };
    let turn = {
        let st = app.state::<Shared>();
        let mut s = st.lock().unwrap();
        // Clicking the same button again closes it (the click already took its focus).
        if s.panel.open && s.panel.key == key {
            drop(s);
            return hide_panel(app);
        }
        if let Some((k, t)) = s.panel.closed.take() {
            if k == key && t.elapsed() < Duration::from_millis(300) {
                return;
            }
        }
        // The dock's window has empty room above the icons for them to grow into.
        let lift = if kind == "app" { (s.config.dock.window() - s.config.dock.icon_size - 22.0) * m.scale } else { 0.0 } as i32;
        let from = match label.split('-').next() {
            Some("bar") => s.config.bar.edge,
            Some("dock") => s.config.dock.edge,
            _ => Edge::Top,
        };
        let p = &mut s.panel;
        p.key = key;
        if !from_menu {
            let at = (at * m.scale) as i32;
            (p.x, p.y) = match from {
                Edge::Top => (r.left + at, r.bottom - lift),
                Edge::Bottom => (r.left + at, r.top + lift),
                Edge::Left => (r.right - lift, r.top + at),
                Edge::Right => (r.left + lift, r.top + at),
            };
            if let Some(t) = top {
                p.y = r.top + ((t - 4.0) * m.scale) as i32;
            }
        }
        p.open = false; // so hiding the old one below doesn't count as closing this one
        if menu && !from_menu {
            (p.x, p.y) = (c.x + (150.0 * m.scale) as i32, c.y);
        }
        if !from_menu {
            p.from = from;
        }
        p.mon = Some(m.clone());
        p.turn += 1;
        (p.turn, p.from)
    };
    let (turn, from) = turn;
    // Out of the way first, or it would end up in its own backdrop.
    if let Some(h) = layout::find(app, "panel") {
        layout::hide(h);
    }
    crate::log!("panel", "open {kind} on monitor {i}");
    screens::DOCK_PANEL.store(if kind == "app" { i as isize } else { -1 }, Relaxed);
    screens::BAR_PANEL.store(if label.starts_with("bar") { i as isize } else { -1 }, Relaxed);
    let wanted = crate::engine::TASKBAR_WANTED.load(Relaxed);
    let _ = app.emit_to(
        "panel",
        "panel",
        json!({ "kind": kind, "id": id, "taskbar": wanted, "turn": turn, "below": from == Edge::Top, "from": from, "size": size, "max": m.h() as f64 / m.scale * 0.76 }),
    );
}

/// The panel knows its size. Places it, still hidden, and returns the colors around it.
/// They keep coming for as long as it's open.
pub fn measure_panel(app: &AppHandle, turn: u32, w: f64, h: f64) -> Vec<u8> {
    let Some(hw) = layout::find(app, "panel") else { return vec![] };
    let r = {
        let st = app.state::<Shared>();
        let s = st.lock().unwrap();
        let p = &s.panel;
        let Some(m) = p.mon.clone() else { return vec![] };
        if p.turn != turn {
            return vec![];
        }
        panel_rect(&m, p.x, p.y, p.from, w, h)
    };
    let m = app.state::<Shared>().lock().unwrap().panel.mon.clone().unwrap();
    let pad = (PAD * m.scale) as i32;
    let outer = RECT { left: r.left - pad, top: r.top - pad, right: r.right + pad, bottom: r.bottom + pad };
    layout::place(hw, outer, HWND_TOPMOST);
    let first = capture::ring(&outer, &m.rect).unwrap_or_default();
    let (a, mut last) = (app.clone(), first.clone());
    let mut cost = Duration::ZERO;
    // A menu that grows is measured again. Only the newest watcher goes on.
    static WATCH: AtomicU32 = AtomicU32::new(0);
    let mine = WATCH.fetch_add(1, AcqRel) + 1;
    std::thread::spawn(move || loop {
        // Every look makes the graphics card wait. Where that's slow, look less often, so the
        // wallpaper behind doesn't stutter.
        std::thread::sleep(Duration::from_millis(200).max(cost * 5));
        if WATCH.load(Acquire) != mine || a.state::<Shared>().lock().unwrap().panel.turn != turn {
            return;
        }
        let t = Instant::now();
        let ring = capture::ring(&outer, &m.rect);
        cost = t.elapsed();
        match ring {
            Some(n) if n != last => {
                let _ = a.emit_to("panel", "ring", &n);
                last = n;
            }
            _ => {}
        }
    });
    first
}

pub fn panel_rect(m: &monitors::Mon, x: i32, y: i32, from: Edge, w: f64, h: f64) -> RECT {
    let (pw, ph) = ((w * m.scale).ceil() as i32, (h * m.scale).ceil() as i32);
    let gap = (8.0 * m.scale) as i32;
    let (left, top) = match from {
        Edge::Top => (x - pw / 2, y + gap / 2),
        Edge::Bottom => (x - pw / 2, y - ph - gap / 2),
        Edge::Left => (x + gap / 2, y - ph / 2),
        Edge::Right => (x - pw - gap / 2, y - ph / 2),
    };
    let left = left.min(m.rect.right - pw - gap).max(m.rect.left + gap);
    let top = top.min(m.rect.bottom - ph - gap).max(m.rect.top + gap);
    RECT { left, top, right: left + pw, bottom: top + ph }
}

pub fn show_panel(app: &AppHandle, turn: u32) {
    {
        let st = app.state::<Shared>();
        let mut s = st.lock().unwrap();
        if s.panel.turn != turn {
            return;
        }
        s.panel.open = true;
    }
    if let Some(h) = layout::find(app, "panel") {
        layout::show(h);
        take_front(h, "panel");
    }
}

/// Set while the panel has a Windows file window open, which takes the focus from it.
pub static HOLD: AtomicBool = AtomicBool::new(false);
pub fn unhold(app: &AppHandle) {
    let open = app.state::<Shared>().lock().unwrap().panel.open;
    if let Some(h) = layout::find(app, "panel").filter(|_| open) {
        take_front(h, "panel");
    }
    HOLD.store(false, Relaxed);
}

pub fn hide_panel(app: &AppHandle) {
    let turn = {
        let st = app.state::<Shared>();
        let mut s = st.lock().unwrap();
        if !s.panel.open {
            return;
        }
        s.panel.open = false;
        s.panel.turn += 1;
        s.panel.closed = Some((s.panel.key.clone(), Instant::now()));
        s.panel.turn
    };
    screens::DOCK_PANEL.store(-1, Relaxed);
    screens::BAR_PANEL.store(-1, Relaxed);
    crate::log!("panel", "close");
    let _ = app.emit_to("panel", "leave", ());
    let a = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(config::paced(150));
        if a.state::<Shared>().lock().unwrap().panel.turn == turn {
            let mine = ours_in_front();
            if let Some(h) = layout::find(&a, "panel") {
                layout::hide(h);
            }
            // A right-click menu over the stage gives the keyboard back to it.
            if a.state::<Shared>().lock().unwrap().stage.open {
                match layout::find(&a, "stage") {
                    Some(h) if mine => take_front(h, "stage"),
                    _ => close(&a),
                }
            }
        }
    });
}

// ---------- windows ----------

pub fn build(app: &AppHandle) {
    for label in ["panel", "stage"] {
        let w = WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
            .title("FrostyFE")
            .decorations(false)
            .shadow(false)
            .transparent(true)
            .resizable(false)
            .skip_taskbar(true)
            .always_on_top(true)
            .additional_browser_args(layout::GPU_FLAGS)
            .visible(false)
            .inner_size(380.0, 400.0)
            .build();
        let Ok(w) = w else { continue };
        if let Some(h) = layout::hwnd(&w) {
            layout::plain(h);
            if label == "stage" {
                let on = capture::live_blur(h);
                BLUR.store(on, Relaxed);
                crate::log!("stage", "live blur: {on}");
            }
        }
        let a = app.clone();
        w.on_window_event(move |e| {
            if let WindowEvent::Focused(false) = e {
                if label == "panel" {
                    if HOLD.load(Relaxed) {
                        return;
                    }
                    return hide_panel(&a);
                }
                // Clicking the bar or dock takes focus for a moment; only leave for real.
                let a = a.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(160));
                    if ours_in_front() {
                        return;
                    }
                    let who = apps::owner(unsafe { GetForegroundWindow() });
                    let (open, fresh) = {
                        let st = a.state::<Shared>();
                        let s = st.lock().unwrap();
                        (s.stage.open, s.stage.since.is_some_and(|t| t.elapsed() < Duration::from_millis(900)))
                    };
                    if !open {
                        return;
                    }
                    crate::log!("stage", "lost focus to {who}");
                    // The Windows Start menu got in as well: ours wins.
                    if fresh && windows_start(&who) {
                        if let Some(h) = layout::find(&a, "stage") {
                            return take_front(h, "stage");
                        }
                    }
                    close(&a);
                });
            }
        });
    }
}

/// Windows 11 draws a border and its own corners unless told not to.
pub fn borderless(h: HWND) {
    let (sq, none) = (DWMWCP_DONOTROUND, 0xFFFF_FFFEu32);
    unsafe {
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &sq as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &none as *const _ as *const _, 4);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stage_is_never_fullscreen() {
        let m = RECT { left: -1080, top: -200, right: 0, bottom: 1720 };
        assert_eq!(stage_rect(m), RECT { bottom: 1719, ..m });
    }
    #[test]
    fn panel_stays_on_its_monitor() {
        let m = monitors::Mon { rect: RECT { left: 1920, top: -300, right: 3000, bottom: 1620 }, scale: 1.5 };
        let r = panel_rect(&m, 2990, -216, Edge::Top, 340.0, 400.0);
        assert!(r.right <= 3000 && r.left >= 1920 && r.top >= -300);
        assert_eq!((r.right - r.left, r.bottom - r.top), (510, 600));
        let r = panel_rect(&m, 1930, 1500, Edge::Bottom, 340.0, 400.0);
        assert!(r.left >= 1920 && r.bottom <= 1500);
        let r = panel_rect(&m, 2400, -216, Edge::Top, 340.0, 1200.0); // nearly too tall
        assert!(r.bottom <= 1620);
        // Beside a bar or dock on the left or right, level with the button.
        let r = panel_rect(&m, 1990, 700, Edge::Left, 340.0, 400.0);
        assert!(r.left > 1990 && (r.top + r.bottom) / 2 == 700);
        let r = panel_rect(&m, 2930, 1600, Edge::Right, 340.0, 400.0);
        assert!(r.right < 2930 && r.bottom <= 1620);
    }
}
