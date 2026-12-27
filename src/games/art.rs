//! Covers, backgrounds, logos, descriptions and specs, once you've said Frosty may fetch them.
//!
//! PC games come from Steam: first its own files on this PC, then its store. Everything else
//! comes from the LaunchBox Games Database, libretro's box art and Wikipedia's console photos.
//! None of those need an account. SteamGridDB joins in if you give Frosty your own key.
use super::net::{self, enc, Fail};
use super::{change, dir, norm, now, pics, say, unescape, with, Busy, Game, FETCHING};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::{Duration, SystemTime};

const LB: &str = "https://gamesdb.launchbox-app.com/Metadata.zip";
const LB_PICS: &str = "https://images.launchbox-app.com/";
const STEAM_PICS: &str = "https://shared.steamstatic.com/store_item_assets/steam/apps/";

// ---------- what's known about each game ----------

fn info_file(id: &str) -> PathBuf {
    use sha2::{Digest, Sha256};
    dir().join("info").join(format!("{}.json", Sha256::digest(id.as_bytes())[..10].iter().map(|b| format!("{b:02x}")).collect::<String>()))
}
pub fn info(id: &str) -> Value {
    std::fs::read(info_file(id)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| json!({}))
}
pub fn forget(id: &str) {
    let _ = std::fs::remove_file(info_file(id));
}
/// Adds what's new. The first source to know something keeps it.
pub fn learn(id: &str, more: Value) {
    let mut v = info(id);
    for (k, x) in more.as_object().into_iter().flatten() {
        let empty = x.is_null() || x == "" || x.as_array().is_some_and(|a| a.is_empty());
        if !empty && v.get(k).is_none() {
            v[k] = x.clone();
        }
    }
    let _ = std::fs::create_dir_all(dir().join("info"));
    let _ = std::fs::write(info_file(id), serde_json::to_vec(&v).unwrap_or_default());
}
fn has(id: &str, what: &str) -> bool {
    with(|l| l.game(id).is_none_or(|g| !match what { "cover" => &g.cover, "hero" => &g.hero, _ => &g.logo }.is_empty()))
}
fn give(id: &str, what: &str, pic: String) {
    change(|l| {
        if let Some(g) = l.game(id).filter(|g| !g.own.iter().any(|o| o == what)) {
            *match what { "cover" => &mut g.cover, "hero" => &mut g.hero, _ => &mut g.logo } = pic;
        }
    });
}
/// Tries addresses in turn until one has a picture.
fn try_urls(id: &str, what: &str, urls: &[String]) -> bool {
    has(id, what) || urls.iter().any(|u| pics::fetch(u, what).map(|p| give(id, what, p)).is_ok())
}

/// Store pages are written in HTML; this leaves the words.
fn plain(h: &str) -> String {
    let (mut out, mut tag, mut inside) = (String::new(), String::new(), false);
    for c in h.chars() {
        match c {
            '<' => (inside, tag) = (true, String::new()),
            '>' if inside => {
                inside = false;
                let t = tag.trim_start_matches('/').split([' ', '/']).next().unwrap_or("").to_lowercase();
                match t.as_str() {
                    "br" | "p" | "h1" | "h2" | "h3" | "ul" => out.push('\n'),
                    "li" if !tag.starts_with('/') => out.push_str("\n• "),
                    _ => {}
                }
            }
            _ if inside => tag.push(c),
            '\r' | '\n' | '\t' => out.push(' '),
            c => out.push(c),
        }
    }
    let mut lines: Vec<String> = vec![];
    for l in unescape(&out).lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")) {
        if !(l.is_empty() && lines.last().is_none_or(|p| p.is_empty())) && l != "•" {
            lines.push(l);
        }
    }
    lines.join("\n").trim().to_string()
}
/// "Processor: ..." lines from a requirements box.
fn needs(h: &str) -> Vec<Value> {
    let list = h.split("<li>").skip(1).filter_map(|l| {
        let t = plain(l);
        let (k, v) = t.split_once(':')?;
        let (k, v) = (k.trim_matches([' ', '*']), v.trim());
        (!v.is_empty() && k.len() < 30).then(|| json!([k, v.lines().next().unwrap_or("")]))
    });
    list.collect()
}

