//! The background loop. Sleeps until Windows says something changed.
use crate::{apps, config, layout, monitors, stage, taskbar, vitals, Shared, State};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::*};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub enum Msg {
    Dirty,
    Relayout,
}
pub static TX: OnceLock<Sender<Msg>> = OnceLock::new();
/// The last app window in front that wasn't one of ours.
pub static FRONT: AtomicIsize = AtomicIsize::new(0);
/// Set from the menu while the normal taskbar is wanted.
pub static TASKBAR_WANTED: AtomicBool = AtomicBool::new(false);
static PENDING: AtomicBool = AtomicBool::new(false);

fn poke() {
    if !PENDING.swap(true, AcqRel) {
        if let Some(t) = TX.get() {
            let _ = t.send(Msg::Dirty);
        }
    }
}

fn note_front(h: HWND) {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    if pid != 0 && pid != std::process::id() {
        FRONT.store(h.0 as isize, Relaxed);
    }
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if ev == EVENT_SYSTEM_FOREGROUND {
        note_front(h);
        poke();
        return;
    }
    if obj != OBJID_WINDOW.0 || child != 0 || h.is_invalid() {
        return;
    }
    if ev == EVENT_OBJECT_DESTROY || GetAncestor(h, GA_ROOT) == h {
        poke();
    }
}

/// Window events plus the Ctrl+Alt+Shift+F panic key, on a thread of their own so
/// they work even if the interface is stuck.
pub fn spawn_hooks(app: AppHandle) {
    std::thread::spawn(move || unsafe {
        note_front(GetForegroundWindow());
        let fl = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        for (a, b) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
            // Not "location change": that one fires for every mouse movement on the PC. The
            // main loop glances at the front window's size instead.
            (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
            (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ] {
            let _ = SetWinEventHook(a, b, None, Some(on_event), 0, 0, fl);
        }
        let _ = RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, 0x46);
        let _ = RegisterHotKey(None, 2, MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, 0x4C);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if m.message == WM_HOTKEY && m.wParam.0 == 2 {
                describe(&app);
                continue;
            }
            if m.message == WM_HOTKEY {
                crate::log!("app", "emergency exit pressed");
                crate::QUITTING.store(true, Relaxed);
                taskbar::restore();
                let a = app.clone();
                std::thread::spawn(move || crate::quit(&a));
                std::thread::sleep(Duration::from_millis(1500));
                std::process::exit(0); // the interface didn't answer
            }
            DispatchMessageW(&m);
        }
    });
}

// ---------- the Windows key ----------

static KEY_APP: OnceLock<AppHandle> = OnceLock::new();
pub static WIN_KEY: AtomicBool = AtomicBool::new(false);
static ALONE: AtomicBool = AtomicBool::new(false);
const TAG: usize = 0xF205_7F0E;

/// Cares about two things: was the Windows key pressed and let go by itself, and was it
/// Win+Shift+S. Every other key and shortcut passes straight through.
unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
    if code == HC_ACTION as i32 && k.dwExtraInfo != TAG {
        let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let win = k.vkCode == VK_LWIN.0 as u32 || k.vkCode == VK_RWIN.0 as u32;
        // Key states here are from before this event.
        let held = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) < 0;
        if win && down {
            if GetAsyncKeyState(k.vkCode as i32) >= 0 {
                let ours = WIN_KEY.load(Relaxed) && !vitals::PAUSED.load(Relaxed);
                ALONE.store(ours, Relaxed);
                if ours {
                    // An unused key tapped while Win is down makes Windows see a shortcut and
                    // leave its Start menu shut. Sent from here it would land *before* Win
                    // counts as down, so it goes a moment later, unless a shortcut is coming.
                    std::thread::spawn(|| {
                        std::thread::sleep(Duration::from_millis(25));
                        if ALONE.load(Relaxed) {
                            press(UNUSED);
                        }
                    });
                }
            }
        } else if win {
            if ALONE.swap(false, Relaxed) {
                // And once more for very quick taps: from here it lands just before the release.
                press(UNUSED);
                if let Some(a) = KEY_APP.get().cloned() {
                    std::thread::spawn(move || {
                        crate::log!("key", "Windows key tapped");
                        stage::open(&a, "start", None)
                    });
                }
            }
        } else if down {
            ALONE.store(false, Relaxed);
            let shot = k.vkCode == 0x53 && (held(VK_LWIN) || held(VK_RWIN)) && held(VK_SHIFT) && !held(VK_CONTROL) && !held(VK_MENU);
            if shot {
                if GetAsyncKeyState(0x53) >= 0 {
                    std::thread::spawn(screenshot);
                }
                return LRESULT(1); // handled, so it can't also open twice
            }
        }
    }
    CallNextHookEx(None, code, w, l)
}
/// A key that does nothing anywhere.
const UNUSED: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
pub fn press(vk: VIRTUAL_KEY) {
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                dwExtraInfo: TAG,
                ..Default::default()
            },
        },
    };
    unsafe {
        SendInput(&[key(false), key(true)], std::mem::size_of::<INPUT>() as i32);
    }
}
/// Starts Windows' own screenshot tool directly.
fn screenshot() {
    crate::log!("key", "Win+Shift+S");
    apps::launch(apps::Target::Path("ms-screenclip:".into()));
    std::thread::sleep(Duration::from_millis(1200));
    let f = unsafe { GetForegroundWindow() };
    crate::log!("key", "after Win+Shift+S, in front: {} {:?}", apps::owner(f), layout::rect_of(f));
}
pub fn spawn_win_key(app: AppHandle) {
    let _ = KEY_APP.set(app);
    std::thread::spawn(|| unsafe {
        use windows::Win32::System::Threading::*;
        // Keys wait for this thread, so it must never be the slow one.
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let ok = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0).is_ok();
        crate::log!("key", "Windows key watcher on: {ok}");
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
    });
}

