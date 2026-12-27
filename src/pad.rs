//! Controllers. PlayStation pads are read directly, over USB or Bluetooth, which is what makes
//! the light bar, touchpad, battery, rumble and PS button work. Xbox pads go through Windows,
//! including the Xbox button. Anything else is read by the page itself.
//!
//! While a game is in front Frosty lets go of them completely.
use crate::{games, layout, monitors, screens, stage, vitals, Shared};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use windows::core::{s, w, PCSTR};
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::XboxController::*;
use windows::Win32::UI::Input::*;

// ---------- one way to describe any pad ----------

pub const A: u32 = 1;
pub const B: u32 = 1 << 1;
pub const X: u32 = 1 << 2;
pub const Y: u32 = 1 << 3;
pub const L1: u32 = 1 << 4;
pub const R1: u32 = 1 << 5;
pub const VIEW: u32 = 1 << 6;
pub const MENU: u32 = 1 << 7;
pub const L3: u32 = 1 << 8;
pub const R3: u32 = 1 << 9;
pub const HOME: u32 = 1 << 10;
pub const TOUCH: u32 = 1 << 11;
const UP: u32 = 1 << 12;
const DOWN: u32 = 1 << 13;
const LEFT: u32 = 1 << 14;
const RIGHT: u32 = 1 << 15;
const L2: u32 = 1 << 16;
const R2: u32 = 1 << 17;
const NAMES: &[(u32, &str)] = &[
    (UP, "up"), (DOWN, "down"), (LEFT, "left"), (RIGHT, "right"), (A, "a"), (B, "b"), (X, "x"), (Y, "y"), (L1, "l1"), (R1, "r1"), (L2, "l2"), (R2, "r2"), (VIEW, "view"), (MENU, "menu"), (L3, "l3"), (R3, "r3"),
];

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Pose {
    pub held: u32,
    /// Left and right stick, -1 to 1, down and right positive.
    pub stick: [f32; 4],
    /// A finger on the touchpad, in its own dots.
    pub finger: Option<(i32, i32)>,
    pub battery: Option<(u8, bool)>,
}
fn axis(v: u8) -> f32 {
    ((v as f32 - 127.5) / 127.5).clamp(-1.0, 1.0)
}
/// Which PlayStation pad, from its maker and model numbers.
fn sony(vid: u32, pid: u32) -> Option<&'static str> {
    match (vid, pid) {
        (0x054C, 0x05C4 | 0x09CC | 0x0BA0) => Some("ps4"),
        (0x054C, 0x0CE6 | 0x0DF2) => Some("ps5"),
        _ => None,
    }
}
fn ps_buttons(b: &[u8]) -> u32 {
    let mut h = match b[0] & 15 { 0 => UP, 1 => UP | RIGHT, 2 => RIGHT, 3 => RIGHT | DOWN, 4 => DOWN, 5 => DOWN | LEFT, 6 => LEFT, 7 => LEFT | UP, _ => 0 };
    for (bit, k) in [(4, X), (5, A), (6, B), (7, Y)] {
        h |= if b[0] >> bit & 1 == 1 { k } else { 0 };
    }
    for (bit, k) in [(0, L1), (1, R1), (2, L2), (3, R2), (4, VIEW), (5, MENU), (6, L3), (7, R3)] {
        h |= if b[1] >> bit & 1 == 1 { k } else { 0 };
    }
    h | if b[2] & 1 == 1 { HOME } else { 0 } | if b[2] & 2 == 2 { TOUCH } else { 0 }
}
fn finger(t: &[u8]) -> Option<(i32, i32)> {
    (t[0] & 0x80 == 0).then(|| (t[1] as i32 | (t[2] as i32 & 15) << 8, t[2] as i32 >> 4 | (t[3] as i32) << 4))
}
/// Reads one report. `wired` tells USB's layout from Bluetooth's.
pub fn read_ps(kind: &str, wired: bool, r: &[u8]) -> Option<Pose> {
    let sticks = |c: &[u8]| [axis(c[0]), axis(c[1]), axis(c[2]), axis(c[3])];
    if kind == "ps4" {
        let c = match (r.first()?, wired) {
            (1, true) => r.get(1..44)?,
            (0x11, _) => r.get(3..46)?,
            // The short form Bluetooth starts out with: buttons and sticks only.
            (1, false) => return r.get(1..10).map(|c| Pose { held: ps_buttons(&c[4..]), stick: sticks(c), ..Default::default() }),
            _ => return None,
        };
        let (n, cable) = (c[29] & 15, c[29] & 16 != 0);
        let pct = if cable { if n < 11 { n * 10 } else { 100 } } else { (n * 10 + 5).min(100) };
        return Some(Pose { held: ps_buttons(&c[4..]), stick: sticks(c), finger: (c[32] > 0).then(|| finger(&c[34..])).flatten(), battery: Some((pct.min(100), cable && n < 11)) });
    }
    let c = match (r.first()?, wired) {
        (1, true) => r.get(1..64)?,
        (0x31, _) => r.get(2..65)?,
        (1, false) => return r.get(1..10).map(|c| Pose { held: ps_buttons(&c[4..]), stick: sticks(c), ..Default::default() }),
        _ => return None,
    };
    let s = c[52];
    Some(Pose { held: ps_buttons(&c[7..]), stick: sticks(c), finger: finger(&c[32..]), battery: Some((((s & 15) * 10 + 5).min(100), s >> 4 == 1)) })
}
fn crc(b: &[u8]) -> u32 {
    let mut c = !0u32;
    for x in [0xA2].iter().chain(b) {
        c ^= *x as u32;
        for _ in 0..8 {
            c = if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}
/// The message that sets the light bar and rumble. `big` is the slow heavy motor.
pub fn write_ps(kind: &str, wired: bool, rgb: [u8; 3], big: u8, small: u8, turn: u8) -> Vec<u8> {
    let mut common = vec![0u8; if kind == "ps4" { 10 } else { 47 }];
    if kind == "ps4" {
        common[0] = 3;
        (common[3], common[4]) = (small, big);
        common[5..8].copy_from_slice(&rgb);
    } else {
        (common[0], common[1]) = (3, 4);
        (common[2], common[3]) = (small, big);
        (common[38], common[41]) = (2, 2); // ends its own start-up glow
        common[44..47].copy_from_slice(&rgb);
    }
    let mut r = match (kind, wired) {
        ("ps4", true) => vec![5],
        ("ps4", _) => vec![0x11, 0xC4, 0],
        (_, true) => vec![2],
        _ => vec![0x31, turn << 4, 0x10],
    };
    r.extend(common);
    if wired {
        r.resize(if kind == "ps4" { 32 } else { 63 }, 0);
    } else {
        r.resize(74, 0);
        let c = crc(&r);
        r.extend(c.to_le_bytes());
    }
    r
}

// ---------- PlayStation pads ----------

struct Pad {
    kind: &'static str,
    wired: AtomicBool,
    pose: Mutex<Pose>,
    /// Taps between two looks still count.
    pressed: AtomicU32,
    stop: AtomicBool,
    gone: AtomicBool,
    /// 0xRRGGBB, and the rumble still to play.
    light: AtomicU32,
    buzz: Mutex<Option<(u8, u8, Instant)>>,
}
struct Handle(HANDLE);
unsafe impl Send for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
/// Every PlayStation pad connected, by its address in Windows.
fn sony_paths() -> Vec<(String, &'static str)> {
    let mut out = vec![];
    unsafe {
        let size = std::mem::size_of::<RAWINPUTDEVICELIST>() as u32;
        let mut n = 0;
        GetRawInputDeviceList(None, &mut n, size);
        let mut l = vec![RAWINPUTDEVICELIST::default(); n as usize + 4];
        n = l.len() as u32;
        let got = GetRawInputDeviceList(Some(l.as_mut_ptr()), &mut n, size);
        if got == u32::MAX {
            return out;
        }
        for d in l.iter().take(got as usize).filter(|d| d.dwType == RIM_TYPEHID) {
            let mut i = RID_DEVICE_INFO { cbSize: std::mem::size_of::<RID_DEVICE_INFO>() as u32, ..Default::default() };
            let mut z = i.cbSize;
            if GetRawInputDeviceInfoW(Some(d.hDevice), RIDI_DEVICEINFO, Some(&mut i as *mut _ as *mut _), &mut z) as i32 <= 0 {
                continue;
            }
            let h = i.Anonymous.hid;
            let Some(kind) = sony(h.dwVendorId, h.dwProductId).filter(|_| h.usUsagePage == 1 && matches!(h.usUsage, 4 | 5)) else { continue };
            let mut b = [0u16; 512];
            let mut z = b.len() as u32;
            if GetRawInputDeviceInfoW(Some(d.hDevice), RIDI_DEVICENAME, Some(b.as_mut_ptr() as *mut _), &mut z) as i32 > 0 {
                out.push((String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]), kind));
            }
        }
    }
    out
}
fn open_ps(path: &str, kind: &'static str) -> Option<Arc<Pad>> {
    let name = windows::core::HSTRING::from(path);
    let (h, len_in, len_out);
    unsafe {
        h = Handle(CreateFileW(&name, (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None).ok()?);
        let mut p = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(h.0, &mut p) {
            return None;
        }
        let mut caps = HIDP_CAPS::default();
        let ok = HidP_GetCaps(p, &mut caps) == HIDP_STATUS_SUCCESS;
        let _ = HidD_FreePreparsedData(p);
        if !ok {
            return None;
        }
        (len_in, len_out) = (caps.InputReportByteLength as usize, caps.OutputReportByteLength as usize);
    }
    let wired = len_in == 64;
    if !wired {
        // Asking for this makes a Bluetooth pad send everything, not just buttons and sticks.
        let mut b = vec![0u8; 64.max(len_in)];
        b[0] = if kind == "ps4" { 2 } else { 5 };
        unsafe {
            let _ = HidD_GetFeature(h.0, b.as_mut_ptr() as *mut _, if kind == "ps4" { 37 } else { 41 });
        }
    }
    let pad = Arc::new(Pad { kind, wired: wired.into(), pose: Default::default(), pressed: AtomicU32::new(0), stop: false.into(), gone: false.into(), light: AtomicU32::new(0x1c2840), buzz: Mutex::new(None) });
    let p = pad.clone();
    std::thread::spawn(move || {
        listen(&h, &p, len_in, len_out);
        p.gone.store(true, Release);
    });
    Some(pad)
}
fn listen(h: &Handle, p: &Pad, len_in: usize, len_out: usize) {
    unsafe {
        let (Ok(er), Ok(ew)) = (CreateEventW(None, true, false, None), CreateEventW(None, true, false, None)) else { return };
        let (er, ew) = (Handle(er), Handle(ew));
        let wired = p.wired.load(Relaxed);
        let (mut buf, mut sent, mut turn, mut was, mut missed) = (vec![0u8; len_in.max(80)], None, 0u8, 0u32, 0);
        while !p.stop.load(Acquire) {
            let mut o = OVERLAPPED { hEvent: er.0, ..Default::default() };
            let mut n = 0;
            if let Err(e) = ReadFile(h.0, Some(&mut buf[..len_in]), None, Some(&mut o)) {
                if e.code() != ERROR_IO_PENDING.to_hresult() {
                    return;
                }
            }
            if WaitForSingleObject(er.0, 300) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(h.0, Some(&o));
                let _ = GetOverlappedResult(h.0, &o, &mut n, true);
            } else if GetOverlappedResult(h.0, &o, &mut n, true).is_err() {
                missed += 1;
                if missed > 3 {
                    return; // unplugged or switched off
                }
                continue;
            } else if let Some(pose) = read_ps(p.kind, wired, &buf[..n as usize]) {
                missed = 0;
                p.pressed.fetch_or(pose.held & !was, AcqRel);
                was = pose.held;
                let mut s = p.pose.lock().unwrap();
                let battery = pose.battery.or(s.battery);
                *s = Pose { battery, ..pose };
            }
            // Only speaks up when something should change.
            let c = p.light.load(Relaxed);
            let (big, small) = {
                let mut b = p.buzz.lock().unwrap();
                if b.is_some_and(|b| Instant::now() > b.2) {
                    *b = None;
                }
                b.map(|b| (b.0, b.1)).unwrap_or_default()
            };
            if sent != Some((c, big, small)) {
                sent = Some((c, big, small));
                turn = (turn + 1) & 15;
                let mut m = write_ps(p.kind, wired, [(c >> 16) as u8, (c >> 8) as u8, c as u8], big, small, turn);
                m.resize(m.len().max(len_out), 0);
                let mut o = OVERLAPPED { hEvent: ew.0, ..Default::default() };
                let mut n = 0;
                if WriteFile(h.0, Some(&m), None, Some(&mut o)).is_ok() || GetLastError() == ERROR_IO_PENDING {
                    if WaitForSingleObject(ew.0, 200) != WAIT_OBJECT_0 {
                        let _ = CancelIoEx(h.0, Some(&o));
                    }
                    let _ = GetOverlappedResult(h.0, &o, &mut n, true);
                }
            }
        }
        // Let go quietly: no rumble left on.
        let c = p.light.load(Relaxed);
        let mut m = write_ps(p.kind, wired, [(c >> 16) as u8, (c >> 8) as u8, c as u8], 0, 0, (turn + 1) & 15);
        m.resize(m.len().max(len_out), 0);
        let mut o = OVERLAPPED { hEvent: ew.0, ..Default::default() };
        let mut n = 0;
        if WriteFile(h.0, Some(&m), None, Some(&mut o)).is_ok() || GetLastError() == ERROR_IO_PENDING {
            if WaitForSingleObject(ew.0, 200) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(h.0, Some(&o));
            }
            let _ = GetOverlappedResult(h.0, &o, &mut n, true);
        }
    }
}