// ---------- Steam ----------

/// Pictures Steam already keeps on this PC. Works without the internet.
fn steam_local(id: &str, app: u32) {
    let Some(base) = super::stores::steam_dir().map(|d| d.join("appcache\\librarycache")) else { return };
    let mut files = vec![];
    let own = base.join(app.to_string());
    for e in std::fs::read_dir(&own).into_iter().flatten().flatten() {
        if e.path().is_dir() {
            files.extend(std::fs::read_dir(e.path()).into_iter().flatten().flatten().map(|e| e.path())); // newer Steam
        } else {
            files.push(e.path());
        }
    }
    for n in ["library_600x900.jpg", "library_hero.jpg", "logo.png"] {
        files.push(base.join(format!("{app}_{n}"))); // older Steam
    }
    for (what, names) in [("cover", &["library_600x900", "library_capsule"][..]), ("hero", &["library_hero."]), ("logo", &["logo."])] {
        if !has(id, what) {
            let f = files.iter().find(|f| f.is_file() && names.iter().any(|n| f.file_name().is_some_and(|x| x.to_string_lossy().contains(n))));
            if let Some(p) = f.and_then(|f| pics::keep_file(f, what)) {
                give(id, what, p);
            }
        }
    }
}
fn steam_pics(id: &str, app: u32) {
    let u = |f: &str| format!("{STEAM_PICS}{app}/{f}");
    try_urls(id, "cover", &[u("library_600x900_2x.jpg"), u("library_600x900.jpg")]);
    try_urls(id, "hero", &[u("library_hero.jpg")]);
    try_urls(id, "logo", &[u("logo.png")]);
}
/// Steam's page for a game. Ok(false) when it's a tool, not a game.
fn steam_page(id: &str, app: u32) -> Result<bool, Fail> {
    let v = net::json(&format!("https://store.steampowered.com/api/appdetails?appids={app}&l=english"), None)?;
    let d = &v[app.to_string()]["data"];
    if !d.is_object() {
        return Ok(true); // no longer sold: nothing to read, still a game
    }
    let s = |k: &str| d[k].as_str().unwrap_or_default();
    let names = |k: &str| d[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().or(x["description"].as_str())).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    if !s("type").is_empty() && !matches!(s("type"), "game" | "demo" | "mod" | "dlc" | "episode") {
        return Ok(false);
    }
    let shots: Vec<String> = d["screenshots"].as_array().into_iter().flatten().take(8).filter_map(|x| x["path_full"].as_str()).filter(|u| u.starts_with("https://")).map(String::from).collect();
    let shots: Vec<String> = shots.iter().filter_map(|u| pics::fetch(u, "shot").ok()).collect();
    if let (false, Some(u)) = (has(id, "hero"), d["background_raw"].as_str().filter(|u| u.starts_with("https://"))) {
        // Behind the store page there's always something, but a screenshot shows more.
        match shots.first() {
            Some(p) => give(id, "hero", p.clone()),
            None => drop(try_urls(id, "hero", &[u.to_string()])),
        }
    }
    learn(
        id,
        json!({
            "source": "Steam", "steam": app, "short": plain(s("short_description")), "about": plain(s("about_the_game")), "developer": names("developers"), "publisher": names("publishers"),
            "genres": names("genres"), "features": names("categories"), "released": d["release_date"]["date"], "metacritic": d["metacritic"]["score"], "pad": s("controller_support"),
            "achievements": d["achievements"]["total"], "min": needs(d["pc_requirements"]["minimum"].as_str().unwrap_or_default()), "rec": needs(d["pc_requirements"]["recommended"].as_str().unwrap_or_default()),
            "shots": shots, "website": s("website"), "header": s("header_image"), "age": d["ratings"]["esrb"]["rating"],
        }),
    );
    Ok(true)
}
/// Finds a game from another store on Steam, by exactly the same name.
fn steam_search(name: &str) -> Result<u32, Fail> {
    let v = net::json(&format!("https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US", enc(name)), None)?;
    let want = norm(name);
    let hit = v["items"].as_array().into_iter().flatten().find(|i| i["type"] == "app" && norm(i["name"].as_str().unwrap_or("")) == want);
    hit.and_then(|i| i["id"].as_u64()).map(|i| i as u32).ok_or(Fail::None)
}

