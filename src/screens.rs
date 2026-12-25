//! What each monitor's bar and dock are doing right now. Shared by the threads that
//! place windows, watch the mouse and sample the wallpaper.
use crate::{capture, config, config::Edge, monitors::Mon, QUITTING};
use std::sync::atomic::{AtomicIsize, Ordering::*};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, PartialEq, Debug)]
pub enum Dock {
    Hidden,
    Shown,
    /// Mouse has left; goes at this time.
    Leaving(Instant),
    /// Playing its exit; the window is put away at this time.
    Exiting(Instant),
}
#[derive(Clone)]
pub struct Screen {
    pub mon: Mon,
    pub bar: RECT,
    pub dock_hwnd: isize,
    /// Width the icons asked for, in unscaled pixels.
    pub dock_w: f64,
    pub dock: Dock,
    /// A fullscreen app is in front here, and whether it's a game.
    pub full: bool,
    pub game: bool,
    pub bar_hwnd: isize,
    pub bar_state: Dock,
    /// Left and right of each glass box, in unscaled pixels from the bar's left.
    pub bar_boxes: Vec<(f64, f64)>,
    /// When the mouse came to rest on the bar's edge.
    pub bar_rest: Option<Instant>,
    pub home_hwnd: isize,
    /// Everything clickable on the desktop: left, top, width, height in unscaled pixels.
    pub tiles: Vec<[f64; 4]>,
    /// The desktop is letting the mouse through to the wallpaper.
    pub clear: bool,
}
pub static SCREENS: Mutex<Vec<Screen>> = Mutex::new(vec![]);
/// Monitor whose dock has a window list open, or -1.
/// Monitor whose bar has a menu open, or -1.
pub static BAR_PANEL: AtomicIsize = AtomicIsize::new(-1);
pub static DOCK_PANEL: AtomicIsize = AtomicIsize::new(-1);