// ---------- wallpaper ----------

fn wallpaper_engine() -> bool {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(s, &mut e).is_ok();
        let mut found = false;
        while ok && !found {
            let n = String::from_utf16_lossy(&e.szExeFile);
            found = matches!(n.trim_end_matches('\0').to_lowercase().as_str(), "wallpaper32.exe" | "wallpaper64.exe");
            ok = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
        found
    }
}

/// Ctrl+Alt+Shift+L: writes down exactly what's on screen, for when something looks wrong.
fn describe(app: &AppHandle) {
    crate::log!("MARK", "---- marked by you ----");
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let h = GetAncestor(WindowFromPoint(p), GA_ROOT);
        crate::log!("MARK", "mouse at {},{} over {} ({})", p.x, p.y, apps::owner(h), taskbar::class_of(h));
        let f = GetForegroundWindow();
        crate::log!("MARK", "in front: {} ({}) {:?}", apps::owner(f), taskbar::class_of(f), layout::rect_of(f));
    }
    for (l, w) in app.webview_windows() {
        if let Some(h) = layout::hwnd(&w) {
            crate::log!("MARK", "{l}: visible {} at {:?}", layout::visible(h), layout::rect_of(h));
        }
    }
    let st = app.state::<Shared>();
    match st.try_lock() {
        Ok(s) => crate::log!("MARK", "stage {:?} | panel {:?} | paused {} | wallpaper {}", s.stage, s.panel, vitals::PAUSED.load(Relaxed), s.wallpaper),
        Err(_) => crate::log!("MARK", "state is locked right now"),
    };
}

/// Notices when the interface thread stops answering.
fn heartbeat(app: &AppHandle, sent: &mut Option<Instant>, warned: &mut bool) {
    static SEEN: AtomicBool = AtomicBool::new(true);
    if SEEN.swap(false, AcqRel) {
        if *warned {
            crate::log!("WARN", "interface is answering again after {:?}", sent.map(|t| t.elapsed()));
        }
        *warned = false;
        *sent = Some(Instant::now());
        let _ = app.run_on_main_thread(|| SEEN.store(true, Release));
    } else if !*warned && sent.is_some_and(|t| t.elapsed() > Duration::from_secs(2)) {
        *warned = true;
        crate::log!("WARN", "interface thread has not answered for 2 seconds");
    }
}