// ---------- the LaunchBox Games Database ----------

/// Where one file sits inside a zip, and how big it is packed.
fn in_zip(f: &mut File, name: &str) -> Option<(u64, u64)> {
    let len = f.seek(SeekFrom::End(0)).ok()?;
    let n = len.min(66_000);
    let mut b = vec![0; n as usize];
    f.seek(SeekFrom::Start(len - n)).ok()?;
    f.read_exact(&mut b).ok()?;
    let u32at = |b: &[u8], o: usize| b.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as u64);
    let u16at = |b: &[u8], o: usize| b.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as u64);
    let end = b.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let (size, at) = (u32at(&b, end + 12)?, u32at(&b, end + 16)?);
    let mut dir = vec![0; size.min(1_000_000) as usize];
    f.seek(SeekFrom::Start(at)).ok()?;
    f.read_exact(&mut dir).ok()?;
    let mut i = 0;
    while dir.get(i..i + 4)? == b"PK\x01\x02" {
        let (packed, nl, xl, cl, at) = (u32at(&dir, i + 20)?, u16at(&dir, i + 28)? as usize, u16at(&dir, i + 30)? as usize, u16at(&dir, i + 32)? as usize, u32at(&dir, i + 42)?);
        if dir.get(i + 46..i + 46 + nl)? == name.as_bytes() && u16at(&dir, i + 10)? == 8 {
            let mut h = [0; 30];
            f.seek(SeekFrom::Start(at)).ok()?;
            f.read_exact(&mut h).ok()?;
            return Some((at + 30 + u16at(&h, 26)? + u16at(&h, 28)?, packed));
        }
        i += 46 + nl + xl + cl;
    }
    None
}
/// Reads the database one entry at a time, never all at once. `f` gets the kind of entry and
/// its text, and says whether to go on.
fn entries(zip: &Path, file: &str, mut f: impl FnMut(&str, &str) -> bool) -> Option<()> {
    let mut z = File::open(zip).ok()?;
    let (at, n) = in_zip(&mut z, file)?;
    z.seek(SeekFrom::Start(at)).ok()?;
    let mut r = BufReader::with_capacity(1 << 18, flate2::read::DeflateDecoder::new(BufReader::with_capacity(1 << 18, z.take(n))));
    let (mut line, mut body, mut kind) = (Vec::with_capacity(4096), Vec::<u8>::with_capacity(8192), String::new());
    let mut count = 0u32;
    loop {
        line.clear();
        if r.read_until(b'\n', &mut line).ok()? == 0 {
            return Some(());
        }
        if kind.is_empty() {
            // Entries sit two spaces in.
            if line.starts_with(b"  <") && !line.starts_with(b"  </") {
                kind = String::from_utf8_lossy(line[3..].split(|c| *c == b'>').next().unwrap_or(b"")).trim().to_string();
                body.clear();
            }
            continue;
        }
        if line.starts_with(b"  </") {
            if !f(&kind, &String::from_utf8_lossy(&body)) {
                return Some(());
            }
            kind.clear();
            count += 1;
            // Leave room for others: this is a lot of reading.
            if count % 40_000 == 0 {
                std::thread::sleep(Duration::from_millis(15));
                rest();
            }
        } else if body.len() < 100_000 {
            body.extend_from_slice(&line);
        }
    }
}
fn val(b: &str, name: &str) -> String {
    super::stores::tag(b, name).filter(|_| !b.contains(&format!("<{name} />"))).map(unescape).unwrap_or_default()
}

