//! The volume mixer: every app that makes sound, its level, its EQ, and where sound goes.
//! One thread looks after it all and sleeps whenever nobody needs it.
pub mod dsp;
mod tap;

use crate::{apps, procs, search, Shared};
use dsp::Eq;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tap::{put, see, Knob, Live, NEAR, ORDER};
use tauri::{AppHandle, Manager};
use windows::core::{Interface, GUID, HRESULT, HSTRING, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::S_OK;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::*;

/// The part of your settings this looks after.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Audio {
    /// By app.
    pub eq: BTreeMap<String, Eq>,
    pub presets: Vec<Eq>,
    /// "quick", "normal" or "safe": how long sound waits before it's played.
    pub delay: String,
}
impl Default for Audio {
    fn default() -> Self {
        Audio { eq: BTreeMap::new(), presets: vec![], delay: "normal".into() }
    }
}

// ---------- volumes Frosty has to give back ----------

#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
struct Notes {
    order: u8,
    owed: BTreeMap<String, f32>,
}
fn notes_path() -> PathBuf {
    crate::config::dir().join("volumes.json")
}
fn read_notes() -> Notes {
    std::fs::read(notes_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
static NOTES: Mutex<Option<Notes>> = Mutex::new(None);
fn notes<T>(f: impl FnOnce(&mut Notes) -> T) -> T {
    let mut g = NOTES.lock().unwrap_or_else(|e| e.into_inner());
    let n = g.get_or_insert_with(read_notes);
    let was = n.clone();
    let r = f(n);
    if *n != was {
        let _ = std::fs::write(notes_path(), serde_json::to_vec(n).unwrap_or_default());
    }
    r
}
/// Written down before anything is turned down, so it can be put back even after a crash.
fn owe(key: &str, v: f32) {
    let v = if v > NEAR { v } else { 1.0 };
    notes(|n| n.owed.insert(key.into(), v));
}
fn owed(key: &str) -> Option<f32> {
    notes(|n| n.owed.get(key).copied())
}
fn learned(order: u8) {
    if ORDER.swap(order, Relaxed) != order {
        crate::log!("eq", "this PC hands over sound {} the app's volume", if order == 1 { "before" } else { "after" });
        notes(|n| n.order = order);
    }
}

// ---------- what's making sound ----------

#[derive(Clone)]
struct Sess {
    pid: u32,
    device: String,
    active: bool,
    knob: Knob,
    meter: IAudioMeterInformation,
}
#[derive(Clone)]
struct Source {
    key: String,
    /// What the pages ask an icon for.
    icon: String,
    name: String,
    sess: Vec<Sess>,
}
impl Source {
    fn vol(&self) -> f32 {
        self.sess.iter().filter_map(|s| s.knob.get()).fold(0.0, f32::max)
    }
    fn muted(&self) -> bool {
        self.sess.iter().all(|s| unsafe { s.knob.0.GetMute().map(|b| b.as_bool()).unwrap_or(false) })
    }
    fn peak(&self) -> f32 {
        self.sess.iter().filter(|s| s.active).filter_map(|s| unsafe { s.meter.GetPeakValue().ok() }).fold(0.0, f32::max)
    }
}
const FROSTY: &str = "frosty";
const SYSTEM: &str = "system";

/// The same app keeps the same key after an update, even when its folder has a version in it,
/// as with Discord and everything from the Store.
pub fn key_of(exe: &str) -> String {
    let versioned = |p: &str| p.split(|c: char| !c.is_ascii_digit() && c != '.').any(|n| n.split('.').filter(|x| !x.is_empty()).count() >= 2);
    let low = exe.to_lowercase();
    let n = low.matches('\\').count();
    let parts: Vec<String> = low
        .split('\\')
        .enumerate()
        .map(|(i, p)| {
            if i == n || !versioned(p) {
                return p.to_string();
            }
            let at = p.find(|c: char| c.is_ascii_digit()).unwrap_or(0);
            format!("{}*", &p[..at])
        })
        .collect();
    format!("app:{}", parts.join("\\"))
}
/// Every running program and who started it.
type Tree = HashMap<u32, (u32, String)>;
fn above(t: &Tree, pid: u32) -> Vec<u32> {
    let (mut out, mut at) = (vec![], pid);
    while let Some((p, _)) = t.get(&at) {
        if *p == 0 || *p == pid || out.contains(p) || out.len() > 30 {
            break;
        }
        out.push(*p);
        at = *p;
    }
    out
}
/// The program a sound belongs to. Apps built on Edge's web view play through its helper.
fn whose(t: &Tree, pid: u32, me: u32) -> u32 {
    if pid == me || !t.get(&pid).is_some_and(|p| p.1.eq_ignore_ascii_case("msedgewebview2.exe")) {
        return pid;
    }
    above(t, pid).into_iter().find(|p| !t.get(p).is_some_and(|x| x.1.eq_ignore_ascii_case("msedgewebview2.exe"))).unwrap_or(pid)
}

unsafe fn text(p: windows::core::Result<PWSTR>) -> String {
    let Ok(p) = p else { return String::new() };
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as *const _));
    s
}
fn devices(e: &IMMDeviceEnumerator, flow: EDataFlow) -> Vec<(IMMDevice, String)> {
    unsafe {
        let Ok(l) = e.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else { return vec![] };
        (0..l.GetCount().unwrap_or(0)).filter_map(|i| l.Item(i).ok()).map(|d| { let id = text(d.GetId()); (d, id) }).collect()
    }
}
fn device_name(d: &IMMDevice) -> String {
    unsafe {
        let v = d.OpenPropertyStore(STGM_READ).and_then(|s| s.GetValue(&PKEY_Device_FriendlyName));
        v.map(|v| text(PropVariantToStringAlloc(&v))).unwrap_or_default()
    }
}
fn default_id(e: &IMMDeviceEnumerator, flow: EDataFlow) -> String {
    unsafe { e.GetDefaultAudioEndpoint(flow, eMultimedia).map(|d| text(d.GetId())).unwrap_or_default() }
}
/// (key, exe path, session) for everything with a volume of its own.
fn sessions(e: &IMMDeviceEnumerator, t: &Tree) -> Vec<(String, String, Sess)> {
    let me = std::process::id();
    let mut out = vec![];
    unsafe {
        for (d, device) in devices(e, eRender) {
            let Ok(list) = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).and_then(|m| m.GetSessionEnumerator()) else { continue };
            for i in 0..list.GetCount().unwrap_or(0) {
                let Ok(c) = list.GetSession(i).and_then(|c| c.cast::<IAudioSessionControl2>()) else { continue };
                let state = c.GetState().unwrap_or(AudioSessionStateExpired);
                let (Ok(vol), Ok(meter)) = (c.cast::<ISimpleAudioVolume>(), c.cast::<IAudioMeterInformation>()) else { continue };
                let pid = c.GetProcessId().unwrap_or(0);
                let s = Sess { pid, device: device.clone(), active: state == AudioSessionStateActive, knob: Knob(vol), meter };
                if c.IsSystemSoundsSession() == S_OK {
                    out.push((SYSTEM.into(), String::new(), s));
                    continue;
                }
                // Frosty's own playing of an app that has its EQ on isn't an app of its own.
                if state == AudioSessionStateExpired || pid == 0 || pid == me {
                    continue;
                }
                let owner = whose(t, pid, me);
                if owner == me {
                    out.push((FROSTY.into(), String::new(), s));
                } else if let Some(exe) = apps::exe_path(owner) {
                    out.push((key_of(&exe), exe, s));
                }
            }
        }
    }
    out
}

