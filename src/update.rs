//! Updates from GitHub. Frosty looks for a newer release by itself, downloads its installer
//! quietly and checks it arrived intact. It's installed the next time Frosty starts, or right
//! away from the snowflake menu: Frosty closes, the installer swaps the files and reopens it.
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const API: &str = "https://api.github.com";
const SETUP: &str = "FrostyFE-Setup.exe";
const LARGEST: u64 = 200_000_000;

/// What the menu shows. `step` is idle, busy, good, bad or ready (downloaded, not installed).
#[derive(Clone, Serialize, Debug, PartialEq)]
pub struct Status {
    step: &'static str,
    text: String,
    pct: Option<u32>,
}
static NOW: Mutex<Status> = Mutex::new(Status { step: "idle", text: String::new(), pct: None });
static BUSY: AtomicBool = AtomicBool::new(false);

fn say(app: &AppHandle, step: &'static str, text: &str, pct: Option<u32>) {
    let s = Status { step, text: text.into(), pct };
    *NOW.lock().unwrap() = s;
    let _ = app.emit("update", state());
}
pub fn state() -> Value {
    let s = NOW.lock().unwrap().clone();
    json!({ "version": VERSION, "step": s.step, "text": s.text, "pct": s.pct })
}

// ---------- GitHub ----------

/// Something that went wrong, in words for the menu.
type Fail = String;
fn other(s: &str) -> Fail {
    s.into()
}

struct Hub {
    api: String,
    repo: String,
    net: ureq::Agent,
}
#[derive(Debug, PartialEq)]
struct Release {
    version: String,
    url: String,
    size: u64,
    sha: String,
}
impl Hub {
    fn new(api: &str, repo: &str) -> Result<Self, Fail> {
        let tls = native_tls::TlsConnector::new().map_err(|_| other("Windows couldn't set up a secure connection."))?;
        let net = ureq::AgentBuilder::new()
            .tls_connector(Arc::new(tls))
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(30))
            .user_agent(&format!("FrostyFE/{VERSION}"))
            .build();
        Ok(Hub { api: api.into(), repo: repo.into(), net })
    }
    fn get(&self, url: &str, accept: &str) -> Result<ureq::Response, Fail> {
        self.net.get(url).set("Accept", accept).set("X-GitHub-Api-Version", "2022-11-28").call().map_err(|e| match e {
            ureq::Error::Status(404, _) => other("Frosty's releases can't be found right now."),
            ureq::Error::Status(403 | 429, _) => other("GitHub is asking to slow down. Try again in a while."),
            ureq::Error::Status(c, _) => other(&format!("GitHub answered with an error ({c}).")),
            ureq::Error::Transport(_) => other("Couldn't reach GitHub. Check your internet."),
        })
    }
    fn json(&self, path: &str) -> Result<Value, Fail> {
        let r = self.get(&format!("{}/repos/{}{path}", self.api, self.repo), "application/vnd.github+json")?;
        let mut b = String::new();
        r.into_reader().take(4_000_000).read_to_string(&mut b).map_err(|_| other("The connection dropped. Try again."))?;
        serde_json::from_str(&b).map_err(|_| other("GitHub's answer made no sense. Try again."))
    }
    /// The newest release, betas included, or None when nothing has been released yet.
    fn latest(&self) -> Result<Option<Release>, Fail> {
        let v = self.json("/releases?per_page=30")?;
        let list = v.as_array().map(|l| l.as_slice()).unwrap_or_default();
        let name = |r: &Value| r["tag_name"].as_str().unwrap_or_default().trim_start_matches('v').trim_end_matches("-beta").to_string();
        let live = list.iter().filter(|r| r["draft"] != true && numbers(&name(r)).is_some());
        let Some(r) = live.max_by_key(|r| numbers(&name(r))) else { return Ok(None) };
        let a = r["assets"].as_array().and_then(|l| l.iter().find(|a| a["name"] == SETUP && a["state"] == "uploaded"));
        let a = a.ok_or_else(|| other("The newest release isn't finished yet. Try again in a few minutes."))?;
        let url = a["url"].as_str().unwrap_or_default().to_string();
        let sha = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).unwrap_or_default().to_lowercase();
        if !url.starts_with(&format!("{}/", self.api)) || sha.len() != 64 {
            return Err(other("The newest release can't be checked, so it wasn't used."));
        }
        Ok(Some(Release { version: name(r), url, size: a["size"].as_u64().unwrap_or(0), sha }))
    }
    fn download(&self, r: &Release, to: &Path, mut progress: impl FnMut(u32)) -> Result<(), Fail> {
        if r.size == 0 || r.size > LARGEST {
            return Err(other("The update has the wrong size, so it wasn't used."));
        }
        let mut from = self.get(&r.url, "application/octet-stream")?.into_reader().take(r.size + 1);
        let disk = |_| other("Couldn't save the update. Is the drive full?");
        let mut f = std::fs::File::create(to).map_err(disk)?;
        let (mut buf, mut sum, mut got, mut last) = (vec![0u8; 1 << 16], Sha256::new(), 0u64, 101);
        loop {
            let n = from.read(&mut buf).map_err(|_| other("The connection dropped. Try again."))?;
            if n == 0 {
                break;
            }
            f.write_all(&buf[..n]).map_err(disk)?;
            sum.update(&buf[..n]);
            got += n as u64;
            let pct = (got * 100 / r.size).min(100) as u32;
            if pct != last {
                last = pct;
                progress(pct);
            }
        }
        f.sync_all().map_err(disk)?;
        let sum: String = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if got != r.size || sum != r.sha {
            let _ = std::fs::remove_file(to);
            return Err(other("The download came out damaged, so it wasn't used. Try again."));
        }
        Ok(())
    }
}