/// The database file, fetched if it isn't here or is over six weeks old.
fn database() -> Option<PathBuf> {
    let p = dir().join("launchbox.zip");
    let fresh = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|a| a < Duration::from_secs(45 * 86400));
    if p.is_file() && fresh(&p) {
        return Some(p);
    }
    let get = || -> Result<(), Fail> {
        let r = net::open(LB, None)?;
        let size: u64 = r.header("Content-Length").and_then(|n| n.parse().ok()).unwrap_or(110_000_000);
        let _ = std::fs::create_dir_all(dir());
        let part = p.with_extension("new");
        let mut f = File::create(&part).map_err(|_| Fail::Later)?;
        let (mut from, mut b, mut got, mut shown) = (r.into_reader().take(400_000_000), vec![0; 1 << 16], 0u64, 0);
        loop {
            let n = from.read(&mut b).map_err(|_| Fail::Later)?;
            if n == 0 {
                break;
            }
            f.write_all(&b[..n]).map_err(|_| Fail::Later)?;
            got += n as u64;
            let pct = (got * 100 / size.max(1)).min(100) as u32;
            if pct != shown {
                shown = pct;
                say(&FETCHING, Some(Busy { text: "Getting the game database, once".into(), done: pct, of: 100 }));
            }
        }
        drop(f);
        let ok = File::open(&part).ok().and_then(|mut f| in_zip(&mut f, "Metadata.xml")).is_some();
        ok.then(|| std::fs::rename(&part, &p)).ok_or(Fail::Later)?.map_err(|_| Fail::Later)
    };
    match get() {
        Ok(()) => crate::log!("games", "got the game database"),
        Err(e) => crate::log!("WARN", "the game database didn't arrive: {e:?}"),
    }
    p.is_file().then_some(p)
}