/// Puts every volume back that Frosty turned down. Also run by the watchdog, after a crash.
pub fn restore() {
    if notes(|n| n.owed.is_empty()) {
        return;
    }
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        if let Ok(e) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) {
            pay(&sessions(&e, &procs::tree()).into_iter().map(|(k, _, s)| (k, s.knob)).collect::<Vec<_>>(), |_| true);
        }
        if init {
            CoUninitialize();
        }
    }
}
/// An app that isn't running keeps its place in the notes until it's back: Windows starts it
/// at the volume it had when it closed.
fn pay(live: &[(String, Knob)], may: impl Fn(&str) -> bool) {
    for (k, v) in notes(|n| n.owed.clone()) {
        let mine: Vec<_> = live.iter().filter(|(x, _)| *x == k).collect();
        if mine.is_empty() || !may(&k) {
            continue;
        }
        let ok = mine.iter().all(|(_, knob)| knob.get().is_some_and(|now| now > NEAR || knob.set(v)));
        if ok {
            notes(|n| n.owed.remove(&k));
        }
    }
}

// ---------- choosing a device ----------

/// Windows has no public way to change the default device, so this uses the one its own Sound
/// settings use, as every audio switcher does.
fn make_default(id: &str) -> bool {
    const CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    type Set = unsafe extern "system" fn(*mut std::ffi::c_void, windows::core::PCWSTR, ERole) -> HRESULT;
    unsafe {
        let Ok(u) = CoCreateInstance::<_, windows::core::IUnknown>(&CLIENT, None, CLSCTX_ALL) else { return false };
        let mut p = std::ptr::null_mut();
        if u.query(&CONFIG, &mut p).is_err() || p.is_null() {
            return false;
        }
        let owner = windows::core::IUnknown::from_raw(p); // lets go of it at the end
        let table = *(p as *const *const usize);
        let set: Set = std::mem::transmute(*table.add(13));
        let id = HSTRING::from(id);
        let ok = [eConsole, eMultimedia, eCommunications].iter().all(|r| set(p, windows::core::PCWSTR(id.as_ptr()), *r).is_ok());
        drop(owner);
        ok
    }
}

