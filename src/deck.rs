//! Stream Deck. A small plugin runs inside Elgato's own app and talks with Frosty over two
//! pipes that only your Windows account can open: one for what the keys show, one for what
//! they do. Nothing listens until you turn it on, and nothing goes over the network.
use crate::{audio, config, games, stage, system, vitals, Shared};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::FromRawHandle;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use windows::core::HSTRING;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;

const PLUGIN: &[u8] = include_bytes!("../deck/FrostyFE.streamDeckPlugin");
const FOLDER: &str = "com.frostyfe.deck.sdPlugin";

static ON: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
static WAKE: OnceLock<Mutex<mpsc::Sender<()>>> = OnceLock::new();
/// Everyone who's listening. Each has a thread of its own, so a slow one holds up nobody.
static EARS: Mutex<Vec<mpsc::Sender<String>>> = Mutex::new(vec![]);
/// The Stream Decks the plugin told us about.
static FOUND: Mutex<Value> = Mutex::new(Value::Null);

/// Something the keys may be showing has changed.
pub fn changed() {
    if ON.load(Relaxed) {
        if let Some(w) = WAKE.get() {
            let _ = w.lock().unwrap().send(());
        }
    }
}
fn linked() -> bool {
    !EARS.lock().unwrap().is_empty()
}
fn say(v: &Value) {
    let line = format!("{v}\n");
    EARS.lock().unwrap().retain(|e| e.send(line.clone()).is_ok());
}

/// Follows the setting.
pub fn apply(app: &AppHandle) {
    let on = app.state::<Shared>().lock().unwrap().config.deck.on;
    ON.store(on, Relaxed);
    audio::DECK.store(on && linked(), Relaxed);
    if !on {
        EARS.lock().unwrap().clear();
        *FOUND.lock().unwrap() = Value::Null;
        return;
    }
    if !STARTED.swap(true, AcqRel) {
        let (tx, rx) = mpsc::channel();
        let _ = WAKE.set(Mutex::new(tx));
        let a = app.clone();
        std::thread::spawn(move || pump(&a, rx));
        std::thread::spawn(|| wait("\\\\.\\pipe\\FrostyFE-keys", |f| std::thread::spawn(move || show(f))));
        let a = app.clone();
        std::thread::spawn(move || wait("\\\\.\\pipe\\FrostyFE-press", move |f| { let a = a.clone(); std::thread::spawn(move || hear(&a, f)) }));
    }
    changed();
}

// ---------- the pipes ----------

fn wait<T>(name: &str, each: impl Fn(File) -> T) {
    let mut first = true;
    loop {
        let Some(f) = open(name, first) else {
            crate::log!("WARN", "the Stream Deck link couldn't open");
            return;
        };
        first = false;
        if ON.load(Relaxed) {
            each(f);
        }
    }
}
/// Waits for the plugin to connect. Your account, Windows and administrators only, and never
/// from another PC.
fn open(name: &str, first: bool) -> Option<File> {
    unsafe {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(windows::core::w!("D:P(A;;GA;;;OW)(A;;GA;;;SY)(A;;GA;;;BA)"), SDDL_REVISION_1, &mut sd, None).ok()?;
        let sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
        let how = PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { FILE_FLAGS_AND_ATTRIBUTES(0) };
        let h = CreateNamedPipeW(&HSTRING::from(name), how, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 4, 1 << 16, 1 << 16, 0, Some(&sa));
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        if h.is_invalid() {
            return None;
        }
        if ConnectNamedPipe(h, None).is_err() && GetLastError() != ERROR_PIPE_CONNECTED {
            let _ = CloseHandle(h);
            std::thread::sleep(Duration::from_millis(500));
            return open(name, false);
        }
        Some(File::from_raw_handle(h.0))
    }
}
fn show(mut f: File) {
    let (tx, rx) = mpsc::channel::<String>();
    EARS.lock().unwrap().push(tx);
    crate::log!("deck", "Stream Deck connected");
    audio::DECK.store(true, Relaxed);
    audio::send(audio::Cmd::Again);
    FRESH.store(true, Relaxed);
    changed();
    for line in rx {
        if f.write_all(line.as_bytes()).is_err() {
            break;
        }
    }
    // Its place in the list goes the next time something is said.
    crate::log!("deck", "Stream Deck disconnected");
}
fn hear(app: &AppHandle, f: File) {
    let mut r = BufReader::new(f);
    let mut line = String::new();
    while ON.load(Relaxed) {
        line.clear();
        match (&mut r).take(8192).read_line(&mut line) {
            Ok(n) if n > 0 => {}
            _ => break,
        }
        if let Ok(v) = serde_json::from_str::<Value>(&line) {
            act(app, &v);
        }
    }
    say(&json!({ "t": "ping" })); // finds out who's gone
    if !linked() {
        audio::DECK.store(false, Relaxed);
        *FOUND.lock().unwrap() = Value::Null;
        let _ = app.emit("deck", state());
    }
}

// ---------- what the keys show ----------

