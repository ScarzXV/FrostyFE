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
    /// Start and end of each glass box along the bar, in unscaled pixels.
    pub bar_boxes: Vec<(f64, f64)>,
    /// When the mouse came to rest on the bar's edge.
    pub bar_rest: Option<Instant>,
    /// The same for the dock, where its edge leads on to another monitor.
    pub dock_rest: Option<Instant>,
    pub home_hwnd: isize,
    /// Everything clickable on the desktop: left, top, width, height in unscaled pixels.
    pub tiles: Vec<[f64; 4]>,
    /// The desktop is letting the mouse through to the wallpaper.
    pub clear: bool,
}
pub static SCREENS: Mutex<Vec<Screen>> = Mutex::new(vec![]);
/// Monitor whose bar has a menu open, or -1.
pub static BAR_PANEL: AtomicIsize = AtomicIsize::new(-1);
/// Monitor whose dock has a window list open, or -1.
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

/// The part of a rectangle along one of its edges, `px` thick.
pub fn slice(r: &RECT, e: Edge, px: i32) -> RECT {
    match e {
        Edge::Top => RECT { bottom: r.top + px, ..*r },
        Edge::Bottom => RECT { top: r.bottom - px, ..*r },
        Edge::Left => RECT { right: r.left + px, ..*r },
        Edge::Right => RECT { left: r.right - px, ..*r },
    }
}
/// The monitor without the bar's strip, if the dock shares its edge.
fn beside_bar(s: &Screen, c: &config::Config) -> RECT {
    let (m, b) = (s.mon.rect, &s.bar);
    if c.bar.edge != c.dock.edge {
        return m;
    }
    match c.bar.edge {
        Edge::Top => RECT { top: b.bottom, ..m },
        Edge::Bottom => RECT { bottom: b.top, ..m },
        Edge::Left => RECT { left: b.right, ..m },
        Edge::Right => RECT { right: b.left, ..m },
    }
}
/// The dock's window: along its edge, in the middle, just inside the bar if they share it.
pub fn dock_rect(s: &Screen, c: &config::Config) -> RECT {
    let room = beside_bar(s, c);
    let r = slice(&room, c.dock.edge, (c.dock.window() * s.mon.scale).round() as i32);
    let want = (s.dock_w * s.mon.scale).ceil() as i32;
    if c.dock.edge.side() {
        let h = want.clamp(1, s.mon.h());
        let top = s.mon.rect.top + (s.mon.h() - h) / 2;
        RECT { top, bottom: top + h, ..r }
    } else {
        let w = want.clamp(1, s.mon.w());
        let left = s.mon.rect.left + (s.mon.w() - w) / 2;
        RECT { left, right: left + w, ..r }
    }
}
/// Where the mouse keeps the dock out: its icons, and everything from them to the edge.
fn dock_zone(s: &Screen, c: &config::Config) -> RECT {
    let (r, m) = (dock_rect(s, c), s.mon.rect);
    let px = (c.dock.strip() * s.mon.scale).round() as i32;
    let z = slice(&beside_bar(s, c), c.dock.edge, px);
    match c.dock.edge {
        Edge::Top => RECT { top: m.top, bottom: z.bottom, ..r },
        Edge::Bottom => RECT { top: z.top, bottom: m.bottom, ..r },
        Edge::Left => RECT { left: m.left, right: z.right, ..r },
        Edge::Right => RECT { left: z.left, right: m.right, ..r },
    }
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

/// Is the mouse pushed right up against this edge of the monitor?
pub fn at_edge(m: &RECT, edge: Edge, p: POINT, reach: i32) -> bool {
    inside(m, p) && inside(&slice(m, edge, reach), p)
}
/// How close to the edge counts. The mouse stops at the outside of your desk, but between two
/// monitors it sails straight on, so there it only has to come near.
fn reach(all: &[RECT], m: &RECT, edge: Edge, scale: f64) -> i32 {
    let next = all.iter().any(|o| match edge {
        Edge::Top => o.bottom == m.top && o.left < m.right && o.right > m.left,
        Edge::Bottom => o.top == m.bottom && o.left < m.right && o.right > m.left,
        Edge::Left => o.right == m.left && o.top < m.bottom && o.bottom > m.top,
        Edge::Right => o.left == m.right && o.top < m.bottom && o.bottom > m.top,
    });
    if next { (8.0 * scale) as i32 } else { 2 }
}

/// One step of the dock's behavior. `None` means nothing changes.
pub fn step(d: &Dock, edge: bool, over: bool, busy: bool, hide_ms: u64, now: Instant) -> Option<Dock> {
    let keep = edge || over || busy;
    match d {
        Dock::Hidden | Dock::Exiting(_) if edge => Some(Dock::Shown),
        Dock::Exiting(t) if now >= *t => Some(Dock::Hidden),
        Dock::Shown if !keep => Some(Dock::Leaving(now + Duration::from_millis(hide_ms))),
        Dock::Leaving(_) if keep => Some(Dock::Shown),
        Dock::Leaving(t) if now >= *t => Some(Dock::Exiting(now + config::paced(200) + Duration::from_millis(30))),
        _ => None,
    }
}

/// Is the mouse on one of the bar's boxes? The gaps between them don't count, so the bar
/// gets out of the way as soon as you aim for something behind it.
pub fn on_bar(s: &Screen, p: POINT) -> bool {
    let b = &s.bar;
    let side = b.bottom - b.top > b.right - b.left;
    let x = if side { p.y - b.top } else { p.x - b.left } as f64 / s.mon.scale;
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
            let rects: Vec<RECT> = list.iter().map(|s| s.mon.rect).collect();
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
                    let near = reach(&rects, &s.mon.rect, cfg.dock.edge, s.mon.scale);
                    let away = matches!(s.dock, Dock::Hidden | Dock::Exiting(_));
                    let touch = at_edge(&s.mon.rect, cfg.dock.edge, p, near) && !(held && s.dock == Dock::Hidden);
                    s.dock_rest = if touch { s.dock_rest.or(Some(now)) } else { None };
                    // On the way to the next monitor, passing by isn't asking for it.
                    let edge = always || s.dock_rest.is_some_and(|t| !away || near <= 2 || now - t >= Duration::from_millis(110));
                    step(&s.dock, edge, inside(&dock_zone(s, &cfg), p), DOCK_PANEL.load(Relaxed) == i as isize, cfg.dock.hide_ms, now)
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
                    let touch = at_edge(&s.mon.rect, cfg.bar.edge, p, reach(&rects, &s.mon.rect, cfg.bar.edge, s.mon.scale)) && (up || !held);
                    s.bar_rest = if touch { s.bar_rest.or(Some(now)) } else { None };
                    let rested = s.bar_rest.is_some_and(|t| up || now - t >= Duration::from_millis(cfg.bar.show_ms));
                    // Holding the button keeps it: that's a slider being dragged.
                    let busy = BAR_PANEL.load(Relaxed) == i as isize || (up && held);
                    step(&s.bar_state, fixed || rested, on_bar(s, p), busy, cfg.bar.hide_ms, now)
                };
                if let Some(n) = next {
                    if n == Dock::Shown && matches!(s.bar_state, Dock::Hidden | Dock::Exiting(_)) {
                        // Its glass, from what's really there, before it covers it.
                        let (w, h) = if cfg.bar.edge.side() { (2, 48) } else { (48, 2) };
                        if let Some(px) = capture::grab(&s.bar, w, h) {
                            let _ = app.emit_to(format!("bar-{i}").as_str(), "under", capture::bmp_url(&px, w, h));
                        }
                    }
                    turn(&app, &format!("bar-{i}"), "bar", s.bar_hwnd, &s.bar_state, &n);
                    s.bar_state = n;
                }
                awake |= s.dock_rest.is_some() || s.bar_rest.is_some() || (s.bar_state != Dock::Hidden && !fixed);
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
                let side = r.bottom - r.top > r.right - r.left;
                let (e, f) = if side { (Edge::Left, Edge::Right) } else { (Edge::Top, Edge::Bottom) };
                let (w, h) = if side { (1, N) } else { (N, 1) };
                let (Some(a), Some(b)) = (capture::grab(&slice(r, e, line), w, h), capture::grab(&slice(r, f, line), w, h)) else { continue };
                let px: Vec<u8> = if side {
                    a.chunks(4).zip(b.chunks(4)).flat_map(|(a, b)| a.iter().chain(b).copied()).collect()
                } else {
                    a.into_iter().chain(b).collect()
                };
                let diff = px.iter().zip(&last[i]).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(255);
                if diff > 4 || last[i].is_empty() {
                    moved = true;
                    let _ = app.emit_to(format!("bar-{i}").as_str(), "under", if side { capture::bmp_url(&px, 2, N) } else { capture::bmp_url(&px, N, 2) });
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
            bar_hwnd: 0, bar_state: Dock::Shown, bar_boxes: vec![(12.0, 190.0), (1100.0, 1650.0)], bar_rest: None, dock_rest: None,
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
    fn any_side() {
        let rects = [RECT { left: -1080, top: -114, right: 0, bottom: 1806 }, RECT { left: 0, top: 0, right: 3440, bottom: 1440 }];
        // The side between two monitors only has to be neared; the outside is a hard stop.
        assert_eq!((reach(&rects, &rects[1], Edge::Left, 1.25), reach(&rects, &rects[1], Edge::Right, 1.25), reach(&rects, &rects[1], Edge::Top, 1.25)), (10, 2, 2));
        let mut c = config::Config::default();
        let mut s = Screen {
            mon: Mon { rect: rects[1], scale: 1.25 }, bar: RECT::default(), dock_hwnd: 0, dock_w: 600.0, dock: Dock::Hidden, full: false, game: false,
            bar_hwnd: 0, bar_state: Dock::Hidden, bar_boxes: vec![(10.0, 60.0)], bar_rest: None, dock_rest: None, home_hwnd: 0, tiles: vec![], clear: false,
        };
        for bar in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            for dock in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
                (c.bar.edge, c.dock.edge) = (bar, dock);
                s.bar = slice(&s.mon.rect, bar, 70);
                let (d, z, m) = (dock_rect(&s, &c), dock_zone(&s, &c), s.mon.rect);
                assert!(d.left >= m.left && d.right <= m.right && d.top >= m.top && d.bottom <= m.bottom, "{bar:?} {dock:?}");
                let long = if dock.side() { d.bottom - d.top } else { d.right - d.left };
                assert_eq!(long, 750);
                if bar == dock {
                    let (a, b) = (d, s.bar);
                    assert!(a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top, "{bar:?} covers the bar");
                }
                // From the very edge to the icons, the mouse never falls off the dock.
                let mid = POINT { x: (d.left + d.right) / 2, y: (d.top + d.bottom) / 2 };
                let p = match dock { Edge::Top => POINT { y: 0, ..mid }, Edge::Bottom => POINT { y: 1439, ..mid }, Edge::Left => POINT { x: 0, ..mid }, Edge::Right => POINT { x: 3439, ..mid } };
                assert!(inside(&z, p) && at_edge(&m, dock, p, 2));
            }
        }
        s.bar = slice(&s.mon.rect, Edge::Left, 70);
        assert!(on_bar(&s, POINT { x: 30, y: 40 }) && !on_bar(&s, POINT { x: 30, y: 400 }));
    }
    #[test]
    fn dock_gesture() {
        let m = RECT { left: -1080, top: -200, right: 0, bottom: 1720 }; // rotated, left of main
        let at = |x, y| at_edge(&m, Edge::Bottom, POINT { x, y }, 2);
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