// ---------- the thread ----------

pub enum Cmd {
    /// Look now, and say what's there.
    Look(mpsc::Sender<Value>),
    Vol(String, f32),
    Mute(String, Option<bool>),
    Device(String),
    /// This app's EQ was changed.
    Eq(String),
    /// Something else changed that everything depends on.
    Again,
    Close(mpsc::Sender<()>),
    Open,
}
static TX: OnceLock<Mutex<mpsc::Sender<Cmd>>> = OnceLock::new();
static STATE: Mutex<Value> = Mutex::new(Value::Null);
/// Until when someone is looking at the mixer, and whose EQ is on screen.
static WATCH: Mutex<Option<(Instant, String)>> = Mutex::new(None);
/// A Stream Deck shows volumes.
pub static DECK: AtomicBool = AtomicBool::new(false);
/// Programs whose icon the pages may ask for.
pub static ICONS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

pub fn send(c: Cmd) {
    if let Some(t) = TX.get() {
        let _ = t.lock().unwrap().send(c);
    }
}
pub fn look() -> Value {
    let (tx, rx) = mpsc::channel();
    send(Cmd::Look(tx));
    rx.recv_timeout(Duration::from_millis(2500)).unwrap_or(Value::Null)
}
pub fn latest() -> Value {
    STATE.lock().unwrap().clone()
}
pub fn watch(on: bool, key: &str) {
    let was = WATCH.lock().unwrap().replace((Instant::now() + if on { Duration::from_secs(5) } else { Duration::ZERO }, key.into()));
    if on && was.is_none_or(|w| w.0 < Instant::now()) {
        send(Cmd::Again);
    }
}
/// Gives every app its sound back, and waits until that's done.
pub fn close() {
    let (tx, rx) = mpsc::channel();
    send(Cmd::Close(tx));
    let _ = rx.recv_timeout(Duration::from_millis(900));
    restore();
}

#[derive(Default)]
struct Mixer {
    all: Vec<Source>,
    lives: Vec<Arc<Live>>,
    /// Apps whose EQ can't work, by the program number it was tried on, and how often.
    failed: HashMap<String, (u32, String, u32, Instant2)>,
    names: HashMap<String, String>,
    closing: bool,
}
type Instant2 = Option<Instant>;