// ---------- Xbox pads ----------

/// What XInputGetState gives, plus a little room the Xbox button version writes to.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Roomy {
    s: XINPUT_STATE,
    _pad: u32,
}
type GetState = unsafe extern "system" fn(u32, *mut Roomy) -> u32;
/// Windows' own reader of the Xbox button. It has a number instead of a name.
fn reader() -> Option<GetState> {
    unsafe {
        let m = LoadLibraryExW(w!("xinput1_4.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let f = GetProcAddress(m, PCSTR(100 as *const u8)).or_else(|| GetProcAddress(m, s!("XInputGetState")))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, GetState>(f))
    }
}
fn read_xbox(g: &XINPUT_GAMEPAD) -> Pose {
    let b = g.wButtons.0;
    let mut held = 0;
    for (bit, k) in [(0, UP), (1, DOWN), (2, LEFT), (3, RIGHT), (4, MENU), (5, VIEW), (6, L3), (7, R3), (8, L1), (9, R1), (10, HOME), (12, A), (13, B), (14, X), (15, Y)] {
        held |= if b >> bit & 1 == 1 { k } else { 0 };
    }
    held |= if g.bLeftTrigger > 60 { L2 } else { 0 } | if g.bRightTrigger > 60 { R2 } else { 0 };
    let f = |v: i16| (v as f32 / 32767.0).clamp(-1.0, 1.0);
    Pose { held, stick: [f(g.sThumbLX), -f(g.sThumbLY), f(g.sThumbRX), -f(g.sThumbRY)], ..Default::default() }
}

// ---------- what Frosty does with them ----------

static LIGHT: Mutex<Option<u32>> = Mutex::new(None);
static BUZZ: Mutex<Option<(u8, u8, u64)>> = Mutex::new(None);
static LIST: Mutex<Vec<Value>> = Mutex::new(vec![]);
pub fn list() -> Value {
    json!(*LIST.lock().unwrap())
}
/// The page picked a color to go with what's on screen.
pub fn light(hex: &str) {
    *LIGHT.lock().unwrap() = hex.strip_prefix('#').and_then(|h| u32::from_str_radix(h, 16).ok());
}
pub fn buzz(strong: bool) {
    *BUZZ.lock().unwrap() = Some(if strong { (90, 120, 140) } else { (0, 70, 35) });
}
/// A light bar shows pale colors as white, so they're made deeper, and dimmed for a dark room.
fn deepen(c: u32) -> u32 {
    let p = [(c >> 16 & 255) as f32, (c >> 8 & 255) as f32, (c & 255) as f32];
    let (hi, lo) = (p[0].max(p[1]).max(p[2]).max(1.0), p[0].min(p[1]).min(p[2]));
    let q = p.map(|v| if hi - lo < 12.0 { v } else { (v - lo * 0.85) / (hi - lo * 0.85) * hi });
    let b = q.map(|v| (v * 0.55).clamp(0.0, 255.0) as u32);
    b[0] << 16 | b[1] << 8 | b[2]
}

/// Holding a direction repeats it, faster the longer it's held.
#[derive(Default)]
struct Repeat {
    held: u32,
    next: Option<Instant>,
    n: u32,
}
impl Repeat {
    fn step(&mut self, dirs: u32, now: Instant) -> Option<u32> {
        // One at a time; a new one wins.
        let fresh = dirs & !self.held;
        let one = |d: u32| d & d.wrapping_neg();
        let was = self.held;
        self.held = dirs;
        if fresh != 0 {
            (self.next, self.n) = (Some(now + Duration::from_millis(360)), 0);
            return Some(one(fresh));
        }
        if dirs == 0 || dirs != was {
            if dirs == 0 {
                self.next = None;
            }
            return None;
        }
        if self.next.is_some_and(|t| now >= t) {
            self.n += 1;
            self.next = Some(now + Duration::from_millis(if self.n < 6 { 120 } else { 65 }));
            return Some(one(dirs));
        }
        None
    }
}
/// The left stick as a direction. It has to come well back before it counts as let go.
fn lean(s: &[f32; 4], was: u32) -> u32 {
    let (x, y) = (s[0], s[1]);
    let need = |d: u32| if was & d != 0 { 0.38 } else { 0.62 };
    if x.abs() > y.abs() {
        if x > need(RIGHT) { RIGHT } else if x < -need(LEFT) { LEFT } else { 0 }
    } else if y > need(DOWN) { DOWN } else if y < -need(UP) { UP } else { 0 }
}
fn mouse(dx: i32, dy: i32, flags: MOUSE_EVENT_FLAGS) {
    let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, dwFlags: flags, ..Default::default() } } };
    unsafe {
        SendInput(&[i], std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn spawn(app: AppHandle) {
    std::thread::spawn(move || {
        let get = reader();
        crate::log!("pad", "Xbox pads can be read: {}", get.is_some());
        let mut ps: HashMap<String, Arc<Pad>> = HashMap::new();
        let mut xbox = [(false, Instant::now()); 4];
        let mut before: HashMap<String, u32> = HashMap::new();
        let mut around = Instant::now() - Duration::from_secs(9);
        let (mut rep, mut dir, mut trail): (Repeat, u32, Option<(i32, i32)>) = Default::default();
        let (mut shown, mut away, mut rest) = (String::new(), false, (0.0f32, 0.0f32));
        let mut home_at = Instant::now() - Duration::from_secs(5);
        loop {
            if crate::QUITTING.load(Relaxed) {
                ps.values().for_each(|p| p.stop.store(true, Release));
                return;
            }
            let (cfg, accent, stage_open, panel_open) = {
                let st = app.state::<Shared>();
                let s = st.lock().unwrap();
                (s.config.pad.clone(), s.config.accent.clone().or_else(|| s.theme["accent"].as_str().map(String::from)), s.stage.open, s.panel.is_open())
            };
            // A game has them now.
            let busy = !cfg.on || vitals::PAUSED.load(Relaxed) || (around.elapsed() > Duration::from_millis(900) && !stage_open && games::play::in_front());
            if busy {
                if !away {
                    away = true;
                    crate::log!("pad", "letting go of controllers");
                    ps.drain().for_each(|(_, p)| p.stop.store(true, Release));
                    before.clear();
                }
                around = Instant::now() - Duration::from_millis(1000);
                std::thread::sleep(Duration::from_millis(700));
                continue;
            }
            away = false;
            if around.elapsed() > Duration::from_millis(if ps.is_empty() { 2500 } else { 4000 }) {
                around = Instant::now();
                ps.retain(|_, p| !p.gone.load(Acquire));
                for (path, kind) in sony_paths() {
                    if !ps.contains_key(&path) {
                        if let Some(p) = open_ps(&path, kind) {
                            crate::log!("pad", "{kind} controller, {}", if p.wired.load(Relaxed) { "USB" } else { "Bluetooth" });
                            ps.insert(path, p);
                        }
                    }
                }
            }
            // Gather everyone.
            let mut poses: Vec<(String, Pose, u32)> = ps.iter().filter(|(_, p)| !p.gone.load(Acquire)).map(|(k, p)| (k.clone(), *p.pose.lock().unwrap(), p.pressed.swap(0, AcqRel))).collect();
            let mut found = vec![];
            for (i, x) in xbox.iter_mut().enumerate() {
                // Asking an empty slot is slow, so only now and then.
                if !x.0 && x.1.elapsed() < Duration::from_secs(3) {
                    continue;
                }
                let mut s = Roomy::default();
                let on = get.is_some_and(|g| unsafe { g(i as u32, &mut s) } == 0);
                if on != x.0 {
                    crate::log!("pad", "Xbox controller {} {}", i + 1, if on { "on" } else { "off" });
                }
                *x = (on, Instant::now());
                if on {
                    let p = read_xbox(&s.s.Gamepad);
                    let k = format!("xbox{i}");
                    let was = before.get(&k).copied().unwrap_or(p.held);
                    poses.push((k, p, p.held & !was));
                    found.push(i as u32);
                }
            }
            // Tell the pages who's here, and how full their batteries are.
            let mut l: Vec<Value> = ps.values().filter(|p| !p.gone.load(Acquire)).map(|p| { let b = p.pose.lock().unwrap().battery; json!({ "kind": p.kind, "wired": p.wired.load(Relaxed), "battery": b.map(|b| b.0), "charging": b.is_some_and(|b| b.1) }) }).collect();
            l.extend(found.iter().map(|_| json!({ "kind": "xbox", "wired": false, "battery": null, "charging": false })));
            let now_l = json!(l).to_string();
            if now_l != shown {
                shown = now_l;
                *LIST.lock().unwrap() = l.clone();
                let _ = app.emit("pads", l);
            }

            // Light and rumble.
            let color = if cfg.light == "off" { 0 } else {
                let page = LIGHT.lock().unwrap().filter(|_| stage_open && cfg.light == "shelf");
                deepen(page.or_else(|| accent.as_deref().and_then(|a| u32::from_str_radix(a.trim_start_matches('#'), 16).ok())).unwrap_or(0x7cb8ff))
            };
            ps.values().for_each(|p| p.light.store(color, Relaxed));
            if let Some((big, small, ms)) = BUZZ.lock().unwrap().take().filter(|_| cfg.rumble) {
                ps.values().for_each(|p| *p.buzz.lock().unwrap() = Some((big, small, Instant::now() + Duration::from_millis(ms))));
                let v = found.clone();
                std::thread::spawn(move || {
                    let set = |a: u16, b: u16| v.iter().for_each(|i| unsafe { let _ = XInputSetState(*i, &XINPUT_VIBRATION { wLeftMotorSpeed: a, wRightMotorSpeed: b }); });
                    set(big as u16 * 257, small as u16 * 257);
                    std::thread::sleep(Duration::from_millis(ms));
                    set(0, 0);
                });
            }

            // What was pressed since the last look.
            let (mut pressed, mut held, mut stick, mut touch, mut let_go) = (0, 0, [0f32; 4], None, 0);
            for (k, p, new) in &poses {
                pressed |= new;
                held |= p.held;
                let_go |= before.insert(k.clone(), p.held).unwrap_or(0) & !p.held;
                for i in 0..4 {
                    if p.stick[i].abs() > stick[i].abs() {
                        stick[i] = p.stick[i];
                    }
                }
                touch = touch.or(p.finger);
            }
            let open = stage_open || panel_open;
            if pressed & HOME != 0 && cfg.home && home_at.elapsed() > Duration::from_millis(500) {
                home_at = Instant::now();
                crate::log!("pad", "home button");
                let mon = if stage_open { None } else { Some(main_screen()) };
                let a = app.clone();
                std::thread::spawn(move || {
                    if panel_open {
                        stage::hide_panel(&a);
                    }
                    stage::open(&a, "games", mon.or_else(|| Some(stage::on(&a))))
                });
            }
            if open {
                let to = if panel_open { "panel" } else { "stage" };
                let send = |b: &str, again: bool| { let _ = app.emit_to(to, "pad", json!({ "b": b, "again": again })); };
                if !poses.is_empty() {
                    dir = lean(&stick, dir);
                    let dirs = (held | pressed) & (UP | DOWN | LEFT | RIGHT) | dir;
                    let first = dirs & !rep.held != 0;
                    if let Some(d) = rep.step(dirs, Instant::now()) {
                        send(NAMES.iter().find(|n| n.0 == d).map(|n| n.1).unwrap_or(""), !first);
                    }
                    for (bit, name) in &NAMES[4..] {
                        if pressed & bit != 0 {
                            // ✕ and ○ the other way round, for those who like it that way.
                            let n = match *name { "a" if cfg.swap => "b", "b" if cfg.swap => "a", n => n };
                            send(n, false);
                        }
                    }
                    let (sx, sy) = (stick[2], stick[3]);
                    let k = |v: f32| if v.abs() < 0.18 { 0.0 } else { (v.abs() - 0.18).powf(1.6) * v.signum() };
                    rest = (rest.0 + k(sx) * 26.0, rest.1 + k(sy) * 26.0);
                    if rest.0.abs() >= 1.0 || rest.1.abs() >= 1.0 {
                        let _ = app.emit_to(to, "padscroll", [rest.0.trunc(), rest.1.trunc()]);
                        rest = (rest.0.fract(), rest.1.fract());
                    }
                }
            }
            // The touchpad is a mouse, wherever Frosty is what you're looking at.
            if cfg.touch && (open || touch.is_some() && at_home()) {
                match (trail, touch) {
                    (Some(a), Some(b)) => {
                        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                        if (dx != 0 || dy != 0) && dx.abs() < 300 && dy.abs() < 300 {
                            let k = 0.9 + ((dx * dx + dy * dy) as f32).sqrt() * 0.03;
                            mouse((dx as f32 * k) as i32, (dy as f32 * k) as i32, MOUSEEVENTF_MOVE);
                        }
                    }
                    _ => {}
                }
                if pressed & TOUCH != 0 {
                    mouse(0, 0, MOUSEEVENTF_LEFTDOWN);
                }
                if let_go & TOUCH != 0 {
                    mouse(0, 0, MOUSEEVENTF_LEFTUP);
                }
            }
            trail = touch;
            let quick = open || touch.is_some();
            std::thread::sleep(Duration::from_millis(match (poses.is_empty(), quick) { (true, _) => 400, (_, true) => 8, _ => 40 }));
        }
    });
}
/// Nothing but the desktop in front.
fn at_home() -> bool {
    let h = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    matches!(crate::taskbar::class_of(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") || layout::find_ours(h)
}
fn main_screen() -> usize {
    monitors::all().iter().position(|m| m.rect.left == 0 && m.rect.top == 0).unwrap_or_else(screens::at_cursor)
}
/// Moves the mouse onto something the controller chose, so its menu opens there.
pub fn point(app: &AppHandle, label: &str, x: f64, y: f64) {
    let Some(h) = layout::find(app, label) else { return };
    let r = layout::rect_of(h);
    let k = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(h) } as f64 / 96.0;
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::SetCursorPos(r.left + (x * k) as i32, r.top + (y * k) as i32);
    }
}
/// Windows' Game Bar also listens for the Xbox button. None when it was never set.
pub fn game_bar() -> bool {
    use windows::Win32::System::Registry::*;
    let (mut v, mut n) = (1u32, 4u32);
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\GameBar"), w!("UseNexusForGameBarEnabled"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut _), Some(&mut n)) };
    r.is_err() || v != 0
}
pub fn set_game_bar(on: bool) {
    use windows::Win32::System::Registry::*;
    let v = (on as u32).to_le_bytes();
    unsafe {
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\GameBar"), w!("UseNexusForGameBarEnabled"), REG_DWORD.0, Some(v.as_ptr() as *const _), 4);
    }
    crate::log!("pad", "Game Bar on the Xbox button: {on}");
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dualshock_reports() {
        let mut r = vec![0u8; 64];
        r[0] = 1;
        r[1..5].copy_from_slice(&[255, 128, 0, 128]); // left stick right, right stick left
        r[5] = 0x20 | 2; // cross, pad right
        r[6] = 0x01; // L1
        r[7] = 0x01; // PS
        r[30] = 0x18; // cable in, 80%
        r[33] = 1;
        r[35..39].copy_from_slice(&[0x05, 0x34, 0x12, 0x10]);
        let p = read_ps("ps4", true, &r).unwrap();
        assert_eq!(p.held, A | RIGHT | L1 | HOME);
        assert!(p.stick[0] > 0.99 && p.stick[2] < -0.99);
        assert_eq!((p.battery, p.finger), (Some((80, true)), Some((0x234, 0x101))));
        // The same over Bluetooth, two bytes further in.
        let mut b = vec![0u8; 78];
        b[0] = 0x11;
        b[3..46].copy_from_slice(&r[1..44]);
        assert_eq!(read_ps("ps4", false, &b).unwrap(), p);
        // Before the full reports start.
        let s = read_ps("ps4", false, &[1, 128, 128, 128, 128, 8 | 0x40, 0, 0, 0, 0]).unwrap();
        assert_eq!((s.held, s.battery), (B, None));
        assert!(read_ps("ps4", true, &[1, 2, 3]).is_none() && read_ps("ps5", true, &[]).is_none());
    }
    #[test]
    fn light_and_rumble() {
        let u = write_ps("ps4", true, [1, 2, 3], 9, 8, 0);
        assert_eq!((u.len(), &u[..10]), (32, &[5u8, 3, 0, 0, 8, 9, 1, 2, 3, 0][..]));
        let b = write_ps("ps4", false, [1, 2, 3], 0, 0, 0);
        assert_eq!((b.len(), &b[..2], &b[8..11]), (78, &[0x11u8, 0xC4][..], &[1u8, 2, 3][..]));
        assert_eq!(b[74..], crc(&b[..74]).to_le_bytes());
        assert_eq!(write_ps("ps5", true, [1, 2, 3], 0, 0, 0)[45..48], [1, 2, 3]);
        assert_eq!(write_ps("ps5", false, [1, 2, 3], 0, 0, 3).len(), 78);
        let mut c = !0u32; // the usual check value, without the extra first byte
        for x in b"123456789" { c ^= *x as u32; for _ in 0..8 { c = if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 }; } }
        assert_eq!(!c, 0xCBF4_3926);
        let d = deepen(0xa9d8ff);
        assert!(d & 255 > d >> 16 & 255 && d <= 0xFF_FFFF);
    }
    #[test]
    fn holding_a_direction() {
        let (mut r, t) = (Repeat::default(), Instant::now());
        let ms = |n| t + Duration::from_millis(n);
        assert_eq!(r.step(RIGHT, ms(0)), Some(RIGHT));
        assert_eq!(r.step(RIGHT, ms(200)), None);
        assert_eq!(r.step(RIGHT, ms(370)), Some(RIGHT));
        assert_eq!(r.step(RIGHT, ms(400)), None);
        assert_eq!(r.step(0, ms(410)), None);
        assert_eq!(r.step(LEFT, ms(420)), Some(LEFT));
        assert_eq!(lean(&[0.5, 0.0, 0.0, 0.0], 0), 0);
        assert_eq!(lean(&[0.5, 0.0, 0.0, 0.0], RIGHT), RIGHT);
        assert_eq!(lean(&[0.1, -0.9, 0.0, 0.0], 0), UP);
    }
}
