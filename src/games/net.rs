//! Web requests for game artwork and details. Everything goes through here, so nothing is
//! ever asked of the internet before you've said yes.
use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq, Clone)]
pub enum Fail {
    /// It isn't there. No point asking again soon.
    None,
    /// The site wants fewer requests, or the internet is away.
    Later,
}

fn agent() -> Option<&'static ureq::Agent> {
    static A: OnceLock<Option<ureq::Agent>> = OnceLock::new();
    A.get_or_init(|| {
        let tls = native_tls::TlsConnector::new().ok()?;
        Some(
            ureq::AgentBuilder::new()
                .tls_connector(Arc::new(tls))
                .timeout_connect(Duration::from_secs(12))
                .timeout_read(Duration::from_secs(25))
                .user_agent(&format!("FrostyFE/{} (https://github.com/ScarzXV/FrostyFE)", crate::update::VERSION))
                .build(),
        )
    })
    .as_ref()
}
fn host(url: &str) -> &str {
    url.split('/').nth(2).unwrap_or("")
}
/// Leaves a gap between requests to the same site, longer where they ask for it.
fn wait_turn(url: &str) {
    static NEXT: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
    let gap = match host(url) {
        "store.steampowered.com" => 1600, // about 200 every five minutes is allowed
        "retroachievements.org" => 1000,
        "en.wikipedia.org" | "www.steamgriddb.com" => 700,
        _ => 40,
    };
    let at = {
        let mut m = NEXT.lock().unwrap();
        let next = m.get_or_insert_default().entry(host(url).to_string()).or_insert_with(Instant::now);
        let at = (*next).max(Instant::now());
        *next = at + Duration::from_millis(gap);
        at
    };
    std::thread::sleep(at.saturating_duration_since(Instant::now()));
}
pub fn open(url: &str, key: Option<&str>) -> Result<ureq::Response, Fail> {
    wait_turn(url);
    let mut r = agent().ok_or(Fail::Later)?.get(url);
    if let Some(k) = key {
        r = r.set("Authorization", &format!("Bearer {k}"));
    }
    r.call().map_err(|e| match e {
        ureq::Error::Status(c, _) if c == 429 || c >= 500 => Fail::Later,
        ureq::Error::Status(..) => Fail::None,
        ureq::Error::Transport(_) => Fail::Later,
    })
}
/// A few requests at a time, however many pictures a page asks for.
pub fn get(url: &str, key: Option<&str>) -> Result<Vec<u8>, Fail> {
    static ROOM: (Mutex<u32>, Condvar) = (Mutex::new(6), Condvar::new());
    {
        let mut n = ROOM.0.lock().unwrap();
        while *n == 0 {
            n = ROOM.1.wait(n).unwrap();
        }
        *n -= 1;
    }
    let r = open(url, key).and_then(|r| {
        let mut b = vec![];
        r.into_reader().take(40_000_000).read_to_end(&mut b).map_err(|_| Fail::Later)?;
        Ok(b)
    });
    *ROOM.0.lock().unwrap() += 1;
    ROOM.1.notify_one();
    r
}
pub fn json(url: &str, key: Option<&str>) -> Result<serde_json::Value, Fail> {
    serde_json::from_slice(&get(url, key)?).map_err(|_| Fail::None)
}
/// Safe to put in an address.
pub fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
