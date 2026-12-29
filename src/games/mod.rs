//! Frosty Launcher's library: every shelf (a store or a console), every game, and what you've
//! done with them. Kept in library.json, with pictures and descriptions beside it.
pub mod art;
pub mod facts;
pub mod music;
pub mod net;
pub mod pics;
pub mod play;
pub mod roms;
pub mod stores;
pub mod systems;
pub mod trophies;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use systems::*;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Run {
    /// A launcher's own link, such as steam://rungameid/1.
    Uri(String),
    Exe { path: String, args: String },
    /// A Store app, by its id.
    App(String),
    /// A file for the shelf's emulator.
    Rom(String),
}
impl Default for Run {
    fn default() -> Self {
        Run::Uri(String::new())
    }
}
/// What a search turns up.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Found {
    pub id: String,
    pub shelf: String,
    pub name: String,
    pub run: Run,
    /// Where it's installed, lowercase. Anything running from there is this game.
    pub dir: String,
    pub exe: String,
    pub steam: u32,
    pub size: u64,
    pub secs: u64,
    pub last: u64,
    pub tags: Vec<String>,
    pub discs: Vec<String>,
    pub pictures: Vec<String>,
}
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Game {
    pub id: String,
    pub shelf: String,
    pub name: String,
    pub run: Run,
    pub dir: String,
    pub exe: String,
    /// Its number on Steam, which has the best pictures and details for PC games.
    pub steam: u32,
    pub size: u64,
    pub tags: Vec<String>,
    pub discs: Vec<String>,
    pub cover: String,
    pub hero: String,
    pub logo: String,
    /// What you changed yourself. Searches leave those alone.
    pub own: Vec<String>,
    pub fav: bool,
    pub hidden: bool,
    /// Uninstalled or moved. Kept, so its hours come back with it.
    pub missing: bool,
    pub added: u64,
    pub last: u64,
    pub secs: u64,
    pub plays: u32,
    /// When artwork was last looked for.
    pub looked: u64,
}
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Shelf {
    pub id: String,
    pub name: String,
    /// "store", "console" or "own".
    pub kind: String,
    /// Which console, for the details and the files it takes.
    pub system: String,
    pub color: String,
    pub picture: String,
    pub own_picture: bool,
    pub hidden: bool,
    pub folders: Vec<String>,
    /// The emulator, or the launcher itself for a shelf you made.
    pub player: String,
    pub args: String,
    /// A song or a folder of them. Empty plays the launcher's own, "off" plays nothing.
    pub music: String,
}
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Accounts {
    pub ra_user: Option<String>,
    pub ra_key: Option<String>,
    pub grid_key: Option<String>,
}
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Library {
    pub version: u32,
    /// May Frosty look for games on this PC? None until you've been asked.
    pub search: Option<bool>,
    /// May it get pictures and details online?
    pub art: Option<bool>,
    pub shelves: Vec<Shelf>,
    pub games: Vec<Game>,
    /// Emulator programs by name.
    pub emus: BTreeMap<String, String>,
    /// Games you took off. A search doesn't bring them back.
    pub gone: Vec<String>,
    pub accounts: Accounts,
    /// The launcher's own music, a file or a folder.
    pub music: String,
    pub searched: u64,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
pub fn dir() -> PathBuf {
    #[cfg(test)]
    return std::env::temp_dir().join("frosty-games-test");
    #[cfg(not(test))]
    crate::config::dir().join("games")
}
fn file() -> PathBuf {
    dir().join("library.json")
}
pub fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&nbsp;", " ").replace("&#xD;", "").replace("&#13;", "").replace("&amp;", "&")
}
/// Names boiled down for comparing: "The Witcher® III: Wild Hunt" is "witcher 3 wild hunt".
pub fn norm(s: &str) -> String {
    let mut o = String::new();
    for c in s.to_lowercase().chars() {
        match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => o.push('a'),
            'è' | 'é' | 'ê' | 'ë' => o.push('e'),
            'ì' | 'í' | 'î' | 'ï' => o.push('i'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ō' => o.push('o'),
            'ù' | 'ú' | 'û' | 'ü' | 'ū' => o.push('u'),
            'ç' => o.push('c'),
            'ñ' => o.push('n'),
            '\'' | '’' | '™' | '®' | '©' => {}
            '&' | '+' => o.push_str(" and "),
            c if c.is_alphanumeric() => o.push(c),
            _ => o.push(' '),
        }
    }
    let roman = |w: &str| match w { "ii" => "2", "iii" => "3", "iv" => "4", "v" => "5", "vi" => "6", "vii" => "7", "viii" => "8", "ix" => "9", "xi" => "11", "xii" => "12", "xiii" => "13", "xiv" => "14", "xv" => "15", _ => "" };
    let words: Vec<&str> = o.split_whitespace().filter(|w| !matches!(*w, "the" | "a" | "an")).map(|w| if roman(w).is_empty() { w } else { roman(w) }).collect();
    words.join(" ")
}