struct Want {
    id: String,
    platforms: Vec<&'static str>,
    name: String,
}
#[derive(Default)]
struct Entry {
    body: String,
    /// (how good a match for its region and kind, file name) for each kind of picture.
    cover: Option<(i32, String)>,
    hero: Option<(i32, String)>,
    logo: Option<(i32, String)>,
    shots: Vec<String>,
}
fn region(b: &str) -> i32 {
    match val(b, "Region").as_str() {
        "North America" | "United States" => 5,
        "World" | "" => 4,
        "Europe" | "United Kingdom" | "Oceania" => 3,
        _ => 1,
    }
}
/// Finds every wanted game in one go: names first, then the winners' details and pictures.
fn find_all(zip: &Path, wants: &[Want]) -> HashMap<String, Entry> {
    let mut by: HashMap<(&str, String), Vec<usize>> = HashMap::new();
    for (i, w) in wants.iter().enumerate() {
        // Also without its subtitle or with "Edition" left off, as a second choice.
        for p in &w.platforms {
            by.entry((p, norm(&w.name))).or_default().push(i);
        }
    }
    let platforms: HashSet<&str> = wants.iter().flat_map(|w| w.platforms.iter().copied()).collect();
    let mut hit: HashMap<usize, (u8, u32)> = HashMap::new();
    let mut where_: HashMap<u32, &str> = HashMap::new();
    entries(zip, "Metadata.xml", |kind, b| {
        let id = || val(b, "DatabaseID").parse::<u32>().unwrap_or(0);
        let mut mark = |p: &str, name: &str, good: u8, id: u32| {
            for i in platforms.get(p).and_then(|p| by.get(&(*p, norm(name)))).into_iter().flatten() {
                // First platform listed is best, a main name beats another name.
                let g = good * 4 + 3 - wants[*i].platforms.iter().position(|x| *x == p).unwrap_or(3).min(3) as u8;
                let e = hit.entry(*i).or_insert((g, id));
                if g > e.0 {
                    *e = (g, id);
                }
            }
        };
        match kind {
            "Game" => {
                let p = val(b, "Platform");
                if let Some(p) = platforms.get(p.as_str()) {
                    let id = id();
                    where_.insert(id, p);
                    mark(p, &val(b, "Name"), 2, id);
                }
            }
            "GameAlternateName" => {
                let id = id();
                if let Some(p) = where_.get(&id).copied() {
                    mark(p, &val(b, "AlternateName"), 1, id);
                }
            }
            _ => return false, // pictures come next, once it's known which
        }
        true
    });
    drop(where_);
    let mut got: HashMap<u32, Entry> = hit.values().map(|h| (h.1, Entry::default())).collect();
    if got.is_empty() {
        return HashMap::new();
    }
    entries(zip, "Metadata.xml", |kind, b| {
        if kind == "GameAlternateName" {
            return true;
        }
        let Some(e) = val(b, "DatabaseID").parse::<u32>().ok().and_then(|i| got.get_mut(&i)) else { return true };
        if kind == "Game" {
            e.body = b.into();
            return true;
        }
        let (what, file) = (val(b, "Type"), val(b, "FileName"));
        let best = |s: &mut Option<(i32, String)>, n: i32| if s.as_ref().is_none_or(|x| n > x.0) { *s = Some((n, file.clone())) };
        match what.as_str() {
            "Box - Front" => best(&mut e.cover, 10 + region(b)),
            "Box - Front - Reconstructed" | "Fanart - Box - Front" => best(&mut e.cover, region(b)),
            "Fanart - Background" => best(&mut e.hero, region(b)),
            "Clear Logo" => best(&mut e.logo, region(b)),
            "Screenshot - Gameplay" if e.shots.len() < 6 => e.shots.push(file),
            _ => {}
        }
        true
    });
    hit.into_iter().filter_map(|(i, (_, id))| {
        let e = got.get(&id)?;
        Some((wants[i].id.clone(), Entry { body: e.body.clone(), cover: e.cover.clone(), hero: e.hero.clone(), logo: e.logo.clone(), shots: e.shots.clone() }))
    }).collect()
}
fn from_entry(id: &str, e: &Entry) {
    let b = &e.body;
    let safe = |f: &str| !f.is_empty() && f.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    for (what, p) in [("cover", &e.cover), ("logo", &e.logo), ("hero", &e.hero)] {
        if let Some((_, f)) = p.as_ref().filter(|p| safe(&p.1)) {
            try_urls(id, what, &[format!("{LB_PICS}{f}")]);
        }
    }
    let known = info(id);
    let shots: Vec<String> = if known.get("shots").is_some() { vec![] } else { e.shots.iter().filter(|f| safe(f)).filter_map(|f| pics::fetch(&format!("{LB_PICS}{f}"), "shot").ok()).collect() };
    let rating: f64 = val(b, "CommunityRating").parse().unwrap_or(0.0);
    let date = Some(val(b, "ReleaseDate").chars().take(10).collect::<String>()).filter(|d| d.len() == 10).unwrap_or_else(|| val(b, "ReleaseYear"));
    learn(
        id,
        json!({
            "source": "LaunchBox Games Database", "about": plain(&val(b, "Overview").replace('\n', "<br>")), "developer": val(b, "Developer"), "publisher": val(b, "Publisher"), "genres": val(b, "Genres").replace("; ", ", ").replace(';', ", "),
            "released": date, "players": val(b, "MaxPlayers"), "coop": (val(b, "Cooperative") == "true").then_some(true), "age": val(b, "ESRB"), "rating": (rating > 0.0).then_some((rating * 10.0).round() / 10.0), "votes": val(b, "CommunityRatingCount").parse::<u32>().ok().filter(|n| *n > 0),
            "video": Some(val(b, "VideoURL")).filter(|u| u.starts_with("https://")), "shots": shots,
        }),
    );
}
/// What each console was made of, for the details on a game's page.
fn machines(zip: &Path) {
    let file = dir().join("machines.json");
    if file.is_file() {
        return;
    }
    let mut out = serde_json::Map::new();
    entries(zip, "Platforms.xml", |kind, b| {
        if let (true, Some(s)) = (kind == "Platform", super::systems::SYSTEMS.iter().find(|s| s.lb == val(b, "Name"))) {
            let list: Vec<Value> = [("Processor", "Cpu"), ("Memory", "Memory"), ("Graphics", "Graphics"), ("Sound", "Sound"), ("Picture", "Display"), ("Games came on", "Media"), ("Controllers", "MaxControllers")].iter().map(|(n, t)| json!([n, val(b, t)])).filter(|x| x[1] != "").collect();
            out.insert(s.id.into(), json!({ "specs": list, "about": val(b, "Notes") }));
        }
        true
    });
    if !out.is_empty() {
        let _ = std::fs::create_dir_all(dir());
        let _ = std::fs::write(file, serde_json::to_vec(&out).unwrap_or_default());
    }
}
pub fn machine(sys: &str) -> Value {
    std::fs::read(dir().join("machines.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).map(|v| v[sys].clone()).unwrap_or_default()
}

// ---------- the rest ----------

/// Box art named exactly like the game file.
fn libretro(g: &Game) {
    let Some(sys) = super::systems::system(&g.shelf).filter(|s| !s.libretro.is_empty()) else { return };
    let super::Run::Rom(p) = &g.run else { return };
    let stem = Path::new(p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let safe = |s: &str| s.chars().map(|c| if "&*/:`<>?\\|\"".contains(c) { '_' } else { c }).collect::<String>();
    let mut names = vec![safe(&stem), format!("{} (USA)", safe(&g.name)), format!("{} (World)", safe(&g.name)), format!("{} (USA, Europe)", safe(&g.name))];
    names.dedup();
    let url = |kind: &str, n: &str| format!("https://thumbnails.libretro.com/{}/{kind}/{}.png", enc(sys.libretro), enc(n));
    try_urls(&g.id, "cover", &names.iter().map(|n| url("Named_Boxarts", n)).collect::<Vec<_>>());
    if info(&g.id).get("shots").is_none() {
        let shots: Vec<String> = ["Named_Snaps", "Named_Titles"].iter().filter_map(|k| names[..2].iter().find_map(|n| pics::fetch(&url(k, n), "shot").ok())).collect();
        learn(&g.id, json!({ "shots": shots }));
    }
}
/// SteamGridDB, with your own key.
fn grid(g: &Game, key: &str) -> Result<(), Fail> {
    let api = "https://www.steamgriddb.com/api/v2";
    let at = if g.steam > 0 {
        format!("steam/{}", g.steam)
    } else {
        let v = net::json(&format!("{api}/search/autocomplete/{}", enc(&g.name)), Some(key))?;
        let l = v["data"].as_array().cloned().unwrap_or_default();
        let hit = l.iter().find(|x| norm(x["name"].as_str().unwrap_or("")) == norm(&g.name)).ok_or(Fail::None)?;
        format!("game/{}", hit["id"])
    };
    for (what, path, q) in [("cover", "grids", "?dimensions=600x900&types=static"), ("hero", "heroes", "?types=static"), ("logo", "logos", "?types=static")] {
        if !has(&g.id, what) {
            let v = net::json(&format!("{api}/{path}/{at}{q}"), Some(key))?;
            let urls: Vec<String> = v["data"].as_array().into_iter().flatten().take(2).filter_map(|x| x["url"].as_str()).filter(|u| u.starts_with("https://")).map(String::from).collect();
            try_urls(&g.id, what, &urls);
        }
    }
    Ok(())
}
/// A photo of each console, from Wikipedia. One question for all of them.
fn photos() {
    let need: Vec<(String, &str)> = with(|l| l.shelves.iter().filter(|s| s.picture.is_empty() && !s.own_picture).filter_map(|s| Some((s.id.clone(), super::systems::system(&s.system)?.wiki))).collect());
    if need.is_empty() {
        return;
    }
    let titles = need.iter().map(|n| n.1).collect::<Vec<_>>().join("|");
    let url = format!("https://en.wikipedia.org/w/api.php?action=query&format=json&formatversion=2&redirects=1&prop=pageimages&piprop=thumbnail&pithumbsize=960&pilimit=50&titles={}", enc(&titles));
    let Ok(v) = net::json(&url, None) else { return };
    let moved: HashMap<&str, &str> = v["query"]["redirects"].as_array().into_iter().flatten().chain(v["query"]["normalized"].as_array().into_iter().flatten()).filter_map(|r| Some((r["from"].as_str()?, r["to"].as_str()?))).collect();
    for (shelf, title) in need {
        let end = moved.get(title).copied().unwrap_or(title);
        let page = v["query"]["pages"].as_array().into_iter().flatten().find(|p| p["title"] == end);
        if let Some(p) = page.and_then(|p| p["thumbnail"]["source"].as_str()).filter(|u| u.starts_with("https://upload.wikimedia.org/")).and_then(|u| pics::fetch(u, "machine").ok()) {
            change(|l| if let Some(s) = l.shelf(&shelf) { s.picture = p });
        }
    }
}

// ---------- doing it ----------

fn rest() {
    while crate::vitals::PAUSED.load(Relaxed) && !crate::QUITTING.load(Relaxed) {
        std::thread::sleep(Duration::from_secs(3));
    }
}
static BUSY: AtomicBool = AtomicBool::new(false);
static AGAIN: AtomicBool = AtomicBool::new(false);
/// Fills in whatever is missing, in the background. Does nothing until you've allowed it.
pub fn start() {
    if with(|l| l.art) != Some(true) {
        // Steam's pictures are already on this PC, so those need no internet and no asking.
        std::thread::spawn(|| {
            let l: Vec<(String, u32)> = with(|l| l.games.iter().filter(|g| g.steam > 0 && g.cover.is_empty()).map(|g| (g.id.clone(), g.steam)).collect());
            l.iter().for_each(|(id, app)| steam_local(id, *app));
        });
        return;
    }
    AGAIN.store(true, Release);
    if BUSY.swap(true, AcqRel) {
        return;
    }
    std::thread::spawn(|| {
        super::quietly();
        while AGAIN.swap(false, AcqRel) {
            if std::panic::catch_unwind(round).is_err() {
                crate::log!("WARN", "getting artwork stopped early");
            }
        }
        say(&FETCHING, None);
        BUSY.store(false, Release);
    });
}
fn round() {
    let (list, key): (Vec<Game>, _) = with(|l| {
        // New ones, and once a month another try for any still without a cover.
        let due = |g: &&Game| !g.hidden && !g.missing && (g.looked == 0 || (g.cover.is_empty() && now().saturating_sub(g.looked) > 30 * 86400));
        (l.games.iter().filter(due).cloned().collect(), l.accounts.grid_key.clone())
    });
    photos();
    if list.is_empty() {
        return;
    }
    crate::log!("games", "getting artwork and details for {} games", list.len());
    let of = list.len() as u32;
    // Pictures already here first, so the page fills up at once.
    for g in list.iter().filter(|g| g.steam > 0) {
        steam_local(&g.id, g.steam);
    }
    let (mut wants, mut later) = (vec![], HashSet::new());
    for (i, g) in list.iter().enumerate() {
        rest();
        if crate::QUITTING.load(Relaxed) {
            return;
        }
        if let Some(y) = super::systems::system(&g.shelf) {
            let mut platforms = vec![y.lb];
            match y.id {
                "ngp" => platforms.push("SNK Neo Geo Pocket"),
                "ws" => platforms.push("WonderSwan"),
                "gbc" => platforms.push("Nintendo Game Boy"),
                "gb" => platforms.push("Nintendo Game Boy Color"),
                "pce" => platforms.push("NEC TurboGrafx-CD"),
                "arcade" => platforms.push("SNK Neo Geo AES"),
                _ => {}
            }
            wants.push(Want { id: g.id.clone(), platforms, name: g.name.clone() });
            continue;
        }
        say(&FETCHING, Some(Busy { text: format!("Getting artwork for {}", g.name), done: i as u32, of }));
        let app = if g.steam > 0 { Ok(g.steam) } else { steam_search(&g.name) };
        match app {
            Ok(app) => {
                if g.steam == 0 {
                    change(|l| if let Some(g) = l.game(&g.id) { g.steam = app });
                }
                match steam_page(&g.id, app) {
                    Ok(false) if g.shelf == "steam" => {
                        change(|l| if let Some(g) = l.game(&g.id) { (g.hidden, g.looked) = (true, now()) });
                        continue;
                    }
                    Err(Fail::Later) => drop(later.insert(g.id.clone())),
                    _ => {}
                }
                steam_pics(&g.id, app);
            }
            Err(Fail::Later) => drop(later.insert(g.id.clone())),
            Err(Fail::None) => {}
        }
        if !has(&g.id, "cover") || info(&g.id).get("about").is_none() {
            wants.push(Want { id: g.id.clone(), platforms: vec!["Windows", "MS-DOS"], name: g.name.clone() });
        }
    }
    if !wants.is_empty() {
        say(&FETCHING, Some(Busy { text: "Looking your games up".into(), done: 0, of: 0 }));
        if let Some(zip) = database() {
            machines(&zip);
            let hits = find_all(&zip, &wants);
            crate::log!("games", "{} of {} found in the game database", hits.len(), wants.len());
            for (i, w) in wants.iter().enumerate() {
                rest();
                if crate::QUITTING.load(Relaxed) {
                    return;
                }
                if let Some(e) = hits.get(&w.id) {
                    say(&FETCHING, Some(Busy { text: format!("Getting artwork for {}", w.name), done: i as u32, of: wants.len() as u32 }));
                    from_entry(&w.id, e);
                }
            }
        } else {
            later.extend(wants.iter().map(|w| w.id.clone()));
        }
    }
    for g in &list {
        if let Some(k) = key.as_ref().filter(|_| !has(&g.id, "cover") || !has(&g.id, "hero") || !has(&g.id, "logo")) {
            let _ = grid(g, k);
        }
        libretro(g);
        let v = info(&g.id);
        // Last resorts: the store's wide banner, or a screenshot as the background.
        if let Some(u) = v["header"].as_str().filter(|u| u.starts_with("https://")) {
            try_urls(&g.id, "cover", &[u.to_string()]);
        }
        if let (false, Some(s)) = (has(&g.id, "hero"), v["shots"][0].as_str()) {
            give(&g.id, "hero", s.into());
        }
        if !later.contains(&g.id) {
            change(|l| if let Some(g) = l.game(&g.id) { g.looked = now() });
        }
    }
    crate::log!("games", "artwork done, {} to try again later", later.len());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn store_text() {
        assert_eq!(plain("<h2>Hi</h2>A &amp; B<br><br><br>C<ul><li>one</li><li>two</li></ul>"), "Hi\nA & B\n\nC\n\n• one\n• two");
        let n = needs("<strong>Minimum:</strong><br><ul><li><strong>OS *:</strong> Windows 7<br></li><li><strong>Memory:</strong> 4 GB RAM</li><li>Requires a 64-bit processor</li></ul>");
        assert_eq!(n, [json!(["OS", "Windows 7"]), json!(["Memory", "4 GB RAM"])]);
    }
    /// Runs against the real database when it's there.
    #[test]
    fn real_database() {
        let Ok(z) = std::env::var("FROSTY_LB") else { return };
        let w = |id: &str, p: &'static str, n: &str| Want { id: id.into(), platforms: vec![p], name: n.into() };
        let t = std::time::Instant::now();
        let h = find_all(Path::new(&z), &[w("a", "Sony Playstation", "Crash Bandicoot"), w("b", "Super Nintendo Entertainment System", "The Legend of Zelda - A Link to the Past"), w("c", "Windows", "BeamNG.drive"), w("d", "Nintendo 64", "Mario Kart 64"), w("e", "Sony Playstation", "Not A Real Game")]);
        for (k, e) in &h {
            println!("{k}: {} | {:?} | {:?} | {:?} | {} shots | {}", val(&e.body, "Name"), e.cover, e.hero, e.logo, e.shots.len(), val(&e.body, "Developer"));
        }
        println!("took {:?}", t.elapsed());
        assert!(h.len() == 4 && h.values().all(|e| e.cover.is_some() && !e.body.is_empty()));
        machines(Path::new(&z));
        assert!(machine("ps2")["specs"].as_array().unwrap().len() > 3);
    }
}
