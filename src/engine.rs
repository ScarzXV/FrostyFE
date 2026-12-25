//! The background loop. Sleeps until Windows says something changed.
use crate::{apps, config, layout, monitors, stage, taskbar, vitals, Shared, State};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::*};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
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
        HOOK_THREAD.store(windows::Win32::System::Threading::GetCurrentThreadId(), Relaxed);
        let mut mouse: Option<HHOOK> = None;
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if m.message == WATCH_MOUSE && m.hwnd.is_invalid() {
                if let Some(h) = mouse.take() {
                    let _ = UnhookWindowsHookEx(h);
                }
                if m.wParam.0 == 1 {
                    mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0).ok();
                }
                continue;
            }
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

// ---------- the mouse on bare desktop ----------

static HOOK_THREAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const WATCH_MOUSE: u32 = WM_APP + 1;
/// A right-click that began on the desktop hasn't ended yet.
pub static RIGHT_DOWN: AtomicBool = AtomicBool::new(false);

pub fn watch_mouse(on: bool) {
    unsafe {
        let _ = PostThreadMessageW(HOOK_THREAD.load(Relaxed), WATCH_MOUSE, WPARAM(on as usize), LPARAM(0));
    }
}
/// Is Windows' own desktop what the mouse would hit here?
pub fn on_desktop(p: POINT) -> bool {
    let h = unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) };
    matches!(taskbar::class_of(h).as_str(), "Progman" | "WorkerW")
}
/// The wallpaper gets everything except the right button, which opens Frosty's menu instead
/// of the Windows one.
unsafe extern "system" fn on_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let m = w.0 as u32;
    if code == HC_ACTION as i32 && matches!(m, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_RBUTTONUP) {
        let p = (*(l.0 as *const MSLLHOOKSTRUCT)).pt;
        match m {
            WM_RBUTTONUP if RIGHT_DOWN.swap(false, Relaxed) => {
                if let Some(a) = KEY_APP.get().cloned() {
                    std::thread::spawn(move || stage::open_panel(&a, &format!("home-{}", crate::screens::at_cursor()), "desk", Some("frosty:".into()), 0.0));
                }
                return LRESULT(1);
            }
            WM_RBUTTONDOWN if on_desktop(p) => {
                RIGHT_DOWN.store(true, Relaxed);
                return LRESULT(1);
            }
            WM_LBUTTONDOWN if on_desktop(p) => {
                if let Some(a) = KEY_APP.get().cloned() {
                    std::thread::spawn(move || layout::tell(&a, &["home"], "unpick", ()));
                }
            }
            _ => {}
        }
    }
    CallNextHookEx(None, code, w, l)
}

// ---------- the Windows key ----------

static KEY_APP: OnceLock<AppHandle> = OnceLock::new();
pub static WIN_KEY: AtomicBool = AtomicBool::new(false);
static ALONE: AtomicBool = AtomicBool::new(false);
pub const TAG: usize = 0xF205_7F0E;

/// A Windows key that's being held back from Windows.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Held {
    vk: u32,
    /// Last heard from. Windows repeats a held key, so silence means its release was missed
    /// (the lock screen or an admin window took the keyboard).
    seen: Instant,
    alone: bool,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Pass,
    Swallow,
    /// The Windows key by itself: open Start.
    Tap,
    /// Another key joined in: hand Windows both, in order.
    Replay(u32),
    Shot,
    Lock,
}
const SILENT: Duration = Duration::from_millis(1200);

/// Decides what happens to one real key press. Windows never gets to see the Windows key on
/// its own, so its Start menu and search have nothing to open on.
fn decide(st: &mut Option<Held>, vk: u32, down: bool, ours: bool, shift: bool, ctrl_alt: bool, now: Instant) -> Act {
    let win = vk == VK_LWIN.0 as u32 || vk == VK_RWIN.0 as u32;
    if st.is_some_and(|h| now.duration_since(h.seen) > SILENT && !(win && !down)) {
        *st = None;
    }
    match (*st, win, down) {
        (None, true, true) if ours => {
            *st = Some(Held { vk, seen: now, alone: true });
            Act::Swallow
        }
        (Some(h), true, true) => {
            *st = Some(Held { seen: now, ..h });
            Act::Swallow
        }
        (Some(h), true, false) => {
            *st = None;
            if h.alone { Act::Tap } else { Act::Swallow }
        }
        (Some(h), false, true) => {
            if vk == 0x53 && shift && !ctrl_alt {
                *st = Some(Held { alone: false, seen: now, ..h });
                return Act::Shot;
            }
            *st = None;
            // Windows ignores Win+L unless it comes from the keyboard itself.
            if vk == 0x4C && !shift && !ctrl_alt { Act::Lock } else { Act::Replay(h.vk) }
        }
        _ => Act::Pass,
    }
}

