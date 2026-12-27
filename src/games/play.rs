//! Starting games and keeping count of the hours, whoever started them.
use super::{change, now, with, Game, Run};
use crate::apps;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};

struct Session {
    id: String,
    /// Started from the launcher, so that's where to go back to, on this monitor.
    from: Option<usize>,
    since: Instant,
    seen: bool,
    last: Instant,
    owed: f64,
}
static NOW: Mutex<Vec<Session>> = Mutex::new(vec![]);
/// Programs of games that are running, lowercase.
static EXES: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub fn now_playing() -> Vec<Value> {
    NOW.lock().unwrap().iter().map(|s| json!({ "id": s.id, "seen": s.seen })).collect()
}
fn tell(id: &str, name: &str, what: &str) {
    if let Some(a) = super::APP.get() {
        let _ = a.emit("game", json!({ "id": id, "name": name, "what": what }));
        super::tell(a);
    }
}
/// Is one of your games the window in front?
pub fn in_front() -> bool {
    let h = crate::engine::FRONT.load(std::sync::atomic::Ordering::Relaxed);
    let mut pid = 0;
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow(), Some(&mut pid)) };
    if h == 0 || pid == std::process::id() {
        return false;
    }
    let Some(exe) = apps::exe_path(pid) else { return false };
    EXES.lock().unwrap().as_ref().is_some_and(|e| e.contains(&exe.to_lowercase()))
}

/// Fills in an emulator's options for one game.
pub fn options(args: &str, rom: &str, core: Option<&str>) -> String {
    let p = Path::new(rom);
    let part = |s: Option<&std::ffi::OsStr>| s.map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = part(p.file_stem());
    let stem = if stem.contains(' ') { format!("\"{stem}\"") } else { stem };
    let line = args.replace("{core}", core.unwrap_or("")).replace("{dir}", &part(p.parent().map(|d| d.as_os_str()))).replace("{stem}", &stem);
    if line.contains("{rom}") || args.contains("{stem}") { line.replace("{rom}", rom) } else { format!("{line} \"{rom}\"").trim().to_string() }
}
fn target(g: &Game, disc: usize) -> Result<apps::Target, String> {
    Ok(match &g.run {
        Run::Uri(u) => apps::Target::Path(u.clone()),
        Run::App(a) => apps::Target::Path(format!("shell:AppsFolder\\{a}")),
        Run::Exe { path, args } => {
            if !Path::new(path).is_file() {
                return Err("The game isn't where it was. It may have been moved or uninstalled.".into());
            }
            apps::Target::Run(path.clone(), args.clone())
        }
        Run::Rom(p) => {
            let p = g.discs.get(disc).unwrap_or(p);
            if !Path::new(p).is_file() {
                return Err("The game's file isn't there any more.".into());
            }
            let s = with(|l| l.shelf(&g.shelf).cloned()).unwrap_or_default();
            if s.player.is_empty() || !Path::new(&s.player).is_file() {
                return Err(format!("{} needs an emulator first. Choose one in its options.", s.name));
            }
            let core = super::systems::system(&s.system).and_then(|y| super::core(&s.player, y));
            if s.args.contains("{core}") && core.is_none() {
                return Err(format!("RetroArch has no core for {} yet. Get one in RetroArch under Load Core.", s.name));
            }
            apps::Target::Run(s.player.clone(), options(&s.args, p, core.as_deref()))
        }
    })
}
pub fn start(id: &str, disc: usize, from: Option<usize>) -> Result<(), String> {
    let g = with(|l| l.game(id).cloned()).ok_or("That game isn't in your library any more.")?;
    let t = target(&g, disc)?;
    crate::log!("games", "starting {}", g.name);
    if !NOW.lock().unwrap().iter().any(|s| s.id == g.id && s.seen) {
        let mut n = NOW.lock().unwrap();
        n.retain(|s| s.id != g.id);
        n.push(Session { id: g.id.clone(), from, since: Instant::now(), seen: false, last: Instant::now(), owed: 0.0 });
    }
    apps::launch(t);
    change(|l| if let Some(g) = l.game(id) { g.last = now() });
    tell(&g.id, &g.name, "starting");
    Ok(())
}