// ---------- keeping it ----------

static LIB: Mutex<Option<Library>> = Mutex::new(None);
static DIRTY: AtomicBool = AtomicBool::new(false);
pub static APP: OnceLock<AppHandle> = OnceLock::new();

fn load() -> Library {
    let read = |p: &Path| std::fs::read(p).ok().and_then(|b| serde_json::from_slice::<Library>(&b).ok());
    if let Some(l) = read(&file()) {
        return l;
    }
    // Damaged? Put it aside and use the copy from last time.
    if file().exists() {
        crate::log!("WARN", "the game library couldn't be read; using the copy from before");
        let _ = std::fs::rename(file(), file().with_extension("broken.json"));
        return read(&file().with_extension("before.json")).unwrap_or_default();
    }
    Library::default()
}
pub fn with<T>(f: impl FnOnce(&mut Library) -> T) -> T {
    f(LIB.lock().unwrap().get_or_insert_with(load))
}
/// Changes the library, tells the pages and saves a moment later.
pub fn change<T>(f: impl FnOnce(&mut Library) -> T) -> T {
    let r = with(f);
    DIRTY.store(true, Release);
    r
}
pub fn save_now() {
    let b = with(|l| serde_json::to_vec_pretty(l)).unwrap_or_default();
    let _ = std::fs::create_dir_all(dir());
    let tmp = file().with_extension("new.json");
    if !b.is_empty() && std::fs::write(&tmp, b).is_ok() {
        let _ = std::fs::copy(file(), file().with_extension("before.json"));
        let _ = std::fs::rename(&tmp, file());
    }
}
/// The page only needs the whole list while it's on screen. It asks for it when it opens.
pub fn tell(app: &AppHandle) {
    let open = app.state::<crate::Shared>().lock().unwrap().stage.open;
    if open {
        let _ = app.emit_to("stage", "games", view());
    }
    crate::layout::tell(app, &["home"], "games", ());
}
/// Groups changes together, so finding a thousand games doesn't mean a thousand saves.
fn saver(app: AppHandle) {
    let mut since = 0;
    loop {
        std::thread::sleep(Duration::from_millis(600));
        if DIRTY.swap(false, AcqRel) {
            tell(&app);
            since = 1;
        } else if since > 0 {
            since += 1;
            if since > 2 {
                since = 0;
                save_now();
            }
        }
    }
}
pub fn spawn(app: AppHandle) {
    let _ = APP.set(app.clone());
    std::thread::spawn(move || saver(app));
    play::spawn();
    let (search, art, old) = with(|l| (l.search, l.art, now().saturating_sub(l.searched) > 20 * 3600));
    if search == Some(true) {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(12)); // let the PC finish starting
            look(old);
        });
    } else if art == Some(true) {
        art::start();
    }
}

// ---------- what the pages see ----------