pub fn run(app: AppHandle, rx: Receiver<Msg>, with_tray: bool) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let shared = app.state::<Shared>();
    let mut layout = layout::Layout::default();
    let mut stamp = config::stamp(&shared.lock().unwrap().config.theme);
    let mut mons = monitors::all();
    let mut blob: Vec<u8> = vec![];
    let mut pins: Vec<apps::Pin> = vec![];
    let mut cache = HashMap::new();
    let mut order = vec![];
    let mut names: HashMap<String, String> = HashMap::new();
    let mut hidden: Vec<(bool, bool)> = vec![];
    let mut ticks = 0u32;
    let (mut beat, mut warned, mut seen_front) = (None, false, 0isize);
    let mut stray = 0;
    let mut covered: HashMap<usize, isize> = HashMap::new();
    let (mut shape, mut quiet, mut told) = ((0isize, RECT::default()), false, Instant::now());

    // Only take the taskbar away once there's something to use instead.
    layout.apply(&app, &mons);
    if !layout.ready() {
        crate::fail("FrostyFE couldn't open its windows, so nothing was changed.\n\nThis usually means Microsoft Edge WebView2 is missing.");
        return crate::quit(&app);
    }
    taskbar::hide();
    // Everything that depends on the windows being there.
    crate::screens::spawn_dock(app.clone());
    crate::screens::spawn_glass(app.clone());
    vitals::spawn(app.clone());
    crate::desktop::spawn(app.clone());
    spawn_win_key(app.clone());
    if with_tray {
        crate::tray::spawn(Some(app.clone()));
    }
    crate::search::refresh(&shared.lock().unwrap().config.clone());
    // Explorer hands the taskbar's space back a moment later, so settle once more.
    let mut settle = Some(Instant::now() + Duration::from_millis(1500));
    let mut last_tick = Instant::now() - Duration::from_secs(5);
    poke();

    loop {
        // While you're in a fullscreen game there's almost nothing to keep up with.
        let playing = vitals::PAUSED.load(Relaxed);
        let mut news = true;
        match rx.recv_timeout(Duration::from_millis(if playing { 1000 } else { 250 })) {
            Ok(Msg::Dirty) => {
                std::thread::sleep(Duration::from_millis(if playing { 400 } else { 120 }));
                PENDING.store(false, Release);
            }
            Ok(Msg::Relayout) => settle = Some(Instant::now() + Duration::from_millis(500)),
            Err(RecvTimeoutError::Timeout) => news = false,
            Err(RecvTimeoutError::Disconnected) => return,
        }
        unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }

        let f = FRONT.load(Relaxed);
        let now_shape = (f, layout::rect_of(HWND(f as *mut _)));
        news |= std::mem::replace(&mut shape, now_shape) != now_shape;

        if last_tick.elapsed() >= Duration::from_millis(if playing { 2900 } else { 900 }) {
            news = true;
            last_tick = Instant::now();
            if crate::QUITTING.load(Relaxed) {
                return;
            }
            heartbeat(&app, &mut beat, &mut warned);
            stray = stage::sweep(&app, stray);
            layout::check_bars(&app, &mut covered);
            if !TASKBAR_WANTED.load(Relaxed) {
                taskbar::rehide();
            }
            // Wallpaper Engine draws on the desktop, so let the desktop show through.
            let mode = shared.lock().unwrap().config.wallpaper.clone();
            let see = match mode.as_str() {
                "always" => true,
                "never" => false,
                _ if ticks % 5 == 0 => wallpaper_engine(),
                _ => shared.lock().unwrap().wallpaper,
            };
            ticks += 1;
            taskbar::set_desktop_icons(!see);
            let was = std::mem::replace(&mut shared.lock().unwrap().wallpaper, see);
            if was != see {
                crate::log!("wallpaper", "showing the desktop wallpaper: {see}");
                let _ = app.emit("wallpaper", see);
            }
            let now = config::stamp(&shared.lock().unwrap().config.theme);
            if now != stamp {
                let was = shared.lock().unwrap().config.clone();
                reload(&app, &shared);
                let now = shared.lock().unwrap().config.clone();
                stamp = config::stamp(&now.theme);
                if (was.bar, was.dock) != (now.bar, now.dock) {
                    layout.apply(&app, &mons);
                }
                crate::desktop::refresh(&app);
            }
            let cur = monitors::all();
            if !cur.is_empty() && cur != mons {
                mons = cur;
                hidden.clear();
                layout.apply(&app, &mons);
                crate::desktop::refresh(&app);
                settle = Some(Instant::now() + Duration::from_millis(1500));
            } else {
                layout.repair(&app, &mons);
            }
            let b = apps::favorites_blob();
            if b != blob || pins.is_empty() {
                pins = apps::load_pins(&b);
                crate::log!("dock", "{} pinned apps", pins.len());
                blob = b;
            }
        }
        if settle.is_some_and(|t| Instant::now() >= t) {
            settle = None;
            news = true;
            layout.apply(&app, &mons);
        }
        if !news {
            continue;
        }

        let wins = apps::open_windows(&mut cache);
        let front = FRONT.load(Relaxed);
        let (mut items, idents) = apps::build_items(&pins, &wins, &mut order, front);
        let title = wins.iter().find(|w| w.hwnd == front && !w.minimized).map(|w| w.title.clone()).unwrap_or_default();
        if front != seen_front {
            seen_front = front;
            if let Some(w) = wins.iter().find(|w| w.hwnd == front) {
                crate::log!("front", "{} {:?}", w.ident.exe.rsplit('\\').next().unwrap_or(""), w.rect);
            }
        }
        shared.lock().unwrap().open_exes = wins.iter().map(|w| w.ident.exe.clone()).collect();

        // Work out names, launch targets and icons for anything new.
        for it in &mut items {
            let known = shared.lock().unwrap().targets.contains_key(&it.id);
            if !known {
                let (target, name) = match pins.iter().find(|p| p.id == it.id) {
                    Some(p) => (Some(apps::Target::Pidl(p.pidl.clone())), None),
                    None => idents.get(&it.id).map(apps::target_for).unwrap_or((None, None)),
                };
                if let Some(n) = name {
                    names.insert(it.id.clone(), n);
                }
                let icon = target.as_ref().and_then(|t| apps::icon_png(t, 96)).unwrap_or_default();
                let mut s = shared.lock().unwrap();
                s.icons.insert(it.id.clone(), icon);
                s.targets.insert(it.id.clone(), target);
            }
            if let Some(n) = names.get(&it.id) {
                it.name = n.clone();
            }
        }
        // Some apps rename their window constantly. Real changes go out at once, new titles
        // every couple of seconds.
        let changed = {
            let mut s = shared.lock().unwrap();
            let same = s.items.len() == items.len() && s.items.iter().zip(&items).all(|(a, b)| a.same_but_titles(b));
            let c = !same || ((s.items != items || s.title != title) && told.elapsed() > Duration::from_secs(2));
            if c {
                s.items = items;
                s.title = title;
            }
            c
        };
        if changed {
            told = Instant::now();
            let (view, titled) = {
                let s = shared.lock().unwrap();
                let b = &s.config.bar;
                (s.clone_view(), [&b.left, &b.center, &b.right].iter().any(|z| z.iter().any(|m| m == "title")))
            };
            layout::tell(&app, if titled { &["dock", "panel", "stage", "bar"] } else { &["dock", "panel", "stage"] }, "apps", view);
        }

        // Step aside for fullscreen games and video, one monitor at a time.
        let on: Vec<Option<&apps::Win>> = mons.iter().map(|m| apps::fullscreen_on(&wins, &m.rect)).collect();
        let full: Vec<(bool, bool)> = on.iter().map(|w| (w.is_some(), w.is_some_and(crate::cleanup::is_game))).collect();
        if full != hidden {
            layout.set_full(&full);
            hidden = full.clone();
        }
        // Two levels. A fullscreen app you're actually in stops everything. A fullscreen game
        // on any monitor, even while you're in another window, stops all animation. A video on
        // another monitor does neither.
        let game = wins.iter().any(|w| w.hwnd == front && mons.iter().any(|m| apps::covers(w, &m.rect)));
        if vitals::PAUSED.swap(game, Relaxed) != game {
            crate::log!("front", "fullscreen app in use: {game}");
        }
        let still = game || full.iter().any(|f| f.1);
        if still != quiet {
            quiet = still;
            vitals::QUIET.store(still, Relaxed);
            crate::log!("front", "animations paused for a game: {still}");
            let _ = app.emit("paused", still);
        }
    }
}

fn reload(app: &AppHandle, shared: &tauri::State<Shared>) {
    match config::load() {
        Ok((c, t)) => {
            let mut s = shared.lock().unwrap();
            WIN_KEY.store(c.win_key, Relaxed);
            s.config = c;
            s.theme = t;
            s.error.clear();
        }
        // Keep the last good settings and say what's wrong.
        Err(e) => {
            crate::log!("WARN", "settings not used: {e}");
            shared.lock().unwrap().error = e
        }
    }
    let _ = app.emit("config", shared.lock().unwrap().look());
}

impl State {
    pub fn clone_view(&self) -> serde_json::Value {
        serde_json::json!({ "items": self.items, "title": self.title })
    }
    pub fn look(&self) -> serde_json::Value {
        let mut theme = self.theme.clone();
        if let Some(a) = &self.config.accent {
            theme["accent"] = a.clone().into();
        }
        serde_json::json!({ "config": self.config, "theme": theme, "error": self.error, "blur": stage::BLUR.load(Relaxed), "wallpaper": self.wallpaper })
    }
}
