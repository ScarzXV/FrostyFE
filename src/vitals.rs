//! Live numbers for the top bar, media and radio controls, and the Tasks page.
use crate::{apps, search, system, Shared};
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::Duration;
use sysinfo::{Networks, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use tauri::{AppHandle, Emitter, Manager};
use windows::core::w;
use windows::Devices::Radios::*;
use windows::Media::Control::*;
use windows::Networking::Connectivity::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Performance::*;

#[derive(Serialize, Clone, PartialEq, Default, Debug)]
pub struct Net {
    /// "wifi", "wired" or "none"
    pub kind: &'static str,
    pub name: String,
    pub bars: u8,
}
#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}
#[derive(Serialize, Clone, PartialEq, Default, Debug)]
pub struct Vitals {
    pub cpu: u32,
    pub ram: u32,
    pub ram_used: u64,
    pub ram_total: u64,
    pub gpu: Option<u32>,
    pub down: u64,
    pub up: u64,
    pub net: Net,
    pub media: Option<Media>,
    pub volume: Option<(u32, bool)>,
}

pub enum Msg {
    Poll,
    Media(String),
    End(String),
}
static TX: OnceLock<Mutex<mpsc::Sender<Msg>>> = OnceLock::new();
/// The Tasks page is open, so the process list is worth collecting.
pub static TASKS: AtomicBool = AtomicBool::new(false);
/// Something is fullscreen: stop measuring.
pub static PAUSED: AtomicBool = AtomicBool::new(false);
/// A game is on screen somewhere: measure less often, animate nothing.
pub static QUIET: AtomicBool = AtomicBool::new(false);
/// A widget on the desktop shows these numbers.
pub static HOME: AtomicBool = AtomicBool::new(false);
pub static LATEST: Mutex<Option<Vitals>> = Mutex::new(None);

pub fn send(m: Msg) {
    if let Some(t) = TX.get() {
        let _ = t.lock().unwrap().send(m);
    }
}

// ---------- gpu ----------

struct Gpu {
    q: PDH_HQUERY,
    c: PDH_HCOUNTER,
}
impl Gpu {
    fn new() -> Option<Gpu> {
        unsafe {
            let mut g = Gpu { q: Default::default(), c: Default::default() };
            if PdhOpenQueryW(None, 0, &mut g.q) != 0 {
                return None;
            }
            if PdhAddEnglishCounterW(g.q, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut g.c) != 0 {
                PdhCloseQuery(g.q);
                return None;
            }
            PdhCollectQueryData(g.q);
            Some(g)
        }
    }
    fn read(&self) -> Option<u32> {
        unsafe {
            if PdhCollectQueryData(self.q) != 0 {
                return None;
            }
            let (mut size, mut n) = (0u32, 0u32);
            PdhGetFormattedCounterArrayW(self.c, PDH_FMT_DOUBLE, &mut size, &mut n, None);
            if size == 0 {
                return None;
            }
            // u64s keep the buffer aligned for the structs inside.
            let mut buf = vec![0u64; size as usize / 8 + 1];
            let p = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(self.c, PDH_FMT_DOUBLE, &mut size, &mut n, Some(p)) != 0 {
                return None;
            }
            let items = std::slice::from_raw_parts(p, n as usize)
                .iter()
                .filter(|i| i.FmtValue.CStatus <= 1)
                .map(|i| (i.szName.to_string().unwrap_or_default(), i.FmtValue.Anonymous.doubleValue));
            Some(busiest(items))
        }
    }
}
/// Adds up every process per engine, then reports the busiest engine, as Task Manager does.
/// Names look like "pid_1_luid_0x0_0xA_phys_0_eng_3_engtype_3D".
pub fn busiest(items: impl Iterator<Item = (String, f64)>) -> u32 {
    let mut m: HashMap<String, f64> = HashMap::new();
    for (n, v) in items {
        let k = n.find("luid").map(|i| n[i..].to_string()).unwrap_or(n);
        *m.entry(k).or_default() += v;
    }
    m.values().cloned().fold(0.0, f64::max).round().min(100.0) as u32
}

// ---------- network, media, radios ----------

fn net() -> Net {
    let get = || -> windows::core::Result<Net> {
        let p = NetworkInformation::GetInternetConnectionProfile()?;
        let wifi = p.IsWlanConnectionProfile()?;
        Ok(Net {
            kind: if wifi { "wifi" } else { "wired" },
            name: p.ProfileName().map(|s| s.to_string()).unwrap_or_default(),
            bars: if wifi { p.GetSignalBars().and_then(|b| b.Value()).unwrap_or(4) } else { 0 },
        })
    };
    get().unwrap_or(Net { kind: "none", ..Default::default() })
}

type Manager_ = GlobalSystemMediaTransportControlsSessionManager;
fn session(m: &Option<Manager_>) -> Option<GlobalSystemMediaTransportControlsSession> {
    m.as_ref()?.GetCurrentSession().ok()
}
fn media(m: &Option<Manager_>) -> Option<Media> {
    let s = session(m)?;
    let st = s.GetPlaybackInfo().ok()?.PlaybackStatus().ok()?;
    let p = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    Some(Media {
        title: p.Title().ok()?.to_string(),
        artist: p.Artist().map(|a| a.to_string()).unwrap_or_default(),
        playing: st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing,
    })
}
/// The cover of what's playing, as a data URL. Empty when there isn't one.
pub fn cover() -> String {
    use base64::Engine;
    mta(|| {
        let m = Manager_::RequestAsync().and_then(|o| o.get()).ok();
        let p = session(&m)?.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
        let s = p.Thumbnail().ok()?.OpenReadAsync().ok()?.get().ok()?;
        let n = s.Size().ok().filter(|n| (1..4_000_000).contains(n))? as u32;
        let r = windows::Storage::Streams::DataReader::CreateDataReader(&s).ok()?;
        r.LoadAsync(n).ok()?.get().ok()?;
        let mut b = vec![0u8; n as usize];
        r.ReadBytes(&mut b).ok()?;
        let mime = if b.starts_with(&[0x89, b'P']) { "png" } else { "jpeg" };
        Some(format!("data:image/{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(b)))
    })
    .unwrap_or_default()
}
fn control(m: &Option<Manager_>, what: &str) {
    let Some(s) = session(m) else { return };
    let r = match what {
        "next" => s.TrySkipNextAsync(),
        "prev" => s.TrySkipPreviousAsync(),
        _ => s.TryTogglePlayPauseAsync(),
    };
    let _ = r.and_then(|o| o.get());
}

fn mta<T>(f: impl FnOnce() -> T) -> T {
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let r = f();
        if init {
            CoUninitialize();
        }
        r
    }
}
/// (Wi-Fi on, Bluetooth on); None when the PC has no such radio.
pub fn radios() -> (Option<bool>, Option<bool>) {
    let mut out = (None, None);
    for (k, on, _) in radio_list() {
        match k {
            RadioKind::WiFi => out.0 = Some(on),
            RadioKind::Bluetooth => out.1 = Some(on),
            _ => {}
        }
    }
    out
}
fn radio_list() -> Vec<(RadioKind, bool, Radio)> {
    mta(|| {
        let get = || -> windows::core::Result<Vec<(RadioKind, bool, Radio)>> {
            let l = Radio::GetRadiosAsync()?.get()?;
            Ok(l.into_iter().filter_map(|r| Some((r.Kind().ok()?, r.State().ok()? == RadioState::On, r))).collect())
        };
        get().unwrap_or_default()
    })
}
/// False when Windows won't allow it, so the interface can open Settings instead.
pub fn set_radio(wifi: bool, on: bool) -> bool {
    let kind = if wifi { RadioKind::WiFi } else { RadioKind::Bluetooth };
    mta(|| {
        let _ = Radio::RequestAccessAsync().and_then(|o| o.get());
        let st = if on { RadioState::On } else { RadioState::Off };
        radio_list()
            .into_iter()
            .filter(|r| r.0 == kind)
            .any(|r| r.2.SetStateAsync(st).and_then(|o| o.get()).is_ok_and(|a| a == RadioAccessStatus::Allowed))
    })
}

// ---------- processes ----------

#[derive(Clone, Debug, Default)]
pub struct Raw {
    pub pid: u32,
    pub name: String,
    pub exe: String,
    pub cpu: f32,
    pub mem: u64,
}
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Task {
    pub id: String,
    pub name: String,
    pub count: u32,
    pub cpu: f32,
    pub mem: u64,
    pub app: bool,
    /// Part of Windows: shown, but can't be ended from here.
    pub locked: bool,
}

pub fn locked(name: &str) -> bool {
    let n = name.to_lowercase();
    matches!(
        n.trim_end_matches(".exe"),
        "system" | "registry" | "secure system" | "memory compression" | "system idle process" | "idle" | "smss" | "csrss"
            | "wininit" | "winlogon" | "services" | "lsass" | "lsaiso" | "svchost" | "dwm" | "fontdrvhost" | "frostyfe" | "sihost"
    )
}
fn key(r: &Raw) -> String {
    format!("exe:{}", if r.exe.is_empty() { r.name.to_lowercase() } else { r.exe.to_lowercase() })
}
/// One row per program instead of one per process.
pub fn group(raw: &[Raw], open: &HashSet<String>, cpus: f32) -> Vec<Task> {
    let mut m: HashMap<String, Task> = HashMap::new();
    for r in raw.iter().filter(|r| r.pid != 0) {
        let k = key(r);
        let t = m.entry(k.clone()).or_insert_with(|| Task {
            app: open.contains(k.trim_start_matches("exe:")),
            id: k,
            name: r.name.trim_end_matches(".exe").to_string(),
            count: 0,
            cpu: 0.0,
            mem: 0,
            locked: locked(&r.name),
        });
        t.count += 1;
        t.cpu += r.cpu / cpus.max(1.0);
        t.mem += r.mem;
    }
    let mut v: Vec<Task> = m.into_values().collect();
    for t in &mut v {
        t.cpu = (t.cpu * 10.0).round() / 10.0;
    }
    v.sort_by(|a, b| a.id.cmp(&b.id));
    v
}

fn processes(sys: &mut System) -> Vec<Raw> {
    let what = ProcessRefreshKind::nothing().with_cpu().with_memory().with_exe(UpdateKind::OnlyIfNotSet);
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
    sys.processes()
        .iter()
        .map(|(pid, p)| Raw {
            pid: pid.as_u32(),
            name: p.name().to_string_lossy().to_string(),
            exe: p.exe().map(|e| e.to_string_lossy().to_string()).unwrap_or_default(),
            cpu: p.cpu_usage(),
            mem: p.memory(),
        })
        .collect()
}

/// Full paths of everything running, lowercase.
pub fn running() -> HashSet<String> {
    let Ok(mut s) = System::new() else { return HashSet::new() };
    processes(&mut s).into_iter().map(|r| r.exe.to_lowercase()).filter(|e| !e.is_empty()).collect()
}

// ---------- the loop ----------

pub fn spawn(app: AppHandle) {
    let (tx, rx) = mpsc::channel();
    let _ = TX.set(Mutex::new(tx));
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let (Ok(mut sys), Ok(mut nets)) = (System::new(), Networks::new_with_refreshed_list()) else { return };
        let gpu = Gpu::new();
        let mgr = Manager_::RequestAsync().and_then(|o| o.get()).ok();
        let mut names: HashMap<String, String> = HashMap::new();
        let mut last = Vitals::default();
        let mut stamp = std::time::Instant::now();
        let mut hist: VecDeque<[u32; 3]> = VecDeque::new();
        sys.refresh_cpu_usage();
        loop {
            match rx.recv_timeout(Duration::from_millis(if QUIET.load(Relaxed) && !TASKS.load(Relaxed) { 5000 } else { 1500 })) {
                Ok(Msg::Media(m)) => {
                    control(&mgr, &m);
                    std::thread::sleep(Duration::from_millis(180));
                    last.media = media(&mgr);
                    push(&app, &last);
                    continue;
                }
                Ok(Msg::End(id)) => {
                    for r in processes(&mut sys).iter().filter(|r| key(r) == id && !locked(&r.name)) {
                        if let Some(p) = sys.process(sysinfo::Pid::from_u32(r.pid)) {
                            p.kill();
                        }
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
                Ok(Msg::Poll) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return,
            }
            if PAUSED.load(Relaxed) {
                continue;
            }
            // Usage is measured between two looks; too close together is just noise.
            if stamp.elapsed() > Duration::from_millis(900) {
                let secs = stamp.elapsed().as_secs_f64();
                stamp = std::time::Instant::now();
                sys.refresh_cpu_usage();
                sys.refresh_memory();
                nets.refresh(true);
                last.cpu = sys.global_cpu_usage().round().min(100.0) as u32;
                last.ram_used = sys.used_memory();
                last.ram_total = sys.total_memory();
                last.ram = (last.ram_used * 100 / last.ram_total.max(1)) as u32;
                last.gpu = gpu.as_ref().and_then(|g| g.read());
                // Virtual adapters repeat the same traffic, so take the busiest one.
                let top = |f: fn(&sysinfo::NetworkData) -> u64| (nets.values().map(f).max().unwrap_or(0) as f64 / secs) as u64;
                last.down = top(|n| n.received());
                last.up = top(|n| n.transmitted());
                hist.push_back([last.cpu, last.ram, last.gpu.unwrap_or(0)]);
                if hist.len() > 60 {
                    hist.pop_front();
                }
            }
            last.net = net();
            last.media = media(&mgr);
            last.volume = system::volume();
            push(&app, &last);

            if TASKS.load(Relaxed) {
                let raw = processes(&mut sys);
                let open: HashSet<String> = app.state::<Shared>().lock().unwrap().open_exes.clone();
                let mut tasks = group(&raw, &open, sys.cpus().len() as f32);
                for t in &mut tasks {
                    let exe = t.id.trim_start_matches("exe:").to_string();
                    if !exe.contains('\\') {
                        continue;
                    }
                    let n = names.entry(t.id.clone()).or_insert_with(|| {
                        let id = apps::Ident { exe, ..Default::default() };
                        search::shell(move || apps::target_for(&id).1).flatten().unwrap_or_default()
                    });
                    if !n.is_empty() {
                        t.name = n.clone();
                    }
                }
                app.state::<Shared>().lock().unwrap().tasks = tasks.iter().map(|t| t.id.clone()).collect();
                let _ = app.emit_to("stage", "tasks", serde_json::json!({ "tasks": tasks, "history": hist }));
            }
        }
    });
}

fn push(app: &AppHandle, v: &Vitals) {
    let mut l = LATEST.lock().unwrap();
    if l.as_ref() != Some(v) {
        *l = Some(v.clone());
        crate::layout::tell(app, if HOME.load(Relaxed) { &["bar", "panel", "stage", "home"] } else { &["bar", "panel", "stage"] }, "vitals", v.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gpu_sum() {
        let v = [("pid_1_luid_a_eng_0", 20.0), ("pid_2_luid_a_eng_0", 30.4), ("pid_1_luid_a_eng_1", 45.0)];
        assert_eq!(busiest(v.iter().map(|x| (x.0.to_string(), x.1))), 50);
        assert_eq!(busiest(std::iter::empty()), 0);
    }
    #[test]
    fn grouping() {
        let r = |pid, name: &str, exe: &str, cpu| Raw { pid, name: name.into(), exe: exe.into(), cpu, mem: 10 };
        let open = HashSet::from(["c:\\chrome.exe".to_string()]);
        let g = group(&[r(1, "chrome.exe", "C:\\chrome.exe", 80.0), r(2, "chrome.exe", "C:\\Chrome.exe", 40.0), r(4, "System", "", 1.0), r(0, "Idle", "", 700.0)], &open, 8.0);
        assert_eq!(g.len(), 2);
        assert_eq!((g[0].count, g[0].cpu, g[0].mem, g[0].app, g[0].locked), (2, 15.0, 20, true, false));
        assert!(g[1].locked && !g[1].app);
    }
}
