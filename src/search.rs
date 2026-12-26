//! What Start lists and what Search looks through: apps, files by name, and settings.
use crate::{apps, config};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::*};
use std::sync::{mpsc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct App {
    pub id: String,
    pub name: String,
}
struct File {
    path: Box<str>,
    /// Where the file name starts in `path`.
    at: u32,
    dir: bool,
}
#[derive(Serialize, Clone, Debug)]
pub struct Hit {
    pub id: String,
    pub name: String,
    pub sub: String,
}
#[derive(Serialize, Default)]
pub struct Results {
    pub apps: Vec<Hit>,
    pub files: Vec<Hit>,
    pub folders: Vec<Hit>,
    pub settings: Vec<Hit>,
}

static APPS: RwLock<Vec<App>> = RwLock::new(vec![]);
static FILES: RwLock<Vec<File>> = RwLock::new(vec![]);
static BUSY: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<Option<Instant>> = Mutex::new(None);
const MAX_FILES: usize = 250_000;

const SETTINGS: &[(&str, &str, &str)] = &[
    ("Display", "display", "screen monitor resolution brightness scale"),
    ("Sound", "sound", "audio volume speaker microphone output"),
    ("Notifications", "notifications", "alerts focus"),
    ("Power and battery", "powersleep", "sleep energy"),
    ("Storage", "storagesense", "disk space drive"),
    ("Multitasking", "multitasking", "snap windows desktops"),
    ("About this PC", "about", "system specs name version"),
    ("Bluetooth and devices", "bluetooth", "headphones pair"),
    ("Printers", "printers", "scanner"),
    ("Mouse", "mousetouchpad", "pointer cursor speed"),
    ("Keyboard", "keyboard", "typing"),
    ("Wi-Fi", "network-wifi", "internet wireless"),
    ("Ethernet", "network-ethernet", "internet wired"),
    ("VPN", "network-vpn", "private network"),
    ("Background", "personalization-background", "wallpaper desktop"),
    ("Colors", "colors", "dark mode accent light"),
    ("Themes", "themes", "look"),
    ("Lock screen", "lockscreen", ""),
    ("Fonts", "fonts", "typeface"),
    ("Installed apps", "appsfeatures", "uninstall remove programs"),
    ("Default apps", "defaultapps", "browser open with"),
    ("Startup apps", "startupapps", "boot launch"),
    ("Your account", "yourinfo", "user picture"),
    ("Sign-in options", "signinoptions", "password pin hello"),
    ("Date and time", "dateandtime", "clock timezone"),
    ("Language", "regionlanguage", "region keyboard"),
    ("Game Mode", "gaming-gamemode", "gaming xbox"),
    ("Graphics", "display-advancedgraphics", "gpu"),
    ("Accessibility", "easeofaccess-display", "text size contrast"),
    ("Privacy", "privacy", "permissions camera microphone location"),
    ("Windows Update", "windowsupdate", "updates patch"),
    ("Troubleshoot", "troubleshoot", "fix problems"),
];

// ---------- threads for shell work ----------

type Job = Box<dyn FnOnce() + Send>;
/// Runs shell calls on one of a few COM threads and hands back the answer. More than one,
/// so a folder of slow thumbnails doesn't hold up everything else.
pub fn shell<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    static Q: OnceLock<Vec<Mutex<mpsc::Sender<Job>>>> = OnceLock::new();
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let q = Q.get_or_init(|| {
        (0..3)
            .map(|_| {
                let (tx, rx) = mpsc::channel::<Job>();
                std::thread::spawn(move || {
                    unsafe {
                        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    }
                    for j in rx {
                        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(j));
                    }
                });
                Mutex::new(tx)
            })
            .collect()
    });
    let (tx, rx) = mpsc::channel();
    let i = NEXT.fetch_add(1, Relaxed) % q.len();
    q[i].lock().unwrap().send(Box::new(move || drop(tx.send(f())))).ok()?;
    rx.recv_timeout(Duration::from_secs(20)).ok()
}

// ---------- matching ----------

/// 0 is no match. `name` and `q` are already lowercase.
pub fn score(name: &str, q: &str) -> u32 {
    if q.is_empty() {
        return 0;
    }
    let short = 20u32.saturating_sub(name.chars().count() as u32 / 3);
    if name == q {
        return 200;
    }
    if name.starts_with(q) {
        return 150 + short;
    }
    let words = || name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    if words().any(|w| w.starts_with(q)) {
        return 110 + short;
    }
    let initials: String = words().filter_map(|w| w.chars().next()).collect();
    if q.len() > 1 && initials.starts_with(q) {
        return 95;
    }
    if name.contains(q) {
        return 60 + short;
    }
    let mut parts = q.split_whitespace();
    if q.contains(' ') && parts.all(|p| name.contains(p)) {
        return 40 + short;
    }
    0
}