pub fn spawn(app: AppHandle) {
    let (tx, rx) = mpsc::channel();
    let _ = TX.set(Mutex::new(tx));
    ORDER.store(notes(|n| n.order.min(2)), Relaxed);
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let Ok(e) = (unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) }) else {
            crate::log!("WARN", "Windows' sound service didn't answer, so there's no mixer");
            return;
        };
        let mut m = Mixer::default();
        let (mut stamp, mut pending): (Option<Instant>, bool) = (None, false);
        loop {
            let watched = WATCH.lock().unwrap().as_ref().is_some_and(|w| w.0 > Instant::now());
            let deck = DECK.load(Relaxed);
            let eq = !m.lives.is_empty() || !m.closing && conf(&app, |a| a.eq.values().any(|e| e.on));
            let wait = if watched { 40 } else if m.lives.iter().any(|l| l.stage.load(Relaxed) != 1) || pending { 250 } else if deck { 1000 } else if eq { 1500 } else if notes(|n| !n.owed.is_empty()) { 6000 } else { 0 };
            if wait == 0 {
                m.all.clear(); // nobody needs it, so keep nothing
            }
            let mut told = vec![];
            let got = if wait == 0 { rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected) } else { rx.recv_timeout(Duration::from_millis(wait)) };
            let mut now = match got {
                Ok(c) => m.obey(&app, c, &mut told, &e),
                Err(mpsc::RecvTimeoutError::Timeout) => false,
                Err(_) => return,
            };
            while let Ok(c) = rx.try_recv() {
                now |= m.obey(&app, c, &mut told, &e);
            }
            now |= std::mem::take(&mut pending);
            // Dragging a point asks many times a second. Once in a while is enough.
            if now && told.is_empty() && stamp.is_some_and(|s| s.elapsed() < Duration::from_millis(120)) {
                (now, pending) = (false, true);
            }
            if now || !told.is_empty() || stamp.is_none_or(|s| s.elapsed() > Duration::from_millis(if watched { 700 } else { wait.clamp(200, 1400) })) {
                stamp = Some(Instant::now());
                m.refresh(&app, &e);
                m.tell(&app, &e, watched);
                for t in told {
                    let _ = t.send(latest());
                }
            }
            for l in &m.lives {
                let p = m.all.iter().find(|s| s.key == l.key).map(|s| s.peak()).unwrap_or(0.0);
                put(&l.meter, p);
            }
            if watched {
                m.levels(&app, &e);
            }
        }
    });
}
fn conf<T>(app: &AppHandle, f: impl FnOnce(&Audio) -> T) -> T {
    f(&app.state::<Shared>().lock().unwrap().config.audio)
}
fn endpoint(e: &IMMDeviceEnumerator, flow: EDataFlow) -> Option<IAudioEndpointVolume> {
    unsafe { e.GetDefaultAudioEndpoint(flow, eMultimedia).ok()?.Activate(CLSCTX_ALL, None).ok() }
}