#[derive(Default, Clone, Serialize)]
pub struct Busy {
    pub text: String,
    pub done: u32,
    pub of: u32,
}
static LOOKING: Mutex<Option<Busy>> = Mutex::new(None);
static FETCHING: Mutex<Option<Busy>> = Mutex::new(None);
fn say(slot: &Mutex<Option<Busy>>, b: Option<Busy>) {
    *slot.lock().unwrap() = b;
    if let Some(a) = APP.get() {
        let _ = a.emit("games-busy", busy());
    }
}
pub fn busy() -> Value {
    json!({ "look": *LOOKING.lock().unwrap(), "art": *FETCHING.lock().unwrap() })
}
pub fn card(g: &Game) -> Value {
    json!({ "id": g.id, "shelf": g.shelf, "name": g.name, "cover": g.cover, "hero": g.hero, "logo": g.logo, "fav": g.fav, "last": g.last, "secs": g.secs, "added": g.added })
}
pub fn view() -> Value {
    with(|l| {
        let games: Vec<Value> = l.games.iter().filter(|g| !g.hidden && !g.missing).map(card).collect();
        let shelves: Vec<Value> = l
            .shelves
            .iter()
            .map(|s| {
                let y = system(&s.system);
                json!({ "id": s.id, "name": s.name, "kind": s.kind, "color": s.color, "picture": s.picture, "own": s.own_picture, "hidden": s.hidden, "folders": s.folders, "player": s.player, "args": s.args, "music": s.music,
                        "system": s.system, "maker": y.map(|y| y.maker), "year": y.map(|y| y.year), "shape": y.map(|y| y.shape).unwrap_or(0.667) })
            })
            .collect();
        json!({ "search": l.search, "art": l.art, "shelves": shelves, "games": games, "hidden": l.games.iter().filter(|g| g.hidden && !g.missing).count(),
                "ra": l.accounts.ra_user, "grid": l.accounts.grid_key.is_some(), "music": l.music, "playing": play::now_playing(), "busy": busy() })
    })
}
pub fn recent(n: usize) -> Vec<Value> {
    with(|l| {
        let mut g: Vec<&Game> = l.games.iter().filter(|g| g.last > 0 && !g.hidden && !g.missing).collect();
        g.sort_by_key(|g| std::cmp::Reverse(g.last));
        g.into_iter().take(n).map(card).collect()
    })
}
/// The list for adding a console by hand.
pub fn all_systems() -> Value {
    SYSTEMS.iter().map(|s| json!({ "id": s.id, "name": s.name, "maker": s.maker, "year": s.year, "color": s.color, "types": s.sure.iter().chain(s.maybe).collect::<Vec<_>>() })).collect()
}

// ---------- finding games ----------

impl Library {
    pub fn game(&mut self, id: &str) -> Option<&mut Game> {
        self.games.iter_mut().find(|g| g.id == id)
    }
    pub fn shelf(&mut self, id: &str) -> Option<&mut Shelf> {
        self.shelves.iter_mut().find(|s| s.id == id)
    }
    /// Makes a shelf the first time something goes on it.
    pub fn ensure_shelf(&mut self, id: &str) {
        if self.shelves.iter().any(|s| s.id == id) {
            return;
        }
        let s = if let Some(y) = system(id) {
            let (player, args) = self.player_for(y);
            Shelf { id: id.into(), name: y.name.into(), kind: "console".into(), system: id.into(), color: y.color.into(), player, args, ..Default::default() }
        } else if let Some((_, name, color)) = stores::STORES.iter().find(|s| s.0 == id) {
            Shelf { id: id.into(), name: name.to_string(), kind: "store".into(), color: color.to_string(), ..Default::default() }
        } else {
            return;
        };
        // Stores first in their usual order, then consoles.
        let place = |id: &str| stores::STORES.iter().position(|s| s.0 == id).unwrap_or(100 + SYSTEMS.iter().position(|s| s.id == id).unwrap_or(500));
        let at = if self.shelves.windows(2).all(|w| place(&w[0].id) <= place(&w[1].id)) { self.shelves.iter().position(|x| place(&x.id) > place(id)) } else { None };
        self.shelves.insert(at.unwrap_or(self.shelves.len()), s);
    }
    /// The best emulator you have for a console, and how to start a game with it.
    pub fn player_for(&self, y: &System) -> (String, String) {
        for e in EMUS.iter().filter(|e| e.plays.contains(&y.id)) {
            if let Some(p) = self.emus.get(e.name) {
                return (p.clone(), e.args.into());
            }
        }
        if let Some(p) = self.emus.get("RetroArch") {
            if core(p, y).is_some() {
                return (p.clone(), EMUS.iter().find(|e| e.name == "RetroArch").unwrap().args.into());
            }
        }
        Default::default()
    }
    /// Takes in what a search found. `whole` lists the shelves that were looked at completely,
    /// where anything not found again has gone.
    pub fn merge(&mut self, found: Vec<Found>, whole: &[&str]) -> usize {
        let mut new = 0;
        for g in self.games.iter_mut().filter(|g| whole.contains(&g.shelf.as_str()) && !g.id.starts_with("exe:") && !g.id.starts_with("rom:")) {
            g.missing = !found.iter().any(|f| f.id == g.id);
        }
        for f in found {
            if self.gone.contains(&f.id) || f.name.is_empty() {
                continue;
            }
            self.ensure_shelf(&f.shelf);
            let g = match self.games.iter().position(|g| g.id == f.id) {
                Some(i) => &mut self.games[i],
                None => {
                    new += 1;
                    self.games.push(Game { id: f.id.clone(), added: now(), ..Default::default() });
                    self.games.last_mut().unwrap()
                }
            };
            if !g.own.iter().any(|o| o == "name") {
                g.name = f.name;
            }
            (g.shelf, g.run, g.dir, g.exe, g.size, g.tags, g.discs, g.missing) = (f.shelf, f.run, f.dir, f.exe, f.size.max(g.size), f.tags, f.discs, false);
            if f.steam > 0 {
                g.steam = f.steam;
            }
            // The store may have counted hours Frosty never saw.
            (g.secs, g.last) = (g.secs.max(f.secs), g.last.max(f.last));
            for (i, p) in f.pictures.iter().enumerate().filter(|(_, p)| !p.is_empty()) {
                let slot = if i == 0 { &mut g.cover } else { &mut g.hero };
                if slot.is_empty() {
                    *slot = pics::keep_file(Path::new(p), if i == 0 { "cover" } else { "hero" }).unwrap_or_default();
                }
            }
        }
        new
    }
    fn take_emus(&mut self, e: BTreeMap<String, String>) {
        self.emus.retain(|_, p| Path::new(p).is_file());
        self.emus.extend(e);
        // A console without an emulator gets one as soon as you have it.
        for i in 0..self.shelves.len() {
            if self.shelves[i].player.is_empty() {
                if let Some(y) = system(&self.shelves[i].system) {
                    (self.shelves[i].player, self.shelves[i].args) = self.player_for(y);
                }
            }
        }
    }
}
/// The RetroArch core that plays a console, if it's there.
pub fn core(retroarch: &str, y: &System) -> Option<String> {
    let d = Path::new(retroarch).parent()?.join("cores");
    y.cores.iter().map(|c| d.join(format!("{c}_libretro.dll"))).find(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned())
}