pub fn at_cursor() -> usize {
    let p = cursor();
    let s = SCREENS.lock().unwrap();
    s.iter().position(|s| inside(&s.mon.rect, p)).unwrap_or(0)
}
pub fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    p
}
pub fn inside(r: &RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

pub fn dock_rect(s: &Screen, c: &config::Config) -> RECT {
    let m = &s.mon;
    let w = ((s.dock_w * m.scale).ceil() as i32).clamp(1, m.w());
    let h = (c.dock.strip() * m.scale).round() as i32;
    let left = m.rect.left + (m.w() - w) / 2;
    let top = match c.dock.edge {
        Edge::Bottom => m.rect.bottom - h,
        // Sharing the top with the bar: hang just below it.
        Edge::Top if c.bar.edge == Edge::Top => s.bar.bottom,
        Edge::Top => m.rect.top,
    };
    RECT { left, top, right: left + w, bottom: top + h }
}
pub fn place_dock(s: &Screen, c: &config::Config) {
    let r = dock_rect(s, c);
    let h = HWND(s.dock_hwnd as *mut _);
    for _ in 0..2 {
        unsafe {
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        }
    }
}

/// Is the mouse pushed right up against the dock's edge of this monitor?
pub fn at_edge(m: &RECT, edge: Edge, p: POINT) -> bool {
    inside(m, p)
        && match edge {
            Edge::Bottom => p.y >= m.bottom - 2,
            Edge::Top => p.y <= m.top + 1,
        }
}

/// One step of the dock's behavior. `None` means nothing changes.
pub fn step(d: &Dock, edge: bool, over: bool, busy: bool, hide_ms: u64, now: Instant) -> Option<Dock> {
    let keep = edge || over || busy;
    match d {
        Dock::Hidden | Dock::Exiting(_) if edge => Some(Dock::Shown),
        Dock::Exiting(t) if now >= *t => Some(Dock::Hidden),
        Dock::Shown if !keep => Some(Dock::Leaving(now + Duration::from_millis(hide_ms))),
        Dock::Leaving(_) if keep => Some(Dock::Shown),
        Dock::Leaving(t) if now >= *t => Some(Dock::Exiting(now + Duration::from_millis(230))),
        _ => None,
    }
}

/// Is the mouse on one of the bar's boxes? The gaps between them don't count, so the bar
/// gets out of the way as soon as you aim for something behind it.
pub fn on_bar(s: &Screen, p: POINT) -> bool {
    let x = (p.x - s.bar.left) as f64 / s.mon.scale;
    inside(&s.bar, p) && (s.bar_boxes.is_empty() || s.bar_boxes.iter().any(|(a, b)| x >= a - 8.0 && x <= b + 8.0))
}

/// Is the mouse on a tile, or anything else on Frosty's desktop?
pub fn on_tile(s: &Screen, p: POINT) -> bool {
    let (x, y) = ((p.x - s.mon.rect.left) as f64 / s.mon.scale, (p.y - s.mon.rect.top) as f64 / s.mon.scale);
    inside(&s.mon.rect, p) && s.tiles.iter().any(|[l, t, w, h]| x >= l - 6.0 && x <= l + w + 6.0 && y >= t - 6.0 && y <= t + h + 6.0)
}

/// Shows or hides the window behind a change of state, and tells its page.
fn turn(app: &AppHandle, label: &str, event: &str, h: isize, from: &Dock, to: &Dock) {
    let h = HWND(h as *mut _);
    let say = |v: bool| drop(app.emit_to(label, event, v));
    unsafe {
        match (from, to) {
            (Dock::Hidden | Dock::Exiting(_), Dock::Shown) => {
                let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
                let _ = ShowWindowAsync(h, SW_SHOWNOACTIVATE);
                say(true);
            }
            (_, Dock::Exiting(_)) => say(false),
            (_, Dock::Hidden) => {
                say(false);
                let _ = ShowWindowAsync(h, SW_HIDE);
            }
            _ => {}
        }
    }
}

/// Watches for the mouse reaching the screen edges.
pub fn spawn_dock(app: AppHandle) {
    std::thread::spawn(move || {
        let mut awake = false;
        let mut cfg = app.state::<crate::Shared>().lock().unwrap().config.clone();
        let mut read = Instant::now();
        let (mut live, mut bare, mut left, mut right) = (false, false, false, None::<isize>);
        while !QUITTING.load(Relaxed) {
            let playing = crate::vitals::PAUSED.load(Relaxed);
            std::thread::sleep(Duration::from_millis(if awake { 16 } else if playing && !bare { 120 } else { 33 }));
            if read.elapsed() > Duration::from_millis(500) {
                read = Instant::now();
                let st = app.state::<crate::Shared>();
                let s = st.lock().unwrap();
                cfg = s.config.clone();
                live = s.wallpaper && cfg.wallpaper_clicks;
            }
            let p = cursor();
            // Don't jump out while something is being dragged.
            let held = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0;
            let now = Instant::now();
            awake = false;
            let mut list = SCREENS.lock().unwrap();
            let mut flips = vec![];
            for (i, s) in list.iter_mut().enumerate() {
                // Empty desktop belongs to the wallpaper, tiles to Frosty. Never changes under
                // a held button, so drags of either kind finish where they started.
                let clear = live && !on_tile(s, p) && right != Some(s.home_hwnd);
                if clear != s.clear && (!held || right.is_some()) {
                    s.clear = clear;
                    flips.push((s.home_hwnd, clear));
                }
                let always = !cfg.dock.auto_hide;
                let next = if s.full {
                    (s.dock != Dock::Hidden).then_some(Dock::Hidden)
                } else {
                    let r = dock_rect(s, &cfg);
                    let edge = always || (at_edge(&s.mon.rect, cfg.dock.edge, p) && !(held && s.dock == Dock::Hidden));
                    step(&s.dock, edge, inside(&r, p), DOCK_PANEL.load(Relaxed) == i as isize, cfg.dock.hide_ms, now)
                };
                if let Some(n) = next {
                    if n == Dock::Shown && matches!(s.dock, Dock::Hidden | Dock::Exiting(_)) {
                        place_dock(s, &cfg);
                    }
                    turn(&app, &format!("dock-{i}"), "dock", s.dock_hwnd, &s.dock, &n);
                    s.dock = n;
                }

                // The bar works the same way, with a short rest on the edge first so that
                // brushing past it does nothing. Games never get it; other fullscreen apps do.
                let fixed = !cfg.bar.auto_hide;
                let up = s.bar_state == Dock::Shown;
                let next = if s.game || (fixed && s.full) {
                    (s.bar_state != Dock::Hidden).then_some(Dock::Hidden)
                } else {
                    let touch = at_edge(&s.mon.rect, cfg.bar.edge, p) && (up || !held);
                    s.bar_rest = if touch { s.bar_rest.or(Some(now)) } else { None };
                    let rested = s.bar_rest.is_some_and(|t| up || now - t >= Duration::from_millis(cfg.bar.show_ms));
                    // Holding the button keeps it: that's a slider being dragged.
                    let busy = BAR_PANEL.load(Relaxed) == i as isize || (up && held);
                    step(&s.bar_state, fixed || rested, on_bar(s, p), busy, cfg.bar.hide_ms, now)
                };
                if let Some(n) = next {
                    if n == Dock::Shown && matches!(s.bar_state, Dock::Hidden | Dock::Exiting(_)) {
                        // Its glass, from what's really there, before it covers it.
                        if let Some(px) = capture::grab(&s.bar, 48, 2) {
                            let _ = app.emit_to(format!("bar-{i}").as_str(), "under", capture::bmp_url(&px, 48, 2));
                        }
                    }
                    turn(&app, &format!("bar-{i}"), "bar", s.bar_hwnd, &s.bar_state, &n);
                    s.bar_state = n;
                }
                awake |= s.bar_rest.is_some() || (s.bar_state != Dock::Hidden && !fixed);
                awake |= s.dock != Dock::Hidden && !always;
            }
            let home = list.iter().position(|s| (s.clear || right == Some(s.home_hwnd)) && inside(&s.mon.rect, p)).map(|i| (i, list[i].home_hwnd));
            drop(list);
            for (h, on) in flips {
                crate::layout::click_through(HWND(h as *mut _), on);
            }
            // Out there the wallpaper gets the mouse, but the right button still opens Frosty's
            // menu: as it goes down, Frosty's desktop steps back in, so the release lands on it.
            let down = unsafe { GetAsyncKeyState(VK_RBUTTON.0 as i32) } < 0;
            bare = home.is_some() && (right.is_some() || crate::engine::on_desktop(p));
            match (right, home) {
                (None, Some((_, h))) if bare && down => {
                    crate::layout::click_through(HWND(h as *mut _), false);
                    right = Some(h);
                }
                (Some(_), at) if !down => {
                    right = None;
                    if let Some((i, _)) = at {
                        crate::stage::desk_menu(&app, &format!("home-{i}"));
                    }
                }
                _ => {}
            }
            if bare && held && !left {
                crate::layout::tell(&app, &["home"], "unpick", ());
            }
            left = held;
            awake |= bare;
        }
    });
}

/// The bar is a clear strip with glass boxes on it, and web pages can't blur what's
/// behind their window. But the thin lines above and below the boxes are uncovered
/// wallpaper, so those are sampled and blended to make the boxes' frosted backing.
pub fn spawn_glass(app: AppHandle) {
    const N: i32 = 48;
    std::thread::spawn(move || {
        let mut last: Vec<Vec<u8>> = vec![];
        let mut calm = 0u32;
        let (mut looks, mut spent) = (0u32, Duration::ZERO);
        let mut cost = Duration::ZERO;
        while !QUITTING.load(Relaxed) {
            // Reading the screen makes the graphics card stop and wait, so do it sparingly: the
            // colors under heavy blur drift slowly anyway.
            std::thread::sleep(Duration::from_millis(if calm > 4 { 2500 } else { 700 }).max(cost * 15));
            let list: Vec<(RECT, f64, bool)> = SCREENS.lock().unwrap().iter().map(|s| (s.bar, s.mon.scale, s.bar_state != Dock::Shown)).collect();
            last.resize(list.len(), vec![]);
            let (mut moved, mut looked) = (false, false);
            if crate::vitals::PAUSED.load(Relaxed) || crate::vitals::QUIET.load(Relaxed) {
                calm = 99;
                continue; // a game is on screen
            }
            let t = Instant::now();
            for (i, (r, k, away)) in list.iter().enumerate() {
                if *away {
                    continue; // nothing to paint, so nothing to read
                }
                looked = true;
                let line = (2.0 * k).round().max(1.0) as i32;
                let a = RECT { bottom: r.top + line, ..*r };
                let b = RECT { top: r.bottom - line, ..*r };
                let (Some(a), Some(b)) = (capture::grab(&a, N, 1), capture::grab(&b, N, 1)) else { continue };
                let px: Vec<u8> = a.into_iter().chain(b).collect();
                let diff = px.iter().zip(&last[i]).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(255);
                if diff > 4 || last[i].is_empty() {
                    moved = true;
                    let _ = app.emit_to(format!("bar-{i}").as_str(), "under", capture::bmp_url(&px, N, 2));
                    last[i] = px;
                }
            }
            if !looked {
                calm = 0; // the next one shown gets a prompt look
                continue;
            }
            calm = if moved { 0 } else { calm + 1 };
            looks += 1;
            cost = t.elapsed();
            spent += cost;
            if looks == 20 || looks == 2000 {
                crate::log!("speed", "reading the wallpaper takes {:?} each time", spent / looks);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bar_lets_go_between_boxes() {
        let m = Mon { rect: RECT { left: 0, top: 0, right: 3440, bottom: 1440 }, scale: 1.25 };
        let s = Screen {
            bar: RECT { left: 0, top: 0, right: 3440, bottom: 70 }, mon: m, dock_hwnd: 0, dock_w: 0.0, dock: Dock::Hidden, full: false, game: false,
            bar_hwnd: 0, bar_state: Dock::Shown, bar_boxes: vec![(12.0, 190.0), (1100.0, 1650.0)], bar_rest: None,
            home_hwnd: 0, tiles: vec![[24.0, 80.0, 120.0, 130.0]], clear: false,
        };
        let at = |x, y| on_bar(&s, POINT { x, y });
        assert!(at(100, 30) && at(1500, 60)); // on boxes, in real pixels
        assert!(!at(600, 30)); // a browser tab behind the gap
        assert!(!at(100, 71)); // below the bar
        // Tiles are Frosty's; the space around them is the wallpaper's.
        let tile = |x, y| on_tile(&s, POINT { x, y });
        assert!(tile(100, 200) && tile(180, 262)); // in real pixels
        assert!(!tile(195, 200) && !tile(100, 280) && !tile(-20, 200));
    }
    #[test]
    fn dock_gesture() {
        let m = RECT { left: -1080, top: -200, right: 0, bottom: 1720 }; // rotated, left of main
        let at = |x, y| at_edge(&m, Edge::Bottom, POINT { x, y });
        assert!(at(-500, 1719) && at(-1, 1718));
        assert!(!at(-500, 1700) && !at(5, 1719));
        let t = Instant::now();
        let ms = Duration::from_millis;
        let mut d = Dock::Hidden;
        let mut go = |e, o, b, at: Instant| {
            if let Some(n) = step(&d, e, o, b, 180, at) {
                d = n;
            }
            d.clone()
        };
        assert_eq!(go(false, true, false, t), Dock::Hidden); // hovering near isn't enough
        assert_eq!(go(true, false, false, t), Dock::Shown);
        assert_eq!(go(true, false, false, t + ms(900)), Dock::Shown); // resting at the edge: no flicker
        assert_eq!(go(false, true, false, t + ms(950)), Dock::Shown);
        assert!(matches!(go(false, false, false, t + ms(1000)), Dock::Leaving(_)));
        assert_eq!(go(false, true, false, t + ms(1050)), Dock::Shown); // came back in time
        go(false, false, false, t + ms(1100));
        assert!(matches!(go(false, false, false, t + ms(1290)), Dock::Exiting(_)));
        assert_eq!(go(false, false, false, t + ms(1600)), Dock::Hidden);
        go(true, false, false, t + ms(1700));
        assert_eq!(go(false, false, true, t + ms(1800)), Dock::Shown); // window list open
    }
}