fn top<T>(it: impl Iterator<Item = (u32, T)>, n: usize) -> Vec<T> {
    let mut v: Vec<(u32, T)> = it.filter(|x| x.0 > 0).collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().take(n).map(|x| x.1).collect()
}

pub fn query(q: &str) -> Results {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return Results::default();
    }
    let apps = APPS.read().unwrap();
    let files = FILES.read().unwrap();
    let find = |dirs: bool, n: usize| {
        let hits = files.iter().enumerate().filter(|(_, f)| f.dir == dirs);
        top(hits.map(|(i, f)| (score(&f.path[f.at as usize..].to_lowercase(), &q), i)), n)
            .into_iter()
            .map(|i| {
                let f = &files[i];
                Hit {
                    id: format!("file:{}", f.path),
                    name: f.path[f.at as usize..].into(),
                    sub: f.path[..f.at as usize].trim_end_matches('\\').into(),
                }
            })
            .collect()
    };
    Results {
        apps: top(apps.iter().map(|a| (score(&a.name.to_lowercase(), &q), a)), 12)
            .into_iter()
            .map(|a| Hit { id: a.id.clone(), name: a.name.clone(), sub: String::new() })
            .collect(),
        files: find(false, 14),
        folders: find(true, 6),
        settings: top(
            SETTINGS.iter().map(|s| {
                let k = s.2.split(' ').any(|w| q.len() > 2 && w.starts_with(&q)) as u32 * 50;
                (score(&s.0.to_lowercase(), &q).max(k), s)
            }),
            5,
        )
        .into_iter()
        .map(|s| Hit { id: format!("set:{}", s.1), name: s.0.into(), sub: "Settings".into() })
        .collect(),
    }
}

pub fn all_apps() -> Vec<App> {
    APPS.read().unwrap().clone()
}

/// Turns an id from the interface back into something to open. Only things that are
/// really in the lists count.
pub fn target(id: &str) -> Option<apps::Target> {
    let (kind, v) = id.split_once(':')?;
    let ok = match kind {
        "app" => APPS.read().unwrap().iter().any(|a| a.id == id),
        "file" => FILES.read().unwrap().iter().any(|f| *f.path == *v),
        "set" => SETTINGS.iter().any(|s| s.1 == v),
        _ => false,
    };
    ok.then(|| {
        apps::Target::Path(match kind {
            "app" => format!("shell:AppsFolder\\{v}"),
            "set" => format!("ms-settings:{v}"),
            _ => v.to_string(),
        })
    })
}

/// Percent-encodes a web search.
pub fn encode(q: &str) -> String {
    q.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

// ---------- building the lists ----------

fn list_apps() -> Vec<App> {
    let mut out: Vec<App> = vec![];
    unsafe {
        let Ok(folder) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) else { return out };
        let Ok(en) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return out };
        loop {
            let mut one = [None];
            if en.Next(&mut one, None).is_err() {
                break;
            }
            let Some(it) = one[0].take() else { break };
            let name = it.GetDisplayName(SIGDN_NORMALDISPLAY).map(|p| apps::take(p)).unwrap_or_default();
            let id = it.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).map(|p| apps::take(p)).unwrap_or_default();
            let l = name.to_lowercase();
            let junk = ["uninstall", "readme", "release notes", "documentation"].iter().any(|j| l.contains(j));
            if !name.is_empty() && !id.is_empty() && !junk && !id.starts_with("http") {
                out.push(App { id: format!("app:{id}"), name });
            }
        }
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    out.dedup_by(|a, b| a.id == b.id);
    out
}

fn skip(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with(['.', '$', '~'])
        || matches!(
            n.as_str(),
            "node_modules" | "target" | "__pycache__" | "appdata" | "windows" | "program files" | "program files (x86)"
                | "programdata" | "steamlibrary" | "system volume information" | "recovery" | "desktop.ini" | "thumbs.db"
        )
}