impl Mixer {
    /// True when it's worth looking again straight away.
    fn obey(&mut self, app: &AppHandle, c: Cmd, told: &mut Vec<mpsc::Sender<Value>>, e: &IMMDeviceEnumerator) -> bool {
        match c {
            Cmd::Look(t) => told.push(t),
            Cmd::Again => {}
            Cmd::Device(id) => {
                let ok = make_default(&id);
                crate::log!("mixer", "changed the sound device: {ok}");
                std::thread::sleep(Duration::from_millis(120)); // apps move over by themselves
            }
            Cmd::Vol(k, v) => {
                let v = v.clamp(0.0, 1.0);
                if let Some(ep) = match k.as_str() { "master" => endpoint(e, eRender), "mic" => endpoint(e, eCapture), _ => None } {
                    unsafe {
                        let _ = ep.SetMasterVolumeLevelScalar(v, std::ptr::null());
                        let _ = ep.SetMute(v == 0.0, std::ptr::null());
                    }
                    crate::vitals::send(crate::vitals::Msg::Poll);
                }
                let mine: Vec<_> = self.lives.iter().filter(|l| l.key == k && l.stage.load(Relaxed) != 2).collect();
                for l in &mine {
                    put(&l.vol, v);
                    if l.stage.load(Relaxed) == 1 {
                        owe(&k, v);
                    }
                }
                if !mine.iter().any(|l| l.stage.load(Relaxed) == 1) {
                    self.sess(&k).for_each(|s| { s.knob.set(v); });
                }
                if v > 0.0 {
                    self.sess(&k).for_each(|s| unsafe { drop(s.knob.0.SetMute(false, std::ptr::null())) });
                    mine.iter().for_each(|l| l.muted.store(false, Relaxed));
                }
                return false;
            }
            Cmd::Mute(k, on) => {
                if let Some(ep) = match k.as_str() { "master" => endpoint(e, eRender), "mic" => endpoint(e, eCapture), _ => None } {
                    unsafe {
                        let on = on.unwrap_or(!ep.GetMute().map(|b| b.as_bool()).unwrap_or(false));
                        let _ = ep.SetMute(on, std::ptr::null());
                    }
                    crate::vitals::send(crate::vitals::Msg::Poll);
                } else if let Some(s) = self.all.iter().find(|s| s.key == k) {
                    let on = on.unwrap_or(!s.muted());
                    s.sess.iter().for_each(|s| unsafe { drop(s.knob.0.SetMute(on, std::ptr::null())) });
                    self.lives.iter().filter(|l| l.key == k).for_each(|l| l.muted.store(on, Relaxed));
                }
            }
            Cmd::Eq(k) => {
                let eq = conf(app, |a| a.eq.get(&k).cloned()).unwrap_or_default();
                for l in self.lives.iter().filter(|l| l.key == k) {
                    if eq.on {
                        *l.eq.lock().unwrap() = Some(eq.clone());
                    } else {
                        l.stop.store(true, Relaxed);
                    }
                }
                if !eq.on {
                    self.failed.remove(&k);
                }
                return !eq.on || !self.lives.iter().any(|l| l.key == k);
            }
            Cmd::Close(done) => {
                self.closing = true;
                self.lives.iter().for_each(|l| l.stop.store(true, Relaxed));
                let t = Instant::now();
                while t.elapsed() < Duration::from_millis(600) && self.lives.iter().any(|l| l.stage.load(Acquire) != 2) {
                    std::thread::sleep(Duration::from_millis(8));
                }
                let _ = done.send(());
            }
            Cmd::Open => self.closing = false,
        }
        true
    }
    fn sess<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a Sess> {
        self.all.iter().filter(move |s| s.key == key).flat_map(|s| &s.sess)
    }

    fn refresh(&mut self, app: &AppHandle, e: &IMMDeviceEnumerator) {
        let tree = procs::tree();
        let mut all: Vec<Source> = vec![];
        let mut icons = HashMap::new();
        for (key, exe, s) in sessions(e, &tree) {
            if let Some(x) = all.iter_mut().find(|x| x.key == key) {
                x.sess.push(s);
                continue;
            }
            let name = match key.as_str() {
                SYSTEM => "Windows sounds".into(),
                FROSTY => "Frosty".into(),
                _ => self.name(&exe),
            };
            icons.insert(key.clone(), exe);
            all.push(Source { icon: key.clone(), key, name, sess: vec![s] });
        }
        // By name, with Windows and Frosty themselves last.
        all.sort_by_cached_key(|s| (s.key == FROSTY, s.key == SYSTEM, s.name.to_lowercase()));
        *ICONS.lock().unwrap() = Some(icons);
        self.all = all;
        self.engines(app, &tree);
        let live: Vec<_> = self.all.iter().flat_map(|s| s.sess.iter().map(|x| (s.key.clone(), x.knob.clone()))).collect();
        pay(&live, |k| !self.lives.iter().any(|l| l.key == k));
    }
    fn name(&mut self, exe: &str) -> String {
        if let Some(n) = self.names.get(exe) {
            return n.clone();
        }
        let id = apps::Ident { exe: exe.to_string(), ..Default::default() };
        let short = exe.rsplit('\\').next().unwrap_or(exe);
        let plain = short.strip_suffix(".exe").or(short.strip_suffix(".EXE")).unwrap_or(short).to_string();
        let n = search::shell(move || apps::target_for(&id).1).flatten().filter(|n| !n.is_empty()).unwrap_or(plain);
        self.names.insert(exe.to_string(), n.clone());
        n
    }

