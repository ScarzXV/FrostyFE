//! Check for updates: finds the newest release on GitHub, downloads its installer, checks it
//! arrived intact, then closes Frosty and lets the installer swap the files and reopen it.
//!
//! A private repo needs a GitHub key. It's kept in Windows Credential Manager, only ever sent
//! to GitHub's API, and never written to the log or the settings.
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use windows::core::{w, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Credentials::*;
use windows::Win32::System::Threading::*;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const API: &str = "https://api.github.com";
const SETUP: &str = "FrostyFE-Setup.exe";
const LARGEST: u64 = 200_000_000;

/// What the menu shows. `step` is idle, busy, good, bad or key (a key is needed).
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
    let _ = app.emit_to("panel", "update", state());
}
pub fn state() -> Value {
    let s = NOW.lock().unwrap().clone();
    json!({ "version": VERSION, "step": s.step, "text": s.text, "pct": s.pct })
}

// ---------- the key ----------

const VAULT: windows::core::PCWSTR = w!("FrostyFE/github");
fn key() -> Option<String> {
    unsafe {
        let mut p = std::ptr::null_mut();
        CredReadW(VAULT, CRED_TYPE_GENERIC, None, &mut p).ok()?;
        let c = &*p;
        let b = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec();
        CredFree(p as *const _);
        String::from_utf8(b).ok().filter(|k| !k.is_empty())
    }
}
fn keep_key(k: &str) -> bool {
    let mut b = k.as_bytes().to_vec();
    let c = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(VAULT.0 as *mut _),
        CredentialBlobSize: b.len() as u32,
        CredentialBlob: b.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    unsafe { CredWriteW(&c, 0).is_ok() }
}
fn looks_like_key(k: &str) -> bool {
    (20..=300).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

// ---------- GitHub ----------

#[derive(Debug, PartialEq)]
enum Fail {
    /// GitHub won't show us the repo.
    Key,
    Other(String),
}
fn other(s: &str) -> Fail {
    Fail::Other(s.into())
}

struct Hub {
    api: String,
    repo: String,
    key: Option<String>,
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
    fn new(api: &str, repo: &str, key: Option<String>) -> Result<Self, Fail> {
        let tls = native_tls::TlsConnector::new().map_err(|_| other("Windows couldn't set up a secure connection."))?;
        let net = ureq::AgentBuilder::new()
            .tls_connector(Arc::new(tls))
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(30))
            .user_agent(&format!("FrostyFE/{VERSION}"))
            // The download itself lives on another server, which must never see the key.
            .redirect_auth_headers(ureq::RedirectAuthHeaders::Never)
            .build();
        Ok(Hub { api: api.into(), repo: repo.into(), key, net })
    }
    fn get(&self, url: &str, accept: &str) -> Result<ureq::Response, Fail> {
        let mut r = self.net.get(url).set("Accept", accept).set("X-GitHub-Api-Version", "2022-11-28");
        if let Some(k) = &self.key {
            r = r.set("Authorization", &format!("Bearer {k}"));
        }
        r.call().map_err(|e| match e {
            ureq::Error::Status(401 | 404, _) => Fail::Key,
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
    /// The newest release, or None when nothing has been released yet.
    fn latest(&self) -> Result<Option<Release>, Fail> {
        let v = match self.json("/releases/latest") {
            // "Not found" means either no access or no releases; the repo itself tells which.
            Err(Fail::Key) => return self.json("").map(|_| None),
            r => r?,
        };
        let version = v["tag_name"].as_str().unwrap_or_default().trim_start_matches('v').to_string();
        numbers(&version).ok_or_else(|| other("The newest release has no version number."))?;
        let a = v["assets"].as_array().and_then(|l| l.iter().find(|a| a["name"] == SETUP && a["state"] == "uploaded"));
        let a = a.ok_or_else(|| other("The newest release isn't finished yet. Try again in a few minutes."))?;
        let url = a["url"].as_str().unwrap_or_default().to_string();
        let sha = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).unwrap_or_default().to_lowercase();
        // The key goes with this request, so it has to be GitHub's own address.
        if !url.starts_with(&format!("{}/", self.api)) || sha.len() != 64 {
            return Err(other("The newest release can't be checked, so it wasn't used."));
        }
        Ok(Some(Release { version, url, size: a["size"].as_u64().unwrap_or(0), sha }))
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

// ---------- the button ----------

/// Runs the whole thing. With `new_key`, tries that key first and keeps it if it works.
pub fn run(app: &AppHandle, new_key: Option<String>) {
    if BUSY.swap(true, AcqRel) {
        return;
    }
    match go(app, new_key) {
        Ok(()) => {}
        Err(Fail::Key) => {
            let had = key().is_some();
            crate::log!("update", "GitHub didn't show the repo; key saved: {had}");
            say(app, "key", if had { "Your GitHub key has expired or can't see the repo. Paste a new one." } else { "The repo is private, so Frosty needs a key to read it. You only do this once." }, None);
        }
        Err(Fail::Other(e)) => {
            crate::log!("update", "stopped: {e}");
            say(app, "bad", &e, None);
        }
    }
    BUSY.store(false, Release);
}
fn go(app: &AppHandle, new_key: Option<String>) -> Result<(), Fail> {
    say(app, "busy", "Checking...", None);
    let repo = app.state::<crate::Shared>().lock().unwrap().config.update_repo.clone();
    let new_key = new_key.map(|k| k.trim().to_string());
    if new_key.as_ref().is_some_and(|k| !looks_like_key(k)) {
        say(app, "key", "That doesn't look like a GitHub key. It starts with github_pat_", None);
        return Ok(());
    }
    let hub = Hub::new(API, &repo, new_key.clone().or_else(key))?;
    let found = match hub.latest() {
        Err(Fail::Key) if new_key.is_some() => {
            say(app, "key", "GitHub didn't accept that key for the FrostyFE repo.", None);
            return Ok(());
        }
        r => r?,
    };
    if new_key.is_some_and(|k| !keep_key(&k)) {
        crate::log!("WARN", "Windows wouldn't store the key; it will be asked for again");
    }
    let Some(r) = found else {
        say(app, "good", "Nothing has been released yet", None);
        return Ok(());
    };
    crate::log!("update", "have {VERSION}, newest is {}", r.version);
    if !newer(&r.version, VERSION) {
        say(app, "good", "You're up to date", None);
        return Ok(());
    }
    let here = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.to_path_buf())).ok_or_else(|| other("Couldn't find Frosty's own folder."))?;
    let probe = here.join("update.tmp");
    std::fs::write(&probe, b"").map_err(|_| other("Frosty can't write to its own folder."))?;
    let _ = std::fs::remove_file(probe);

    let title = format!("Getting {}", r.version);
    say(app, "busy", &title, Some(0));
    let dir = std::env::temp_dir().join("FrostyFE-update");
    std::fs::create_dir_all(&dir).map_err(|_| other("Couldn't save the update. Is the drive full?"))?;
    let setup = dir.join(SETUP);
    hub.download(&r, &setup, |p| say(app, "busy", &title, Some(p)))?;

    say(app, "busy", "Restarting...", None);
    let _ = std::fs::write(marker(), &r.version);
    // The installer reads everything after /D= as the folder, so it goes last and unquoted.
    let started = std::process::Command::new(&setup).raw_arg(format!("/S /UPDATE /D={}", here.display())).current_dir(&dir).spawn();
    if started.is_err() {
        let _ = std::fs::remove_file(marker());
        return Err(other("Windows wouldn't start the update."));
    }
    crate::log!("update", "installing {}", r.version);
    crate::quit(app);
    Ok(())
}

/// Left behind when an update starts, to see at the next start how it went.
fn marker() -> PathBuf {
    crate::config::dir().join("updating")
}
pub fn after_start() {
    let Ok(v) = std::fs::read_to_string(marker()) else { return };
    let _ = std::fs::remove_file(marker());
    let _ = std::fs::remove_file(std::env::temp_dir().join("FrostyFE-update").join(SETUP));
    let ok = v == VERSION;
    crate::log!("update", "{}", if ok { format!("now on {v}") } else { format!("{v} did not install; still on {VERSION}") });
    let text = if ok { "Just updated".into() } else { format!("{v} didn't install. Try again.") };
    *NOW.lock().unwrap() = Status { step: if ok { "good" } else { "bad" }, text, pct: None };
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

/// GitHub's page for making a key, filled in as far as it allows.
pub fn key_page(repo: &str) -> String {
    let owner = repo.split('/').next().unwrap_or_default();
    format!("https://github.com/settings/personal-access-tokens/new?name=FrostyFE+updates&description=Lets+FrostyFE+download+its+updates&target_name={owner}&expires_in=366&contents=read")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    /// A stand-in for GitHub. Returns its address and every request it got.
    fn hub(reply: impl Fn(&str, bool, &str) -> (u16, String, Vec<u8>) + Send + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        let (log, me) = (Arc::new(Mutex::new(vec![])), at.clone());
        let out = log.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let (mut path, mut auth) = (String::new(), String::new());
                for line in BufReader::new(s.try_clone().unwrap()).lines() {
                    let line = line.unwrap();
                    if path.is_empty() {
                        path = line.split(' ').nth(1).unwrap().into();
                    }
                    if let Some(a) = line.strip_prefix("Authorization: ") {
                        auth = a.into();
                    }
                    if line.is_empty() {
                        break;
                    }
                }
                log.lock().unwrap().push(format!("{path} {auth}"));
                let (code, head, body) = reply(&path, auth == "Bearer good_key", &me);
                let _ = write!(s, "HTTP/1.1 {code} X\r\n{head}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(&body);
            }
        });
        (at, out)
    }
    fn sha(b: &[u8]) -> String {
        Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect()
    }
    fn release(at: &str, tag: &str, file: &[u8], digest: &str) -> Vec<u8> {
        json!({ "tag_name": tag, "assets": [
            { "name": "other.zip", "state": "uploaded", "url": "x", "size": 1 },
            { "name": SETUP, "state": "uploaded", "url": format!("{at}/repos/a/b/releases/assets/7"), "size": file.len(), "digest": format!("sha256:{digest}") } ] })
        .to_string().into_bytes()
    }
    const FILE: &[u8] = &[7u8; 300_000];

    #[test]
    fn versions() {
        assert!(newer("0.8.1", "0.8.0") && newer("0.10.0", "0.9.9") && newer("1.0.0", "0.99.99"));
        assert!(!newer("0.8.0", "0.8.0") && !newer("0.7.9", "0.8.0") && !newer("junk", "0.8.0") && !newer("0.9", "0.8.0"));
        assert!(looks_like_key("github_pat_11ABCDEFG0123456789") && !looks_like_key("hello") && !looks_like_key("ghp_abc def\r\nX: 1234567890"));
    }
    #[test]
    fn private_repo() {
        // The file is on a second server, as on GitHub.
        let (store, store_saw) = hub(|_, _, _| (200, String::new(), FILE.to_vec()));
        let (at, saw) = hub(move |p, ok, me| match p {
            _ if !ok => (404, String::new(), b"{}".to_vec()),
            "/repos/a/b/releases/latest" => (200, String::new(), release(me, "v9.1.0", FILE, &sha(FILE))),
            "/repos/a/b/releases/assets/7" => (302, format!("Location: {store}/file?sig=1\r\n"), vec![]),
            _ => (404, String::new(), b"{}".to_vec()),
        });
        assert_eq!(Hub::new(&at, "a/b", None).ok().unwrap().latest(), Err(Fail::Key));
        assert_eq!(Hub::new(&at, "a/b", Some("bad_key".into())).ok().unwrap().latest(), Err(Fail::Key));
        let h = Hub::new(&at, "a/b", Some("good_key".into())).ok().unwrap();
        let r = h.latest().unwrap().unwrap();
        assert_eq!(r.version, "9.1.0");
        let to = std::env::temp_dir().join("frosty-test-setup.bin");
        let mut steps = vec![];
        h.download(&r, &to, |p| steps.push(p)).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), FILE);
        assert_eq!(steps.last(), Some(&100));
        assert!(saw.lock().unwrap().iter().any(|l| l.contains("assets/7 Bearer good_key")));
        assert_eq!(*store_saw.lock().unwrap(), ["/file?sig=1 "], "the key must stay with GitHub");
        // Same length, different contents.
        assert!(matches!(h.download(&Release { sha: sha(b"x"), ..r }, &to, |_| {}), Err(Fail::Other(_))));
        assert!(!to.exists());
    }
    #[test]
    fn odd_answers() {
        let (at, _) = hub(|p, _, _| if p.ends_with("latest") { (404, String::new(), b"{}".to_vec()) } else { (200, String::new(), b"{}".to_vec()) });
        assert_eq!(Hub::new(&at, "a/b", None).ok().unwrap().latest(), Ok(None)); // no releases yet
        let (at, _) = hub(|_, _, _| (200, String::new(), release("http://elsewhere", "v9.0.0", FILE, &sha(FILE))));
        assert!(matches!(Hub::new(&at, "a/b", None).ok().unwrap().latest(), Err(Fail::Other(_))));
        let (at, _) = hub(|_, _, me| (200, String::new(), release(me, "v9.0.0", FILE, "")));
        assert!(matches!(Hub::new(&at, "a/b", None).ok().unwrap().latest(), Err(Fail::Other(_))));
        assert!(matches!(Hub::new("http://127.0.0.1:9", "a/b", None).ok().unwrap().latest(), Err(Fail::Other(_))));
    }
    #[test]
    fn vault() {
        assert!(looks_like_key("good_key_good_key_good_key"));
        if keep_key("good_key_good_key_good_key") {
            assert_eq!(key().as_deref(), Some("good_key_good_key_good_key"));
            unsafe { CredDeleteW(VAULT, CRED_TYPE_GENERIC, None).unwrap() };
            assert_eq!(key(), None);
        }
    }
}