/// Names only. Files are never opened, so cloud files are never downloaded.
fn walk(root: &Path, depth: usize, out: &mut Vec<File>, limit: usize) {
    let mut queue = std::collections::VecDeque::from([(root.to_path_buf(), 0)]);
    let mut n = 0u32;
    while let Some((dir, d)) = queue.pop_front() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if out.len() >= limit || crate::QUITTING.load(Relaxed) {
                return;
            }
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(t) = e.file_type() else { continue };
            if skip(&name) || t.is_symlink() {
                continue;
            }
            let p = e.path().to_string_lossy().to_string();
            out.push(File { at: (p.len() - name.len()) as u32, path: p.into(), dir: t.is_dir() });
            if t.is_dir() && d < depth {
                queue.push_back((e.path(), d + 1));
            }
        }
        n += 1;
        if n % 64 == 0 {
            std::thread::sleep(Duration::from_millis(5)); // stay out of the way
        }
    }
}

fn roots(extra: &[String]) -> Vec<(PathBuf, usize)> {
    let mut v: Vec<(PathBuf, usize)> = vec![];
    unsafe {
        for f in [
            &FOLDERID_Desktop, &FOLDERID_Documents, &FOLDERID_Downloads, &FOLDERID_Pictures, &FOLDERID_Videos, &FOLDERID_Music,
        ] {
            if let Ok(p) = SHGetKnownFolderPath(f, KF_FLAG_DEFAULT, None) {
                v.push((apps::take(p).into(), 8));
            }
        }
    }
    v.extend(extra.iter().map(|e| (PathBuf::from(e), 8)));
    let sys = std::env::var("SystemDrive").unwrap_or("C:".into()).to_uppercase();
    for c in b'A'..=b'Z' {
        let root = format!("{}:\\", c as char);
        let w: Vec<u16> = root.encode_utf16().chain([0]).collect();
        let fixed = unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(PCWSTR(w.as_ptr())) } == 3;
        if fixed && !root.starts_with(&sys) {
            v.push((root.into(), 5));
        }
    }
    let mut seen = std::collections::HashSet::new();
    v.retain(|p| p.0.is_dir() && seen.insert(p.0.to_string_lossy().to_lowercase()));
    v
}

/// Rebuilds in the background if the lists are old.
/// The list of files is out of date: the next refresh looks again.
pub fn forget() {
    *LAST.lock().unwrap() = None;
}
pub fn refresh(cfg: &config::Config) {
    if BUSY.swap(true, AcqRel) {
        return;
    }
    let extra = cfg.search_folders.clone();
    std::thread::spawn(move || {
        if let Some(a) = shell(list_apps) {
            if !a.is_empty() {
                *APPS.write().unwrap() = a;
            }
        }
        let stale = LAST.lock().unwrap().is_none_or(|t| t.elapsed() > Duration::from_secs(600));
        if stale {
            let mut files = vec![];
            for (r, d) in roots(&extra) {
                walk(&r, d, &mut files, MAX_FILES);
            }
            // Overlapping folders list things twice.
            files.sort_unstable_by(|a, b| a.path.cmp(&b.path));
            files.dedup_by(|a, b| a.path == b.path);
            *FILES.write().unwrap() = files;
            *LAST.lock().unwrap() = Some(Instant::now());
        }
        BUSY.store(false, Release);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranking() {
        let s = |n: &str, q: &str| score(n, q);
        assert!(s("steam", "steam") > s("steam link", "steam"));
        assert!(s("discord", "dis") > s("my discord", "dis"));
        assert!(s("fl studio 2025", "studio") > s("mystudio", "studio"));
        assert!(s("visual studio code", "vsc") > 0);
        assert!(s("my beam cars", "beam cars") > 0);
        assert!(s("cars and beam", "beam cars") > 0);
        assert_eq!(s("steam", "zzz"), 0);
        assert_eq!(s("steam", ""), 0);
    }
    #[test]
    fn walks_and_finds() {
        let d = std::env::temp_dir().join("frosty-test");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("node_modules")).unwrap();
        std::fs::create_dir_all(d.join("Beam Maps")).unwrap();
        std::fs::write(d.join("node_modules/hidden.txt"), "").unwrap();
        std::fs::write(d.join("Beam Maps/Track One.zip"), "").unwrap();
        let mut f = vec![];
        walk(&d, 4, &mut f, 100);
        assert_eq!(f.len(), 2);
        *FILES.write().unwrap() = f;
        let r = query("track");
        assert_eq!(r.files[0].name, "Track One.zip");
        assert!(target(&r.files[0].id).is_some());
        assert!(target("file:C:\\Windows\\notepad.exe").is_none());
        assert_eq!(query("beam").folders.len(), 1);
        assert_eq!(query("wallpaper").settings[0].name, "Background");
        assert_eq!(encode("a b&c"), "a%20b%26c");
    }
}
