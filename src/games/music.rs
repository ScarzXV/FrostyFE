//! Music for the launcher, from your own files. The page only ever gets a made-up name for
//! each song, so it can't ask for any other file on the PC.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const KINDS: &[(&str, &str)] = &[("mp3", "audio/mpeg"), ("m4a", "audio/mp4"), ("aac", "audio/aac"), ("ogg", "audio/ogg"), ("opus", "audio/ogg"), ("flac", "audio/flac"), ("wav", "audio/wav")];
static SONGS: Mutex<Option<HashMap<String, PathBuf>>> = Mutex::new(None);

fn mime(p: &Path) -> Option<&'static str> {
    let e = p.extension()?.to_string_lossy().to_lowercase();
    KINDS.iter().find(|k| k.0 == e).map(|k| k.1)
}
/// The songs for a shelf: its own, or the launcher's when it has none.
pub fn list(shelf: &str) -> Vec<serde_json::Value> {
    let at = super::with(|l| {
        let own = l.shelf(shelf).map(|s| s.music.clone()).unwrap_or_default();
        if own.is_empty() { l.music.clone() } else { own }
    });
    if at.is_empty() || at == "off" { vec![] } else { songs(Path::new(&at)) }
}
fn songs(at: &Path) -> Vec<serde_json::Value> {
    let mut found = vec![];
    let mut todo = vec![(at.to_path_buf(), 0)];
    let mut seen = HashSet::new();
    while let Some((p, depth)) = todo.pop() {
        if p.is_file() {
            found.extend(mime(&p).map(|_| p));
        } else if depth < 3 && seen.insert(p.clone()) {
            todo.extend(std::fs::read_dir(&p).into_iter().flatten().flatten().map(|e| (e.path(), depth + 1)));
        }
        if found.len() >= 500 {
            break;
        }
    }
    found.sort();
    let mut map = SONGS.lock().unwrap();
    let map = map.get_or_insert_default();
    found
        .into_iter()
        .map(|p| {
            use sha2::{Digest, Sha256};
            let id: String = Sha256::digest(p.to_string_lossy().as_bytes())[..10].iter().map(|b| format!("{b:02x}")).collect();
            let name = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            map.insert(id.clone(), p);
            serde_json::json!({ "id": id, "name": name })
        })
        .collect()
}
/// "bytes=100-" or "bytes=100-200", kept inside the file.
fn span(range: Option<&str>, len: u64) -> Option<(u64, u64)> {
    const MOST: u64 = 2_000_000; // songs go over in pieces
    let (a, b) = range.and_then(|r| r.strip_prefix("bytes=")?.split(',').next()?.split_once('-')).unwrap_or(("0", ""));
    let from: u64 = if a.is_empty() { len.saturating_sub(b.parse().ok()?) } else { a.parse().ok()? };
    let to = if a.is_empty() { len } else { b.parse::<u64>().map(|b| b + 1).unwrap_or(len) };
    let to = to.min(len).min(from + MOST);
    (from < to).then_some((from, to))
}
pub struct Piece {
    pub body: Vec<u8>,
    pub mime: &'static str,
    pub from: u64,
    pub len: u64,
}
pub fn serve(id: &str, range: Option<&str>) -> Option<Piece> {
    use std::io::{Read, Seek, SeekFrom};
    let p = SONGS.lock().unwrap().as_ref()?.get(id)?.clone();
    let mut f = std::fs::File::open(&p).ok()?;
    let len = f.metadata().ok()?.len();
    let (from, to) = span(range, len)?;
    f.seek(SeekFrom::Start(from)).ok()?;
    let mut body = vec![];
    f.take(to - from).read_to_end(&mut body).ok()?;
    Some(Piece { body, mime: mime(&p)?, from, len })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pieces() {
        assert_eq!(span(None, 10), Some((0, 10)));
        assert_eq!(span(Some("bytes=4-"), 10), Some((4, 10)));
        assert_eq!(span(Some("bytes=4-5"), 10), Some((4, 6)));
        assert_eq!(span(Some("bytes=-3"), 10), Some((7, 10)));
        assert_eq!(span(Some("bytes=10-"), 10), None);
        assert_eq!(span(Some("bytes=0-"), 9_000_000), Some((0, 2_000_000)));
    }
    #[test]
    fn only_songs() {
        let d = std::env::temp_dir().join("frosty-music");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("more")).unwrap();
        for n in ["b.mp3", "a.FLAC", "cover.jpg", "more\\c.wav"] {
            std::fs::write(d.join(n), b"0123456789").unwrap();
        }
        let l = songs(&d);
        assert_eq!(l.iter().map(|s| s["name"].as_str().unwrap()).collect::<Vec<_>>(), ["a", "b", "c"]);
        let p = serve(l[1]["id"].as_str().unwrap(), Some("bytes=2-4")).unwrap();
        assert_eq!((p.body.as_slice(), p.mime, p.from, p.len), (&b"234"[..], "audio/mpeg", 2, 10));
        assert!(serve("nope", None).is_none());
    }
}