    /// Starts and stops EQs so that they match what's wanted and what's running.
    fn engines(&mut self, app: &AppHandle, tree: &Tree) {
        // Finished ones first: were they asked to, or did something go wrong?
        let (over, live): (Vec<_>, Vec<_>) = self.lives.drain(..).partition(|l| l.stage.load(Acquire) == 2);
        self.lives = live;
        for l in over {
            let why = l.why.lock().unwrap().clone();
            if !why.is_empty() && !l.stop.load(Relaxed) {
                let n = self.failed.get(&l.key).filter(|f| f.0 == l.pid).map(|f| f.2).unwrap_or(0) + 1;
                let last = ["Windows wouldn't share its sound", "Its sound couldn't be reached"].contains(&why.as_str()) || n > 5;
                self.failed.insert(l.key.clone(), (l.pid, why, n, (!last).then(|| Instant::now() + Duration::from_millis(400 * n as u64))));
            }
        }
        let (eqs, delay) = conf(app, |a| (a.eq.clone(), a.delay.clone()));
        let mut want: Vec<(usize, u32, String)> = vec![];
        if !self.closing {
            for (i, s) in self.all.iter().enumerate().filter(|(_, s)| s.key != SYSTEM && s.key != FROSTY && eqs.get(&s.key).is_some_and(|e| e.on)) {
                let pids: HashSet<u32> = s.sess.iter().map(|x| x.pid).collect();
                for pid in top(&pids, tree) {
                    let under = |x: &Sess| x.pid == pid || above(tree, x.pid).contains(&pid);
                    let had = self.lives.iter().any(|l| l.key == s.key && l.pid == pid);
                    let mut mine = s.sess.iter().filter(|x| under(x));
                    let Some(at) = mine.clone().find(|x| x.active).or_else(|| mine.next().filter(|_| had)) else { continue };
                    // Its sound would come with another app's, or with what Frosty is playing.
                    let shared = above(tree, std::process::id()).contains(&pid) || self.all.iter().any(|o| o.key != s.key && o.key != SYSTEM && o.sess.iter().any(|x| x.active && under(x)));
                    if shared {
                        self.failed.insert(s.key.clone(), (pid, "Resting while another app plays sound through it".into(), 0, Some(Instant::now())));
                        continue;
                    }
                    want.push((i, pid, at.device.clone()));
                }
            }
        }
        for l in &self.lives {
            if !want.iter().any(|(i, pid, dev)| self.all[*i].key == l.key && *pid == l.pid && *dev == l.device) {
                l.stop.store(true, Relaxed);
            }
        }
        for (i, pid, dev) in want {
            let s = &self.all[i];
            let mine: Vec<&Sess> = s.sess.iter().filter(|x| x.pid == pid || above(tree, x.pid).contains(&pid)).collect();
            let knobs: Vec<Knob> = mine.iter().map(|x| x.knob.clone()).collect();
            let muted = s.muted();
            if let Some(l) = self.lives.iter().find(|l| l.key == s.key && l.pid == pid) {
                l.muted.store(muted, Relaxed);
                let on = l.stage.load(Relaxed) == 1 && !l.stop.load(Relaxed);
                if on {
                    // Moved in Windows' own mixer: that's the volume you want.
                    let now = knobs.iter().filter_map(|k| k.get()).fold(0f32, f32::max);
                    if now > NEAR && knobs.len() == l.knobs.lock().unwrap().len() {
                        put(&l.vol, now);
                    }
                }
                *l.knobs.lock().unwrap() = knobs;
                if on {
                    l.hush();
                }
                continue;
            }
            if let Some(f) = self.failed.get(&s.key) {
                if f.0 == pid && f.3.is_none_or(|t| t > Instant::now()) {
                    continue;
                }
            }
            let l = Live::new(&s.key, &s.name, pid, &dev, &eqs[&s.key], knobs);
            l.muted.store(muted, Relaxed);
            put(&l.meter, s.peak());
            tap::start(l.clone(), &delay);
            self.lives.push(l);
        }
        let there: HashSet<&String> = self.all.iter().map(|s| &s.key).collect();
        self.failed.retain(|k, _| there.contains(k));
    }