fn numbers(v: &str) -> Option<[u32; 3]> {
    let mut p = v.split('.').map(|n| n.parse().ok());
    let r = [p.next()??, p.next()??, p.next()??];
    p.next().is_none().then_some(r)
}
fn newer(there: &str, here: &str) -> bool {
    numbers(there) > numbers(here)
}

// ---------- the downloaded update ----------

fn folder() -> PathBuf {
    crate::config::dir().join("updates")
}
fn setup() -> PathBuf {
    folder().join(SETUP)
}
fn hash(p: &Path) -> Option<String> {
    Some(Sha256::digest(std::fs::read(p).ok()?).iter().map(|b| format!("{b:02x}")).collect())
}
/// The version waiting to be installed, if it's newer than this one and still intact.
fn waiting() -> Option<String> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(folder().join("ready.json")).ok()?).ok()?;
    let (version, sha) = (v["version"].as_str()?, v["sha"].as_str()?);
    (newer(version, VERSION) && hash(&setup())? == sha).then(|| version.to_string())
}
fn fetch(hub: &Hub, r: &Release, progress: impl FnMut(u32)) -> Result<(), Fail> {
    if waiting().as_deref() == Some(&r.version) {
        return Ok(());
    }
    std::fs::create_dir_all(folder()).map_err(|_| other("Couldn't save the update. Is the drive full?"))?;
    let ready = folder().join("ready.json");
    let _ = std::fs::remove_file(&ready);
    hub.download(r, &setup(), progress)?;
    std::fs::write(ready, json!({ "version": r.version, "sha": r.sha }).to_string()).map_err(|_| other("Couldn't save the update. Is the drive full?"))
}
/// Hands over to the installer. Frosty has to close right after.
fn install(version: &str) -> Result<(), Fail> {
    let here = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.to_path_buf())).ok_or_else(|| other("Couldn't find Frosty's own folder."))?;
    let probe = here.join("update.tmp");
    std::fs::write(&probe, b"").map_err(|_| other("Frosty can't write to its own folder."))?;
    let _ = std::fs::remove_file(probe);
    std::fs::write(folder().join("installing"), version).map_err(|_| other("Couldn't save the update. Is the drive full?"))?;
    // The installer reads everything after /D= as the folder, so it goes last and unquoted.
    let started = std::process::Command::new(setup()).raw_arg(format!("/S /UPDATE /D={}", here.display())).current_dir(folder()).spawn();
    if started.is_err() {
        let _ = std::fs::remove_file(folder().join("installing"));
        return Err(other("Windows wouldn't start the update."));
    }
    crate::log!("update", "installing {version}");
    Ok(())
}

/// At startup, before anything is on screen: sees how the last update went, then installs one
/// that's waiting. True means the installer has taken over and will open Frosty again.
pub fn at_start(auto: bool) -> bool {
    let (doing, failed) = (folder().join("installing"), folder().join("failed"));
    if let Ok(v) = std::fs::read_to_string(&doing) {
        let _ = std::fs::remove_file(doing);
        let ok = v == VERSION;
        crate::log!("update", "{}", if ok { format!("now on {v}") } else { format!("{v} did not install; still on {VERSION}") });
        let _ = std::fs::remove_file(folder().join("ready.json"));
        let _ = std::fs::remove_file(setup());
        // One that didn't install isn't tried again by itself, or it could go round forever.
        let _ = if ok { std::fs::remove_file(failed) } else { std::fs::write(failed, &v) };
        let text = if ok { "Just updated".into() } else { format!("{v} didn't install. Try again.") };
        *NOW.lock().unwrap() = Status { step: if ok { "good" } else { "bad" }, text, pct: None };
        return false;
    }
    match waiting() {
        Some(v) if auto => install(&v).map_err(|e| crate::log!("update", "stopped: {e}")).is_ok(),
        _ => false,
    }
}