static FRESH: AtomicBool = AtomicBool::new(false);
fn pump(app: &AppHandle, rx: mpsc::Receiver<()>) {
    let mut sent: HashMap<&'static str, Value> = HashMap::new();
    loop {
        // Changes come right away; numbers are looked at once a second.
        let _ = rx.recv_timeout(Duration::from_millis(if linked() { 1000 } else { 20_000 }));
        while rx.try_recv().is_ok() {}
        if !ON.load(Relaxed) || !linked() {
            continue;
        }
        if FRESH.swap(false, Relaxed) {
            sent.clear();
        }
        for (k, v) in picture(app) {
            if sent.get(k) != Some(&v) {
                let mut line = v.clone();
                line["t"] = k.into();
                say(&line);
                sent.insert(k, v);
            }
        }
        std::thread::sleep(Duration::from_millis(60)); // a burst of changes is one change
    }
}
fn picture(app: &AppHandle) -> Vec<(&'static str, Value)> {
    let (look, model) = {
        let st = app.state::<Shared>();
        let s = st.lock().unwrap();
        (s.look(), s.config.deck.model.clone())
    };
    let v = vitals::LATEST.lock().unwrap().clone().unwrap_or_default();
    let m = audio::latest();
    let apps: Vec<Value> = m["apps"].as_array().map(|l| l.iter().map(|a| json!({ "key": a["key"], "name": a["name"], "vol": a["vol"], "muted": a["muted"], "playing": a["playing"], "eq": a["eq"], "preset": a["preset"], "can": a["can"] })).collect()).unwrap_or_default();
    let recent: Vec<Value> = games::recent(24).iter().map(|g| json!({ "id": g["id"], "name": g["name"], "secs": g["secs"], "cover": g["cover"] != "" })).collect();
    let favs: Vec<Value> = games::with(|l| l.games.iter().filter(|g| g.fav && !g.hidden && !g.missing).take(24).map(|g| json!({ "id": g.id, "name": g.name, "secs": g.secs, "cover": !g.cover.is_empty() })).collect());
    vec![
        ("look", json!({ "accent": look["theme"]["accent"], "warm": look["theme"]["warm"], "model": model, "version": env!("CARGO_PKG_VERSION"), "exe": std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_default() })),
        ("vitals", json!({ "cpu": v.cpu, "ram": v.ram, "gpu": v.gpu, "down": v.down, "up": v.up })),
        ("media", json!({ "now": v.media })),
        ("mixer", json!({ "master": m["master"], "mic": m["mic"], "apps": apps, "outs": m["outs"], "presets": presets(app) })),
        ("games", json!({ "recent": recent, "favs": favs, "playing": games::play::now_playing() })),
    ]
}
fn presets(app: &AppHandle) -> Vec<String> {
    app.state::<Shared>().lock().unwrap().config.audio.presets.iter().map(|p| p.preset.clone()).collect()
}

/// A small square picture for a key.
fn image(app: &AppHandle, id: &str) -> Option<String> {
    use base64::Engine;
    if id == "art" {
        return square(&vitals::cover().split_once(',').and_then(|x| base64::engine::general_purpose::STANDARD.decode(x.1).ok())?);
    }
    if let Some(g) = id.strip_prefix("game:") {
        let cover = games::with(|l| l.game(g).map(|g| g.cover.clone())).filter(|c| !c.is_empty())?;
        return square(&games::pics::serve(&cover)?.0);
    }
    let icon = tauri::async_runtime::block_on(crate::icon(app.clone(), id.into()));
    (!icon.is_empty()).then_some(icon)
}
fn square(b: &[u8]) -> Option<String> {
    use base64::Engine;
    let b = b.to_vec();
    let out = crate::search::shell(move || games::pics::square(&b, 144)).flatten()?;
    Some(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(out)))
}

// ---------- what the keys do ----------