static BUSY: AtomicBool = AtomicBool::new(false);
static LOOKED: AtomicU32 = AtomicU32::new(0);
/// Goes through your launchers, and with `deep` through your drives for emulators and their
/// games. Only runs once you've said it may.
pub fn look(deep: bool) {
    if with(|l| l.search) != Some(true) || BUSY.swap(true, AcqRel) {
        return;
    }
    let started = std::time::Instant::now();
    quietly();
    let step = |t: &str, n: u32| say(&LOOKING, Some(Busy { text: t.into(), done: n, of: 0 }));
    let n = std::cell::Cell::new(0);
    let shops = stores::all(|s| step(&format!("Checking {s}"), n.get()));
    n.set(shops.len() as u32);
    let ids: Vec<&str> = stores::STORES.iter().map(|s| s.0).collect();
    let fresh = change(|l| l.merge(shops, &ids));
    crate::log!("games", "{fresh} new games from launchers");
    art::start(); // no need to wait for the rest
    if deep {
        step("Looking for emulators and their games", n.get());
        let mut roots: Vec<(PathBuf, usize)> = stores::drives().into_iter().map(|d| (d, 5)).collect();
        // These are left out above, but emulators do live there.
        for v in ["LOCALAPPDATA", "APPDATA"] {
            roots.extend(std::env::var_os(v).map(|p| (PathBuf::from(p), 2)));
        }
        LOOKED.store(0, Relaxed);
        let haul = roms::look(&roots, None, &|seen| {
            // A step back while you play, and an end to it on a truly enormous drive.
            while crate::vitals::PAUSED.load(Relaxed) {
                std::thread::sleep(Duration::from_secs(2));
            }
            let was = LOOKED.swap(seen as u32, Relaxed);
            if seen as u32 / 4000 != was / 4000 {
                step(&format!("Looking for emulators and their games, {} files so far", seen / 1000 * 1000), n.get());
            }
            seen < 3_000_000 && !crate::QUITTING.load(Relaxed)
        });
        crate::log!("games", "{} emulators, {} of their games, {} files in {:?}", haul.emus.len(), haul.games.len(), LOOKED.load(Relaxed), started.elapsed());
        change(|l| {
            l.take_emus(haul.emus);
            // Without an emulator or a folder of them, a stray file or two isn't a collection.
            let few = |s: &str| haul.games.iter().filter(|g| g.shelf == s).count() < 3;
            let games: Vec<Found> = haul.games.iter().filter(|g| l.shelves.iter().any(|s| s.id == g.shelf) || !few(&g.shelf) || system(&g.shelf).is_some_and(|y| !l.player_for(y).0.is_empty())).cloned().collect();
            l.merge(games, &[]);
            // Files that have been deleted or moved.
            for g in l.games.iter_mut() {
                if let Run::Rom(p) = &g.run {
                    g.missing = !Path::new(p).is_file();
                }
            }
            l.searched = now();
        });
    }
    // Folders you added yourself.
    let folders: Vec<(String, String, Vec<String>)> = with(|l| l.shelves.iter().filter(|s| !s.folders.is_empty()).map(|s| (s.id.clone(), s.system.clone(), s.folders.clone())).collect());
    for (shelf, sys, list) in folders {
        for f in list {
            add_from(&shelf, &sys, Path::new(&f));
        }
    }
    save_now();
    say(&LOOKING, None);
    BUSY.store(false, Release);
    art::start();
}
/// This thread gives way to everything else.
pub fn quietly() {
    use windows::Win32::System::Threading::*;
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
}
/// Adds what's in a folder: a console's games, or one game per folder of programs.
pub fn add_from(shelf: &str, sys: &str, at: &Path) -> usize {
    let mut found = if let Some(y) = system(sys) {
        roms::look(&[(at.to_path_buf(), 8)], Some(y), &|n| n < 400_000).games
    } else {
        let subs: Vec<PathBuf> = std::fs::read_dir(at).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).map(|e| e.path()).collect();
        subs.iter().filter_map(|d| program(&stores::main_exe(d)?, Some(d))).collect()
    };
    for f in &mut found {
        f.shelf = shelf.into();
    }
    change(|l| l.merge(found, &[]))
}
fn program(exe: &Path, folder: Option<&Path>) -> Option<Found> {
    let (path, dir) = (exe.to_string_lossy().into_owned(), folder.or(exe.parent())?);
    let id = crate::apps::Ident { exe: path.clone(), ..Default::default() };
    let shown = crate::search::shell(move || crate::apps::target_for(&id).1).flatten().filter(|n| n.len() > 2 && !n.contains("Bootstrap") && !n.contains("Shipping"));
    let name = match folder {
        Some(d) => d.file_name()?.to_string_lossy().into_owned(),
        None => shown.unwrap_or(exe.file_stem()?.to_string_lossy().into_owned()),
    };
    // A program straight on a drive or in Downloads: only itself counts as the game.
    let own_folder = dir.components().count() > 3;
    Some(Found { id: format!("exe:{}", path.to_lowercase()), name, run: Run::Exe { path, args: String::new() }, dir: if own_folder { dir.to_string_lossy().to_lowercase() } else { String::new() }, exe: exe.file_name()?.to_string_lossy().to_lowercase(), ..Default::default() })
}
/// Adds one game you picked.
pub fn add_file(shelf: &str, path: &str) -> Result<String, String> {
    let (p, sys) = (Path::new(path), with(|l| l.shelf(shelf).map(|s| s.system.clone())).ok_or("That shelf isn't there any more.")?);
    let mut f = match system(&sys) {
        Some(_) => {
            let (name, tags) = roms::tidy(&p.file_stem().unwrap_or_default().to_string_lossy());
            Found { id: format!("rom:{}", path.to_lowercase()), name, run: Run::Rom(path.into()), size: std::fs::metadata(p).map(|m| m.len()).unwrap_or(0), tags, ..Default::default() }
        }
        None if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) => program(p, None).ok_or("That program couldn't be read.")?,
        // Shortcuts and links open the way Windows would open them.
        None => Found { id: format!("exe:{}", path.to_lowercase()), name: p.file_stem().unwrap_or_default().to_string_lossy().into(), run: Run::Exe { path: path.into(), args: String::new() }, ..Default::default() },
    };
    f.shelf = shelf.into();
    let id = f.id.clone();
    change(|l| {
        l.gone.retain(|g| *g != id);
        l.merge(vec![f], &[]);
        if let Some(g) = l.game(&id) {
            g.hidden = false;
        }
    });
    art::start();
    Ok(id)
}
/// A new shelf: a known console, or one of your own.
pub fn new_shelf(sys: &str, name: &str, color: &str, player: &str) -> Result<String, String> {
    let r = change(|l| {
        if system(sys).is_some() {
            l.ensure_shelf(sys);
            if let Some(s) = l.shelf(sys) {
                s.hidden = false;
                if !player.is_empty() {
                    s.player = player.into();
                    s.args = emu(player).map(|e| e.args).unwrap_or("\"{rom}\"").into();
                }
            }
            return Ok(sys.to_string());
        }
        let name: String = name.trim().chars().take(40).collect();
        if name.is_empty() {
            return Err("Give it a name first.".to_string());
        }
        let id = format!("own-{}-{}", now(), l.shelves.len());
        l.shelves.push(Shelf { id: id.clone(), name, kind: "own".into(), color: crate::desktop::color(color).unwrap_or("#7c9cff".into()), player: player.into(), ..Default::default() });
        Ok(id)
    });
    art::start();
    r
}

