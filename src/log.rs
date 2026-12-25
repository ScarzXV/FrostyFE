//! The event log: `logs\frosty.log` next to the app, with the last few sessions kept.
//! Records what Frosty did and which programs were involved. Never what you type, search
//! for, or what your windows are titled.
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const KEEP: u32 = 5;
const MAX: u64 = 3_000_000;
static OUT: Mutex<Option<(File, PathBuf, u64)>> = Mutex::new(None);

#[macro_export]
macro_rules! log {
    ($area:expr, $($t:tt)*) => { $crate::log::write($area, &format!($($t)*)) };
}

fn stamp() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds)
}

/// frosty.log becomes frosty.1.log, 1 becomes 2, and the oldest goes.
fn rotate(dir: &Path) {
    let name = |i: u32| dir.join(if i == 0 { "frosty.log".into() } else { format!("frosty.{i}.log") });
    let _ = fs::remove_file(name(KEEP - 1));
    for i in (0..KEEP - 1).rev() {
        let _ = fs::rename(name(i), name(i + 1));
    }
}
fn open(dir: &Path) -> Option<(File, PathBuf, u64)> {
    fs::create_dir_all(dir).ok()?;
    rotate(dir);
    let f = OpenOptions::new().create(true).append(true).open(dir.join("frosty.log")).ok()?;
    Some((f, dir.to_path_buf(), 0))
}

pub fn start() {
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("logs")));
    let out = beside.and_then(|d| open(&d)).or_else(|| open(&crate::config::dir().join("logs")));
    *OUT.lock().unwrap_or_else(|e| e.into_inner()) = out;
    std::panic::set_hook(Box::new(|i| {
        let t = std::thread::current();
        write("PANIC", &format!("thread {:?}: {i}", t.name().unwrap_or("?")));
    }));
}

pub fn write(area: &str, text: &str) {
    let line = format!("{} [{area}] {}\r\n", stamp(), text.replace(['\r', '\n'], " | "));
    let mut o = OUT.lock().unwrap_or_else(|e| e.into_inner());
    if o.as_ref().is_some_and(|x| x.2 > MAX) {
        let dir = o.take().unwrap().1;
        *o = open(&dir);
    }
    if let Some((f, _, n)) = o.as_mut() {
        *n += line.len() as u64;
        let _ = f.write_all(line.as_bytes()); // unbuffered, so a crash loses nothing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_five_sessions() {
        let d = std::env::temp_dir().join("frosty-logs");
        let _ = fs::remove_dir_all(&d);
        for i in 0..7 {
            let (mut f, ..) = open(&d).unwrap();
            write!(f, "{i}").unwrap();
        }
        let read = |n: &str| fs::read_to_string(d.join(n)).unwrap();
        assert_eq!((read("frosty.log"), read("frosty.1.log"), read("frosty.4.log")), ("6".into(), "5".into(), "2".into()));
        assert_eq!(fs::read_dir(&d).unwrap().count(), 5);
    }
}