// ---------- by itself ----------

/// Looks a minute after starting, then every few hours. Never while a game is on.
pub fn spawn(app: AppHandle) {
    std::thread::spawn(move || {
        let mut next = Instant::now() + Duration::from_secs(60);
        loop {
            std::thread::sleep(Duration::from_secs(30));
            if Instant::now() < next || crate::vitals::QUIET.load(Relaxed) {
                continue;
            }
            next = Instant::now() + Duration::from_secs(6 * 3600);
            let (auto, repo) = {
                let st = app.state::<crate::Shared>();
                let s = st.lock().unwrap();
                (s.config.auto_update, s.config.update_repo.clone())
            };
            if auto && !BUSY.swap(true, AcqRel) {
                match quietly(&repo) {
                    Ok(Some(v)) => {
                        crate::log!("update", "{v} is ready for the next start");
                        say(&app, "ready", &format!("{v} is ready. It installs the next time Frosty opens, or now if you like."), None);
                    }
                    Ok(None) => {}
                    Err(e) => crate::log!("update", "looked, but: {e}"),
                }
                BUSY.store(false, Release);
            }
        }
    });
}
fn quietly(repo: &str) -> Result<Option<String>, Fail> {
    let hub = Hub::new(API, repo)?;
    let Some(r) = hub.latest()?.filter(|r| newer(&r.version, VERSION)) else { return Ok(None) };
    if std::fs::read_to_string(folder().join("failed")).is_ok_and(|v| v == r.version) {
        return Ok(None);
    }
    fetch(&hub, &r, |_| {})?;
    Ok(Some(r.version))
}

// ---------- the button ----------

/// Checks, and if there's something newer, gets it, closes Frosty and installs it.
pub fn run(app: &AppHandle) {
    if BUSY.swap(true, AcqRel) {
        return;
    }
    if let Err(e) = go(app) {
        crate::log!("update", "stopped: {e}");
        say(app, "bad", &e, None);
    }
    BUSY.store(false, Release);
}
fn go(app: &AppHandle) -> Result<(), Fail> {
    say(app, "busy", "Checking...", None);
    let repo = app.state::<crate::Shared>().lock().unwrap().config.update_repo.clone();
    let hub = Hub::new(API, &repo)?;
    let version = match (hub.latest(), waiting()) {
        (Ok(Some(r)), _) if newer(&r.version, VERSION) => {
            crate::log!("update", "have {VERSION}, newest is {}", r.version);
            let title = format!("Getting {}", r.version);
            fetch(&hub, &r, |p| say(app, "busy", &title, Some(p)))?;
            r.version
        }
        (Err(_), Some(v)) => v, // offline, but it's already here
        (Err(e), None) => return Err(e),
        (Ok(None), _) => {
            say(app, "good", "Nothing has been released yet", None);
            return Ok(());
        }
        (Ok(Some(_)), _) => {
            say(app, "good", "You're up to date", None);
            return Ok(());
        }
    };
    say(app, "busy", "Restarting...", None);
    install(&version)?;
    crate::quit(app);
    Ok(())
}

// ---------- closing from outside ----------