/// Cares about the Windows key and Win+Shift+S. Everything else passes straight through.
unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    static HELD: Mutex<Option<Held>> = Mutex::new(None);
    let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
    if code != HC_ACTION as i32 || k.dwExtraInfo == TAG {
        return CallNextHookEx(None, code, w, l);
    }
    let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
    let ours = WIN_KEY.load(Relaxed) && !vitals::PAUSED.load(Relaxed);
    // Key states here are from before this event.
    let held = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) < 0;
    let ctrl_alt = held(VK_CONTROL) || held(VK_MENU);
    if k.flags.contains(LLKHF_INJECTED) {
        from_software(k.vkCode, down, ours);
        return CallNextHookEx(None, code, w, l);
    }
    let act = match HELD.try_lock() {
        Ok(mut st) => decide(&mut st, k.vkCode, down, ours, held(VK_SHIFT), ctrl_alt, Instant::now()),
        Err(_) => Act::Pass,
    };
    match act {
        Act::Pass => {
            // Win went through earlier, as part of a shortcut or with the setting off.
            if down && k.vkCode == 0x53 && (held(VK_LWIN) || held(VK_RWIN)) && held(VK_SHIFT) && !ctrl_alt {
                if GetAsyncKeyState(0x53) >= 0 {
                    std::thread::spawn(screenshot);
                }
                return LRESULT(1); // handled, so it can't also open twice
            }
            return CallNextHookEx(None, code, w, l);
        }
        Act::Swallow => {}
        Act::Tap => tapped(),
        Act::Shot => drop(std::thread::spawn(screenshot)),
        Act::Lock => drop(std::thread::spawn(|| unsafe { windows::Win32::System::Shutdown::LockWorkStation() })),
        Act::Replay(win) => {
            let mut f = KEYEVENTF_EXTENDEDKEY;
            if !k.flags.contains(LLKHF_EXTENDED) {
                f = KEYBD_EVENT_FLAGS(0);
            }
            let keys = [input(VIRTUAL_KEY(win as u16), 0, KEYEVENTF_EXTENDEDKEY), input(VIRTUAL_KEY(k.vkCode as u16), k.scanCode as u16, f)];
            SendInput(&keys, std::mem::size_of::<INPUT>() as i32);
        }
    }
    LRESULT(1)
}
fn tapped() {
    if let Some(a) = KEY_APP.get().cloned() {
        std::thread::spawn(move || {
            crate::log!("key", "Windows key tapped");
            stage::open(&a, "start", None)
        });
    }
}
/// A Windows key sent by another program arrives with its whole shortcut already lined up, so
/// it can't be held back. An unused key tapped along with it keeps the Windows Start menu shut.
fn from_software(vk: u32, down: bool, ours: bool) {
    let win = vk == VK_LWIN.0 as u32 || vk == VK_RWIN.0 as u32;
    if win && down {
        ALONE.store(ours, Relaxed);
    } else if win && ALONE.swap(false, Relaxed) {
        press(UNUSED);
        tapped();
    } else if down {
        ALONE.store(false, Relaxed);
    }
}
fn input(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, dwExtraInfo: TAG, ..Default::default() } },
    }
}
/// A key that does nothing anywhere.
const UNUSED: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
pub fn press(vk: VIRTUAL_KEY) {
    unsafe {
        SendInput(&[input(vk, 0, KEYBD_EVENT_FLAGS(0)), input(vk, 0, KEYEVENTF_KEYUP)], std::mem::size_of::<INPUT>() as i32);
    }
}
/// Starts Windows' own screenshot tool directly.
fn screenshot() {
    // Holding S down repeats it.
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    if LAST.lock().unwrap().replace(Instant::now()).is_some_and(|t| t.elapsed() < Duration::from_millis(700)) {
        return;
    }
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
    wallpaper_pid().is_some()
}
fn wallpaper_pid() -> Option<u32> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(s, &mut e).is_ok();
        let mut found = None;
        while ok && found.is_none() {
            let n = String::from_utf16_lossy(&e.szExeFile);
            let n = n.split('\0').next().unwrap_or("").to_lowercase();
            found = matches!(n.as_str(), "wallpaper32.exe" | "wallpaper64.exe").then_some(e.th32ProcessID);
            ok = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
        found
    }
}