    fn tell(&self, app: &AppHandle, e: &IMMDeviceEnumerator, watched: bool) {
        let eqs = conf(app, |a| a.eq.clone());
        let pair = |flow| {
            endpoint(e, flow).map(|v| unsafe { json!({ "vol": (v.GetMasterVolumeLevelScalar().unwrap_or(0.0) * 100.0).round(), "muted": v.GetMute().map(|b| b.as_bool()).unwrap_or(false) }) })
        };
        let list = |flow| -> Value {
            let at = default_id(e, flow);
            devices(e, flow).iter().map(|(d, id)| json!({ "id": id, "name": device_name(d), "on": *id == at })).collect()
        };
        let old = latest();
        let apps: Vec<Value> = self
            .all
            .iter()
            .map(|s| {
                let live = self.lives.iter().find(|l| l.key == s.key && l.stage.load(Relaxed) == 1);
                let eq = eqs.get(&s.key);
                let on = eq.is_some_and(|e| e.on);
                let state = if !on { "off" } else if live.is_some() { "on" } else if let Some(f) = self.failed.get(&s.key).filter(|_| !self.lives.iter().any(|l| l.key == s.key)) { return self.row(s, None, "cant", &f.1, eq) } else { "ready" };
                self.row(s, live, state, "", eq)
            })
            .collect();
        // Names of devices are slow to ask for and hardly ever change.
        let slow = watched || old.is_null();
        let v = json!({
            "master": pair(eRender), "mic": pair(eCapture), "apps": apps, "order": ORDER.load(Relaxed),
            "outs": if slow { list(eRender) } else { old["outs"].clone() }, "ins": if slow { list(eCapture) } else { old["ins"].clone() },
        });
        if v != old {
            *STATE.lock().unwrap() = v.clone();
            crate::layout::tell(app, &["panel", "stage"], "mixer", v);
            crate::deck::changed();
        }
    }
    fn row(&self, s: &Source, live: Option<&Arc<Live>>, state: &str, why: &str, eq: Option<&Eq>) -> Value {
        let vol = live.map(|l| see(&l.vol)).unwrap_or_else(|| { let v = s.vol(); if v <= NEAR { owed(&s.key).unwrap_or(v) } else { v } });
        json!({ "key": s.key, "icon": s.icon, "name": s.name, "vol": (vol * 100.0).round(), "muted": s.muted(), "playing": s.sess.iter().any(|x| x.active),
                "eq": state, "why": why, "preset": eq.map(|e| e.preset.as_str()), "can": s.key != SYSTEM && s.key != FROSTY, "delay": live.map(|l| l.delay.load(Relaxed)) })
    }
    fn levels(&self, app: &AppHandle, e: &IMMDeviceEnumerator) {
        let round = |v: f32| (v.min(1.0) * 1000.0).round() / 1000.0;
        let key = WATCH.lock().unwrap().as_ref().map(|w| w.1.clone()).unwrap_or_default();
        let mut apps = serde_json::Map::new();
        let mut wave = Value::Null;
        for l in &self.lives {
            l.looked.store(l.key == key, Relaxed);
        }
        for s in &self.all {
            let live = self.lives.iter().find(|l| l.key == s.key && l.stage.load(Relaxed) == 1);
            let v = live.map(|l| see(&l.peak)).unwrap_or_else(|| s.peak());
            apps.insert(s.key.clone(), round(if s.muted() { 0.0 } else { v }).into());
            if let Some(l) = live.filter(|_| s.key == key) {
                let (x, rate) = { let c = l.scope.lock().unwrap(); ([&c.0[c.1..], &c.0[..c.1]].concat(), c.2) };
                wave = dsp::spectrum(&x, rate, 72).iter().map(|v| (v * 1000.0).round() / 1000.0).collect::<Vec<f32>>().into();
            }
        }
        let meter = |flow| unsafe { e.GetDefaultAudioEndpoint(flow, eMultimedia).and_then(|d| d.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)).and_then(|m| m.GetPeakValue()).unwrap_or(0.0) };
        crate::layout::tell(app, &["panel", "stage"], "levels", json!({ "master": round(meter(eRender)), "apps": apps, "wave": wave }));
    }
}
/// Of several programs that belong together, the ones that started the rest.
fn top(pids: &HashSet<u32>, tree: &Tree) -> Vec<u32> {
    let mut v: Vec<u32> = pids.iter().copied().filter(|p| !above(tree, *p).iter().any(|a| pids.contains(a))).collect();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn updates_keep_their_eq() {
        assert_eq!(key_of("C:\\Users\\A\\AppData\\Local\\Discord\\app-1.0.9175\\Discord.exe"), "app:c:\\users\\a\\appdata\\local\\discord\\app-*\\discord.exe");
        assert_eq!(key_of("C:\\Program Files\\WindowsApps\\SpotifyAB.SpotifyMusic_1.250.4_x64__zpdn\\Spotify.exe"), "app:c:\\program files\\windowsapps\\spotifyab.spotifymusic_*\\spotify.exe");
        assert_eq!(key_of("D:\\Games\\Portal 2\\portal2.exe"), "app:d:\\games\\portal 2\\portal2.exe");
        assert_eq!(key_of("C:\\tool\\v2.5.exe"), "app:c:\\tool\\v2.5.exe"); // the program's own name stays
    }
    #[test]
    fn who_belongs_to_whom() {
        let t: Tree = [(10, (1, "explorer.exe")), (20, (10, "app.exe")), (21, (20, "msedgewebview2.exe")), (22, (21, "msedgewebview2.exe")), (30, (10, "FrostyFE.exe")), (31, (30, "msedgewebview2.exe")), (32, (31, "msedgewebview2.exe")), (40, (41, "a.exe")), (41, (40, "b.exe"))]
            .into_iter().map(|(p, (a, n))| (p, (a, n.to_string()))).collect();
        assert_eq!((whose(&t, 22, 30), whose(&t, 32, 30), whose(&t, 20, 30)), (20, 30, 20));
        assert_eq!(top(&[20, 22, 40].into(), &t), [20, 40]);
        assert_eq!(above(&t, 40), [41]); // numbers get reused, so circles can happen
    }
    #[test]
    fn volumes_are_written_down_first() {
        let _ = std::fs::create_dir_all(crate::config::dir());
        owe("app:c:\\x.exe", 0.4);
        assert_eq!(read_notes().owed["app:c:\\x.exe"], 0.4);
        owe("app:c:\\x.exe", 0.0005); // already turned down: never remember that
        assert_eq!(owed("app:c:\\x.exe"), Some(1.0));
        pay(&[], |_| true); // not running: still owed
        assert!(owed("app:c:\\x.exe").is_some());
        notes(|n| n.owed.clear());
        assert!(read_notes().owed.is_empty());
    }
    /// Talks to whatever sound system is here. Only checks that nothing falls over.
    #[test]
    fn asks_windows() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let Ok(e) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return };
            let d = devices(&e, eRender);
            println!("outputs: {:?}", d.iter().map(|d| device_name(&d.0)).collect::<Vec<_>>());
            println!("playing: {:?}", sessions(&e, &procs::tree()).iter().map(|s| &s.0).collect::<Vec<_>>());
            restore();
        }
    }
}