/// Which programs belong to which game.
struct Watch {
    id: String,
    dir: String,
    exe: String,
    path: String,
    emulated: bool,
}
fn watches() -> Vec<Watch> {
    with(|l| {
        let players: HashMap<String, String> = l.shelves.iter().map(|s| (s.id.clone(), s.player.to_lowercase())).collect();
        l.games.iter().filter(|g| !g.missing).map(|g| {
            let path = match &g.run {
                Run::Exe { path, .. } => path.to_lowercase(),
                Run::Rom(_) => players.get(&g.shelf).cloned().unwrap_or_default(),
                _ => String::new(),
            };
            Watch { id: g.id.clone(), dir: if g.dir.is_empty() { String::new() } else { format!("{}\\", g.dir) }, exe: g.exe.clone(), path, emulated: matches!(g.run, Run::Rom(_)) }
        }).collect()
    })
}
/// Things in a game's folder that go on running without it.
fn helper(exe: &str) -> bool {
    let f = exe.rsplit('\\').next().unwrap_or(exe);
    ["crash", "report", "unins", "updater", "service", "overlay", "helper", "redist", "setup", "launcher.exe", "eadesktop"].iter().any(|w| f.contains(w))
}
/// The programs of one game among everything that's running.
fn running<'a>(w: &Watch, all: &'a HashSet<String>, started: bool) -> Vec<&'a String> {
    if w.emulated {
        // An emulator by itself could be playing anything, so only ones started from here count.
        return all.iter().filter(|e| started && !w.path.is_empty() && **e == w.path).collect();
    }
    all.iter().filter(|e| (!w.dir.is_empty() && e.starts_with(&w.dir) && !helper(e)) || (!w.path.is_empty() && **e == w.path) || (w.exe.len() > 4 && !w.dir.is_empty() && e.contains("\\windowsapps\\") && e.ends_with(&format!("\\{}", w.exe)))).collect()
}
/// Every program running now. Paths are remembered by process, so each is only looked up once.
fn programs(seen: &mut HashMap<u32, String>) -> HashSet<String> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut pids = HashSet::new();
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return HashSet::new() };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(s, &mut e).is_ok();
        while ok {
            pids.insert(e.th32ProcessID);
            ok = Process32NextW(s, &mut e).is_ok();
        }
        let _ = windows::Win32::Foundation::CloseHandle(s);
    }
    seen.retain(|p, _| pids.contains(p));
    for p in pids {
        seen.entry(p).or_insert_with(|| apps::exe_path(p).unwrap_or_default().to_lowercase());
    }
    seen.values().filter(|p| !p.is_empty()).cloned().collect()
}
pub fn spawn() {
    std::thread::spawn(|| {
        let (mut paths, mut list, mut stamp, mut saved) = (HashMap::new(), watches(), Instant::now(), Instant::now());
        loop {
            let waiting = NOW.lock().unwrap().iter().any(|s| !s.seen);
            std::thread::sleep(Duration::from_secs(if waiting { 2 } else { 6 }));
            if crate::QUITTING.load(std::sync::atomic::Ordering::Relaxed) {
                settle();
                return;
            }
            if stamp.elapsed() > Duration::from_secs(20) || waiting {
                (list, stamp) = (watches(), Instant::now());
            }
            step(&list, &programs(&mut paths));
            if saved.elapsed() > Duration::from_secs(300) {
                saved = Instant::now();
                settle();
            }
        }
    });
}
/// Writes the time so far into the library, so a power cut loses minutes at most.
fn settle() {
    let owed: Vec<(String, u64)> = NOW.lock().unwrap().iter_mut().filter(|s| s.owed >= 1.0).map(|s| { let n = s.owed as u64; s.owed -= n as f64; (s.id.clone(), n) }).collect();
    if !owed.is_empty() {
        with(|l| for (id, n) in &owed {
            if let Some(g) = l.game(id) {
                g.secs += n;
                g.last = now();
            }
        });
        super::save_now();
    }
}
fn step(list: &[Watch], all: &HashSet<String>) {
    let mut exes = HashSet::new();
    let (mut began, mut ended) = (vec![], vec![]);
    {
        let mut n = NOW.lock().unwrap();
        for w in list {
            let at = n.iter().position(|s| s.id == w.id);
            let on = running(w, all, at.is_some());
            if on.is_empty() {
                continue;
            }
            exes.extend(on.into_iter().cloned());
            let i = at.unwrap_or_else(|| {
                n.push(Session { id: w.id.clone(), from: None, since: Instant::now(), seen: false, last: Instant::now(), owed: 0.0 });
                n.len() - 1
            });
            let s = &mut n[i];
            if !s.seen {
                s.seen = true;
                began.push(s.id.clone());
            } else {
                // Sleep doesn't count as playing.
                s.owed += s.last.elapsed().as_secs_f64().min(30.0);
            }
            s.last = Instant::now();
        }
        n.retain_mut(|s| {
            // Gone for a while, not just between a launcher and the game itself.
            let quiet = s.last.elapsed();
            let over = if s.seen { quiet > Duration::from_secs(9) } else { s.since.elapsed() > Duration::from_secs(150) };
            if over {
                ended.push((s.id.clone(), s.owed as u64, s.from, s.seen));
            }
            !over
        });
    }
    *EXES.lock().unwrap() = Some(exes);
    for id in began {
        let name = change(|l| l.game(&id).map(|g| { (g.plays, g.last) = (g.plays + 1, now()); g.name.clone() })).unwrap_or_default();
        crate::log!("games", "{name} is running");
        tell(&id, &name, "running");
    }
    for (id, secs, from, seen) in ended {
        let name = change(|l| l.game(&id).map(|g| { g.secs += secs; if seen { g.last = now() } g.name.clone() })).unwrap_or_default();
        crate::log!("games", "{name} ended, {}", if seen { "after playing" } else { "without being seen running" });
        super::save_now();
        super::trophies::stale();
        tell(&id, &name, "ended");
        let (Some(app), Some(mon), true) = (super::APP.get(), from, seen) else { continue };
        if app.state::<crate::Shared>().lock().unwrap().config.games.come_back {
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(900));
                // Not if you've already moved on to something else fullscreen.
                if !crate::vitals::PAUSED.load(std::sync::atomic::Ordering::Relaxed) {
                    crate::stage::come_back(&app, "games", mon);
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn emulator_lines() {
        assert_eq!(options("-batch -- \"{rom}\"", "D:\\R\\A B.cue", None), "-batch -- \"D:\\R\\A B.cue\"");
        assert_eq!(options("-L \"{core}\" \"{rom}\"", "D:\\a.sfc", Some("C:\\RA\\cores\\snes9x_libretro.dll")), "-L \"C:\\RA\\cores\\snes9x_libretro.dll\" \"D:\\a.sfc\"");
        assert_eq!(options("-rompath \"{dir}\" {stem}", "D:\\arcade\\mslug.zip", None), "-rompath \"D:\\arcade\" mslug");
        assert_eq!(options("--full", "D:\\a.sfc", None), "--full \"D:\\a.sfc\""); // left out by hand
    }
    #[test]
    fn telling_games_apart() {
        let w = |dir: &str, exe: &str, path: &str, emulated| Watch { id: "x".into(), dir: dir.into(), exe: exe.into(), path: path.into(), emulated };
        let all: HashSet<String> = ["d:\\steam\\common\\hades\\x64\\hades.exe", "d:\\steam\\common\\hades 2\\crashhandler.exe", "c:\\emu\\pcsx2-qt.exe", "c:\\program files\\windowsapps\\a.b_1\\racer.exe"].map(String::from).into();
        assert_eq!(running(&w("d:\\steam\\common\\hades\\", "", "", false), &all, false).len(), 1);
        assert!(running(&w("d:\\steam\\common\\hades 2\\", "", "", false), &all, false).is_empty());
        assert!(running(&w("", "", "c:\\emu\\pcsx2-qt.exe", true), &all, false).is_empty() && running(&w("", "", "c:\\emu\\pcsx2-qt.exe", true), &all, true).len() == 1);
        assert_eq!(running(&w("d:\\xboxgames\\racer\\content\\", "racer.exe", "", false), &all, false).len(), 1);
    }
    #[test]
    fn sees_programs() {
        assert!(!programs(&mut HashMap::new()).is_empty());
    }
}