/// Changes one thing about a game or shelf. Pictures come as a file to copy, empty to undo.
pub fn set(id: &str, what: &str, v: &Value) -> Result<(), String> {
    let text = v.as_str().map(|s| s.trim().chars().take(400).collect::<String>());
    if let (true, Some(t)) = (matches!(what, "cover" | "hero" | "logo"), &text) {
        let new = if t.is_empty() { String::new() } else { pics::keep_file(Path::new(t), what).ok_or("That file isn't a picture Frosty can use.")? };
        let again = new.is_empty();
        change(|l| {
            let g = l.game(id)?;
            g.own.retain(|o| o != what);
            if !again {
                g.own.push(what.into());
            } else {
                g.looked = 0;
            }
            *match what { "cover" => &mut g.cover, "hero" => &mut g.hero, _ => &mut g.logo } = new;
            Some(())
        });
        if again {
            art::start();
        }
        return Ok(());
    }
    change(|l| {
        let g = l.game(id)?;
        match what {
            "fav" => g.fav = v.as_bool()?,
            "hidden" => g.hidden = v.as_bool()?,
            "name" => {
                g.name = text.filter(|t| !t.is_empty())?;
                g.own.push("name".into());
                g.own.dedup();
                (g.looked, g.steam) = (0, if g.shelf == "steam" { g.steam } else { 0 }); // look again under the new name
            }
            "args" => match &mut g.run {
                Run::Exe { args, .. } => *args = text?,
                _ => return None,
            },
            "secs" => g.secs = v.as_u64()?,
            _ => return None,
        }
        Some(())
    })
    .ok_or("That couldn't be changed.".to_string())?;
    if what == "name" {
        art::forget(id);
        art::start();
    }
    Ok(())
}
pub fn set_shelf(id: &str, what: &str, v: &Value) -> Result<(), String> {
    let text = v.as_str().map(|s| s.trim().chars().take(600).collect::<String>());
    let picture = match (&*what, &text) {
        ("picture", Some(t)) if !t.is_empty() => Some(pics::keep_file(Path::new(t), "machine").ok_or("That file isn't a picture Frosty can use.")?),
        _ => None,
    };
    change(|l| {
        if what == "order" {
            let ids: Vec<&str> = v.as_array()?.iter().filter_map(|x| x.as_str()).collect();
            l.shelves.sort_by_key(|s| ids.iter().position(|i| *i == s.id).unwrap_or(usize::MAX));
            return Some(());
        }
        let s = l.shelf(id)?;
        match what {
            "name" => s.name = text.filter(|t| !t.is_empty())?,
            "color" => s.color = crate::desktop::color(&text?)?,
            "hidden" => s.hidden = v.as_bool()?,
            "args" => s.args = text?,
            "music" => s.music = text?,
            "player" => {
                s.player = text?;
                s.args = emu(&s.player).map(|e| e.args).unwrap_or(if s.system.is_empty() { "" } else { "\"{rom}\"" }).into();
            }
            "picture" => (s.own_picture, s.picture) = (picture.is_some(), picture.unwrap_or_default()),
            "folders" => s.folders = v.as_array()?.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
            "remove" => {
                let gone: Vec<String> = l.games.iter().filter(|g| g.shelf == id).map(|g| g.id.clone()).collect();
                l.games.retain(|g| g.shelf != id);
                l.gone.extend(gone);
                l.shelves.retain(|s| s.id != id);
            }
            _ => return None,
        }
        Some(())
    })
    .ok_or("That couldn't be changed.".to_string())?;
    if what == "picture" {
        art::start();
    }
    Ok(())
}
/// Takes a game off the list. The game itself isn't touched.
pub fn remove(id: &str) {
    change(|l| {
        l.games.retain(|g| g.id != id);
        l.gone.push(id.into());
    });
    art::forget(id);
}
/// Your answer to "may Frosty look for games?" and "may it get artwork?".
pub fn answer(what: &str, yes: bool) {
    crate::log!("games", "{what} allowed: {yes}");
    change(|l| if what == "art" { l.art = Some(yes) } else { l.search = Some(yes) });
    save_now();
    if yes {
        std::thread::spawn({ let deep = what == "search"; move || if deep { look(true) } else { art::start() } });
    }
}
pub fn set_account(what: &str, v: &str) -> Result<(), String> {
    let v = Some(v.trim().to_string()).filter(|v| !v.is_empty());
    if v.as_ref().is_some_and(|v| v.len() > 200 || v.chars().any(char::is_whitespace)) {
        return Err("That doesn't look right. Copy it again without any spaces.".into());
    }
    change(|l| match what {
        "ra_user" => l.accounts.ra_user = v,
        "ra_key" => l.accounts.ra_key = v,
        "grid_key" => {
            l.accounts.grid_key = v;
            l.games.iter_mut().filter(|g| g.cover.is_empty()).for_each(|g| g.looked = 0);
        }
        _ => {}
    });
    save_now();
    if what == "grid_key" {
        art::start();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn f(id: &str, shelf: &str, name: &str) -> Found {
        Found { id: id.into(), shelf: shelf.into(), name: name.into(), ..Default::default() }
    }
    #[test]
    fn comparing_names() {
        assert_eq!(norm("The Witcher® III: Wild Hunt"), norm("Witcher 3 - Wild Hunt"));
        assert_eq!(norm("Pokémon Émeraude"), "pokemon emeraude");
        assert_ne!(norm("Portal"), norm("Portal 2"));
    }
    #[test]
    fn searching_again_keeps_what_is_yours() {
        let mut l = Library::default();
        assert_eq!(l.merge(vec![f("steam:1", "steam", "Hades"), f("rom:a", "ps1", "Crash"), f("steam:2", "steam", "Old")], &["steam"]), 3);
        assert_eq!(l.shelves.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["steam", "ps1"]);
        let g = l.game("steam:1").unwrap();
        (g.fav, g.secs, g.name) = (true, 500, "My Hades".into());
        g.own.push("name".into());
        // Uninstalled, then back again.
        l.merge(vec![f("steam:1", "steam", "Hades")], &["steam"]);
        assert!(l.game("steam:2").unwrap().missing && !l.game("rom:a").unwrap().missing);
        l.merge(vec![f("steam:1", "steam", "Hades"), f("steam:2", "steam", "Old"), f("xbox:x", "xbox", "Halo")], &["steam"]);
        assert!(!l.game("steam:2").unwrap().missing);
        let g = l.game("steam:1").unwrap();
        assert_eq!((g.fav, g.secs, g.name.as_str()), (true, 500, "My Hades"));
        assert_eq!(l.shelves.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["steam", "xbox", "ps1"]);
        // Taken off by hand stays off.
        l.gone.push("xbox:x".into());
        l.games.retain(|g| g.id != "xbox:x");
        assert_eq!(l.merge(vec![f("xbox:x", "xbox", "Halo")], &[]), 0);
    }
    #[test]
    fn emulators_are_matched() {
        let mut l = Library::default();
        l.merge(vec![f("rom:a", "ps1", "Crash")], &[]);
        assert!(l.shelves[0].player.is_empty());
        let exe = std::env::temp_dir().join("duckstation-qt-x64.exe");
        std::fs::write(&exe, "x").unwrap();
        l.take_emus(BTreeMap::from([("DuckStation".into(), exe.to_string_lossy().into_owned())]));
        assert!(l.shelves[0].player.ends_with("duckstation-qt-x64.exe") && l.shelves[0].args.contains("{rom}"));
    }
}