fn act(app: &AppHandle, v: &Value) {
    let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    let what = s("do");
    if !["pic", "vol"].contains(&what.as_str()) {
        crate::log!("deck", "{what} {}", s("page") + &s("what"));
    }
    match what.as_str() {
        "hello" => {
            *FOUND.lock().unwrap() = v["devices"].clone();
            let _ = app.emit("deck", state());
        }
        "open" => match s("page").as_str() {
            "mixer" => mixer(app),
            p if ["start", "games", "files", "search", "tasks", "settings"].contains(&p) => stage::open(app, p, None),
            _ => {}
        },
        "cleanup" | "surprise" => {
            stage::come_back(app, if what == "surprise" { "games" } else { "tasks" }, crate::screens::at_cursor());
            let (a, w) = (app.clone(), what.clone());
            std::thread::spawn(move || {
                std::thread::sleep(config::paced(450));
                let _ = a.emit_to("stage", "do", w);
            });
        }
        "game" => {
            if let Err(e) = games::play::start(&s("id"), 0, None) {
                crate::log!("deck", "{e}");
            }
        }
        "media" if ["toggle", "next", "prev"].contains(&s("what").as_str()) => vitals::send(vitals::Msg::Media(s("what"))),
        "vol" => {
            let key = s("key");
            let now = level(&key);
            let to = v["to"].as_f64().or_else(|| Some(now? + v["by"].as_f64()?));
            if let Some(n) = to.filter(|n| n.is_finite()) {
                bump(&key, n.clamp(0.0, 100.0));
                audio::send(audio::Cmd::Vol(key, (n.clamp(0.0, 100.0) / 100.0) as f32));
                audio::send(audio::Cmd::Again);
            }
        }
        "mute" => audio::send(audio::Cmd::Mute(s("key"), v["on"].as_bool())),
        "output" => {
            let outs = audio::latest()["outs"].as_array().cloned().unwrap_or_default();
            let at = outs.iter().position(|o| o["on"] == true).unwrap_or(0);
            let next = if s("id").is_empty() { outs.get((at + 1) % outs.len().max(1)) } else { outs.iter().find(|o| o["id"] == v["id"]) };
            if let Some(id) = next.and_then(|o| o["id"].as_str()) {
                audio::send(audio::Cmd::Device(id.into()));
            }
        }
        "eq" => {
            let on = v["on"].as_bool();
            crate::eq_change(app, &s("key"), true, |e| e.on = on.unwrap_or(!e.on));
        }
        "power" if ["lock", "sleep"].contains(&s("what").as_str()) => system::power(&s("what")),
        "pic" => {
            let (a, id) = (app.clone(), s("id"));
            std::thread::spawn(move || say(&json!({ "t": "pic", "id": id, "data": image(&a, &id) })));
        }
        _ => {}
    }
}
/// A dial sends its clicks faster than the mixer looks again, so the last one is kept.
static LAST: Mutex<Option<(String, f64, std::time::Instant)>> = Mutex::new(None);
fn bump(key: &str, to: f64) {
    *LAST.lock().unwrap() = Some((key.into(), to, std::time::Instant::now()));
}
fn level(key: &str) -> Option<f64> {
    if let Some((k, v, t)) = LAST.lock().unwrap().as_ref() {
        if k == key && t.elapsed() < Duration::from_millis(1200) {
            return Some(*v);
        }
    }
    let m = audio::latest();
    match key {
        "master" | "mic" => m[key]["vol"].as_f64(),
        _ => m["apps"].as_array()?.iter().find(|a| a["key"] == key)?["vol"].as_f64(),
    }
}
/// The mixer on its own, in the middle of the bar on the screen the mouse is on.
pub fn mixer(app: &AppHandle) {
    let i = crate::screens::at_cursor();
    let Some(m) = crate::monitors::all().get(i).cloned() else { return };
    let r = m.rect;
    let side = { let st = app.state::<Shared>(); let e = st.lock().unwrap().config.bar.edge; matches!(e, config::Edge::Left | config::Edge::Right) };
    let mid = if side { r.bottom - r.top } else { r.right - r.left } as f64 / 2.0 / m.scale;
    stage::open_panel(app, &format!("bar-{i}"), "mixer", None, mid, None, None);
}

// ---------- setting it up ----------

fn elgato() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("Elgato").join("StreamDeck")).filter(|p| p.is_dir())
}
/// The plugin's version, inside Elgato's app.
fn installed() -> Option<String> {
    let b = std::fs::read(elgato()?.join("Plugins").join(FOLDER).join("manifest.json")).ok()?;
    serde_json::from_slice::<Value>(&b).ok()?["Version"].as_str().map(String::from)
}
pub fn state() -> Value {
    json!({ "app": elgato().is_some(), "plugin": installed(), "newest": VERSION, "linked": linked(), "found": *FOUND.lock().unwrap() })
}
pub const VERSION: &str = include_str!("../deck/version.txt");
/// Hands the plugin to Elgato's app, which asks you before adding it.
pub fn install() -> Result<(), String> {
    if elgato().is_none() {
        return Err("Install Elgato's Stream Deck app first, then try again.".into());
    }
    let to = config::dir().join("FrostyFE.streamDeckPlugin");
    std::fs::write(&to, PLUGIN).map_err(|_| "The plugin couldn't be saved.".to_string())?;
    crate::apps::launch(crate::apps::Target::Path(to.to_string_lossy().into()));
    crate::log!("deck", "handed the plugin to Elgato's app");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_ways_at_once() {
        ON.store(true, Relaxed);
        std::thread::spawn(|| {
            let f = open("\\\\.\\pipe\\FrostyFE-test", true).unwrap();
            show(f);
        });
        let mut c = None;
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(20));
            c = std::fs::OpenOptions::new().read(true).write(true).open("\\\\.\\pipe\\FrostyFE-test").ok();
            if c.is_some() {
                break;
            }
        }
        let mut r = BufReader::new(c.expect("connects"));
        while !linked() {
            std::thread::sleep(Duration::from_millis(5));
        }
        say(&json!({ "t": "look", "accent": "#a9d8ff" }));
        let mut l = String::new();
        r.read_line(&mut l).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&l).unwrap()["accent"], "#a9d8ff");
        // Gone: noticed the next time something is said.
        drop(r);
        for _ in 0..50 {
            say(&json!({ "t": "ping" }));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!linked());
        ON.store(false, Relaxed);
    }
    #[test]
    fn dials_add_up() {
        bump("master", 40.0);
        assert_eq!((level("master"), level("mic")), (Some(40.0), None));
    }
}