/// Wallpaper Engine can be set to pause itself for all sorts of reasons. Noting which makes
/// "my wallpaper froze" possible to answer from the log.
fn note_wallpaper_settings() {
    let file = wallpaper_pid().and_then(apps::exe_path).and_then(|p| Some(std::path::Path::new(&p).parent()?.join("config.json")));
    let Some(v) = file.and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()) else { return };
    let mut out = vec![];
    pause_settings(&v, "", &mut out);
    out.truncate(24);
    crate::log!("wallpaper", "Wallpaper Engine's pause settings: {}", if out.is_empty() { "none found".into() } else { out.join(", ") });
}
fn pause_settings(v: &serde_json::Value, name: &str, out: &mut Vec<String>) {
    let n = name.to_lowercase();
    match v {
        serde_json::Value::Object(o) => o.iter().for_each(|(k, v)| pause_settings(v, k, out)),
        serde_json::Value::Array(_) | serde_json::Value::Null => {}
        v if ["fullscreen", "maximi", "focus", "pause", "playback"].iter().any(|w| n.contains(w)) => {
            let t = v.to_string();
            if t.len() < 40 {
                out.push(format!("{name}={t}"));
            }
        }
        _ => {}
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
                layout.apply(&app, &mons);
                if see {
                    std::thread::spawn(note_wallpaper_settings);
                }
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

#[cfg(test)]
mod key_tests {
    use super::*;
    const WIN: u32 = 0x5B;
    fn run(keys: &[(u32, bool, u64)], shift: bool, ours: bool) -> Vec<Act> {
        let (mut st, t0) = (None, Instant::now());
        keys.iter().map(|&(k, d, ms)| decide(&mut st, k, d, ours, shift, false, t0 + Duration::from_millis(ms))).collect()
    }
    #[test]
    fn windows_key() {
        use Act::*;
        // By itself, quick or held for seconds: Windows sees nothing.
        assert_eq!(run(&[(WIN, true, 0), (WIN, false, 5)], false, true), [Swallow, Tap]);
        assert_eq!(run(&[(WIN, true, 0), (WIN, true, 1000), (WIN, true, 2000), (WIN, false, 2030)], false, true), [Swallow, Swallow, Swallow, Tap]);
        // Win+D, D again, let go: no Start afterwards.
        assert_eq!(run(&[(WIN, true, 0), (0x44, true, 50), (0x44, false, 90), (0x44, true, 120), (WIN, false, 200)], false, true), [Swallow, Replay(WIN), Pass, Pass, Pass]);
        assert_eq!(run(&[(0x5C, true, 0), (0x45, true, 50)], false, true), [Swallow, Replay(0x5C)]);
        assert_eq!(run(&[(WIN, true, 0), (0x53, true, 50), (0x53, false, 80), (WIN, false, 90)], true, true), [Swallow, Shot, Pass, Swallow]);
        assert_eq!(run(&[(WIN, true, 0), (0x4C, true, 50), (0x41, true, 3000)], false, true), [Swallow, Lock, Pass]);
        // Its release was never seen: typing afterwards is just typing.
        assert_eq!(run(&[(WIN, true, 0), (0x41, true, 5000), (0x42, true, 5100)], false, true), [Swallow, Pass, Pass]);
        // Turned off in the settings.
        assert_eq!(run(&[(WIN, true, 0), (0x44, true, 50), (WIN, false, 90)], false, false), [Pass, Pass, Pass]);
    }
}
#[cfg(test)]
mod wallpaper_tests {
    #[test]
    fn settings_found() {
        let v = serde_json::json!({ "me": { "general": { "user": { "fullscreenmode": "pause", "maximizedmode": 0, "fps": 60 } }, "wallpaperconfig": { "a": "C:/private.mp4" }, "rules": [{ "focused": "x" }] } });
        let mut o = vec![];
        super::pause_settings(&v, "", &mut o);
        o.sort();
        assert_eq!(o, ["fullscreenmode=\"pause\"", "maximizedmode=0"]);
    }
}