const RUNNING: windows::core::PCWSTR = w!("FrostyFE-running");
const CLOSE: windows::core::PCWSTR = w!("FrostyFE-close");
fn running() -> bool {
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, RUNNING) {
            Ok(h) => {
                let _ = CloseHandle(h);
                true
            }
            Err(_) => false,
        }
    }
}
/// `FrostyFE.exe --close`, used by the installer: asks a running Frosty to close properly and
/// waits for it. True when none is left.
pub fn close_running() -> bool {
    unsafe {
        if let Ok(h) = OpenEventW(EVENT_MODIFY_STATE, false, CLOSE) {
            let _ = SetEvent(h);
            let _ = CloseHandle(h);
        }
    }
    for _ in 0..80 {
        if !running() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}
pub fn listen_for_close(app: AppHandle) {
    std::thread::spawn(move || unsafe {
        let Ok(h) = CreateEventW(None, true, false, CLOSE) else { return };
        WaitForSingleObject(h, INFINITE);
        crate::log!("app", "asked to close by the installer");
        crate::quit(&app);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    /// A stand-in for GitHub. Returns its address and every address asked for.
    fn hub(reply: impl Fn(&str, &str) -> (u16, String, Vec<u8>) + Send + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        let (log, me) = (Arc::new(Mutex::new(vec![])), at.clone());
        let out = log.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let lines: Vec<String> = BufReader::new(s.try_clone().unwrap()).lines().map(|l| l.unwrap()).take_while(|l| !l.is_empty()).collect();
                let path = lines[0].split(' ').nth(1).unwrap().to_string();
                let (code, head, body) = reply(&path, &me);
                log.lock().unwrap().push(path);
                let _ = write!(s, "HTTP/1.1 {code} X\r\n{head}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(&body);
            }
        });
        (at, out)
    }
    fn sha(b: &[u8]) -> String {
        Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect()
    }
    fn release(at: &str, tag: &str, digest: &str) -> Value {
        json!({ "tag_name": tag, "draft": false, "prerelease": true, "assets": [
            { "name": "other.zip", "state": "uploaded", "url": "x", "size": 1 },
            { "name": SETUP, "state": "uploaded", "url": format!("{at}/repos/a/b/releases/assets/7"), "size": FILE.len(), "digest": format!("sha256:{digest}") } ] })
    }
    const FILE: &[u8] = &[7u8; 300_000];
    fn bytes(v: Value) -> Vec<u8> {
        v.to_string().into_bytes()
    }

    #[test]
    fn versions() {
        assert!(newer("0.8.1", "0.8.0") && newer("0.10.0", "0.9.9") && newer("1.0.0", "0.99.99"));
        assert!(!newer("0.8.0", "0.8.0") && !newer("0.7.9", "0.8.0") && !newer("junk", "0.8.0") && !newer("0.9", "0.8.0"));
    }
    #[test]
    fn finds_and_downloads() {
        // The file is on a second server, as on GitHub.
        let (store, _) = hub(|_, _| (200, String::new(), FILE.to_vec()));
        let (at, _) = hub(move |p, me| match p {
            "/repos/a/b/releases?per_page=30" => {
                let mut draft = release(me, "v99.0.0", &sha(FILE));
                draft["draft"] = true.into();
                (200, String::new(), bytes(json!([release(me, "v9.0.9-beta", ""), draft, release(me, "v9.10.0-beta", &sha(FILE)), release(me, "nightly", "")])))
            }
            "/repos/a/b/releases/assets/7" => (302, format!("Location: {store}/file\r\n"), vec![]),
            _ => (404, String::new(), b"{}".to_vec()),
        });
        let h = Hub::new(&at, "a/b").ok().unwrap();
        let r = h.latest().unwrap().unwrap();
        assert_eq!(r.version, "9.10.0"); // betas count, drafts and odd names don't
        // Fetched once, then recognised as already here until it's damaged.
        let _ = std::fs::remove_dir_all(folder());
        let mut steps = vec![];
        fetch(&h, &r, |p| steps.push(p)).unwrap();
        assert_eq!((steps.last(), waiting().as_deref()), (Some(&100), Some("9.10.0")));
        fetch(&h, &r, |_| panic!("downloaded twice")).unwrap();
        std::fs::write(setup(), b"changed").unwrap();
        assert_eq!(waiting(), None);
        // Right length, wrong contents.
        assert!(fetch(&h, &Release { sha: sha(b"x"), ..r }, |_| {}).is_err());
        assert!(!setup().exists() && waiting().is_none());
        assert!(Hub::new(&at, "a/other").ok().unwrap().latest().is_err());

        // An update that didn't take is noted, cleared away and not tried again.
        std::fs::write(folder().join("installing"), "9.10.0").unwrap();
        assert!(!at_start(true) && !folder().join("installing").exists());
        assert_eq!(std::fs::read_to_string(folder().join("failed")).unwrap(), "9.10.0");
        std::fs::write(folder().join("installing"), VERSION).unwrap();
        assert!(!at_start(true) && !folder().join("failed").exists());
        let _ = std::fs::remove_dir_all(folder());
    }
    #[test]
    fn odd_answers() {
        let one = |f: fn(&str) -> Value| Hub::new(&hub(move |_, me| (200, String::new(), bytes(f(me)))).0, "a/b").ok().unwrap().latest();
        assert_eq!(one(|_| json!([])), Ok(None)); // no releases yet
        assert!(one(|_| json!([release("http://elsewhere", "v9.0.0", &"a".repeat(64))])).is_err());
        assert!(one(|me| json!([release(me, "v9.0.0", "")])).is_err());
        assert!(one(|_| json!([{ "tag_name": "v9.0.0", "draft": false, "assets": [] }])).is_err());
        assert!(Hub::new("http://127.0.0.1:9", "a/b").ok().unwrap().latest().is_err());
    }
}
