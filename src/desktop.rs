//! The desktop: tiles you make yourself, on a grid. A tile is a Frosty folder, or a link to
//! an app, file or folder. Making, moving, renaming or removing one only changes
//! desktop.json, never the thing it points to.
//!
//! The Files page also browses real folders. There, and only there, a rename, delete or new
//! folder that you ask for is done to the real file.
use crate::{apps, config, config::Edge, monitors::Mon, screens, search, Shared};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering::*};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::{Common::COMDLG_FILTERSPEC, *};

/// Tile paths look like "frosty:18c3f2"; "frosty:" alone is the desktop itself.
pub const OURS: &str = "frosty:";

#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    S,
    #[default]
    M,
    L,
}
impl Size {
    /// A large tile takes a two by two block.
    fn span(self) -> i32 {
        if self == Size::L { 2 } else { 1 }
    }
}
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Look {
    pub color: Option<String>,
    /// File name inside our icons folder.
    pub icon: Option<String>,
    pub size: Size,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub mon: usize,
    pub col: i32,
    pub row: i32,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Made in Frosty, holds other tiles.
    Folder,
    App,
    /// A real file or folder somewhere on the PC.
    File,
}
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Tile {
    /// "frosty:..."
    pub id: String,
    pub kind: Kind,
    pub name: String,
    /// App id or path. Empty for Frosty folders.
    #[serde(default)]
    pub target: String,
    /// The folder it's in, or "frosty:" for the desktop.
    pub parent: String,
    #[serde(flatten)]
    pub look: Look,
}
/// What desktop.json holds. Tiles are in the order they show inside folders.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Book {
    pub version: u32,
    pub tiles: Vec<Tile>,
    pub places: BTreeMap<String, Place>,
    /// Looks for real files on the Files page, by lowercase path.
    pub looks: BTreeMap<String, Look>,
}
impl Book {
    fn tile(&self, id: &str) -> Option<&Tile> {
        self.tiles.iter().find(|t| t.id == id)
    }
    fn tile_mut(&mut self, id: &str) -> Option<&mut Tile> {
        self.tiles.iter_mut().find(|t| t.id == id)
    }
    fn inside<'a>(&'a self, parent: &'a str) -> impl Iterator<Item = &'a Tile> {
        self.tiles.iter().filter(move |t| t.parent == parent)
    }
    fn size(&self, id: &str) -> Size {
        self.tile(id).map(|t| t.look.size).unwrap_or_default()
    }
    /// Is `id` the folder `top`, or somewhere within it?
    fn within(&self, id: &str, top: &str) -> bool {
        let mut at = id.to_string();
        for _ in 0..=self.tiles.len() {
            if at == top {
                return true;
            }
            match self.tile(&at) {
                Some(t) => at = t.parent.clone(),
                None => return false,
            }
        }
        true // a loop, which should never happen: treat as inside
    }
    pub fn add(&mut self, kind: Kind, name: &str, target: &str, parent: &str, look: Look) -> Option<String> {
        if parent != OURS && self.tile(parent).map(|t| t.kind) != Some(Kind::Folder) {
            return None;
        }
        // The same thing twice in one place helps nobody.
        if kind != Kind::Folder && self.inside(parent).any(|t| t.kind == kind && t.target.eq_ignore_ascii_case(target)) {
            return None;
        }
        let id = self.fresh_id();
        self.tiles.push(Tile { id: id.clone(), kind, name: tile_name(name)?, target: target.into(), parent: parent.into(), look });
        Some(id)
    }
    fn fresh_id(&self) -> String {
        let mut n = std::time::UNIX_EPOCH.elapsed().map(|d| d.as_millis() as u64).unwrap_or(1);
        while self.tile(&format!("{OURS}{n:x}")).is_some() {
            n += 1;
        }
        format!("{OURS}{n:x}")
    }
    /// Takes a tile off, with everything in it if it's a folder. Returns how many went.
    pub fn take(&mut self, id: &str) -> usize {
        let gone: HashSet<String> = self.tiles.iter().filter(|t| self.within(&t.id, id)).map(|t| t.id.clone()).collect();
        self.tiles.retain(|t| !gone.contains(&t.id));
        self.places.retain(|k, _| !gone.contains(k));
        gone.len()
    }
    pub fn reparent(&mut self, id: &str, parent: &str) -> bool {
        let folder = parent == OURS || self.tile(parent).map(|t| t.kind) == Some(Kind::Folder);
        if !folder || self.within(parent, id) || self.tile(id).is_none_or(|t| t.parent == parent) {
            return false;
        }
        self.places.remove(id);
        let i = self.tiles.iter().position(|t| t.id == id).unwrap();
        let mut t = self.tiles.remove(i);
        t.parent = parent.into();
        self.tiles.push(t); // last in its new folder
        true
    }
    /// Puts a folder's tiles in the order given; any not mentioned keep to the end.
    pub fn order(&mut self, parent: &str, ids: &[String]) {
        let rank = |t: &Tile| if t.parent == parent { ids.iter().position(|i| *i == t.id).unwrap_or(ids.len()) } else { 0 };
        self.tiles.sort_by_key(rank);
    }
}
/// Tidies a tile's name. Tiles aren't files, so nearly anything goes.
fn tile_name(n: &str) -> Option<String> {
    let n: String = n.trim().chars().filter(|c| !c.is_control()).take(80).collect();
    (!n.is_empty()).then_some(n)
}

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Entry {
    pub path: String,
    pub name: String,
    /// "folder" or "file"
    pub kind: &'static str,
    /// Has a picture of its own content to show.
    pub thumb: bool,
}
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct Grid {
    pub cols: i32,
    pub rows: i32,
    pub cell_w: f64,
    pub cell_h: f64,
    pub left: f64,
    pub top: f64,
}

#[derive(Default)]
struct Desk {
    book: Book,
    placed: BTreeMap<String, Place>,
    extra: usize,
    /// Everything the interface has been shown, and so may act on.
    listed: HashSet<String>,
}
static DESK: Mutex<Option<Desk>> = Mutex::new(None);
/// Where the last right-click on the desktop was, so what it makes appears there.
static CLICKED: Mutex<Option<POINT>> = Mutex::new(None);
static GHOST: AtomicIsize = AtomicIsize::new(-1);

fn with<T>(f: impl FnOnce(&mut Desk) -> T) -> T {
    let mut d = DESK.lock().unwrap_or_else(|e| e.into_inner());
    f(d.get_or_insert_with(|| Desk { book: load(&file()), ..Default::default() }))
}
fn key(p: &str) -> String {
    p.to_lowercase()
}

// ---------- saving ----------

fn file() -> PathBuf {
    config::dir().join("desktop.json")
}
fn icons() -> PathBuf {
    config::dir().join("icons")
}
fn load(p: &Path) -> Book {
    let empty = || Book { version: 2, ..Default::default() };
    let Ok(t) = fs::read_to_string(p) else { return empty() };
    match serde_json::from_str::<Book>(t.trim_start_matches('\u{feff}')) {
        // 0.3 filled the desktop with your real files. Start empty, keep looks for Files.
        Ok(b) if b.version < 2 => {
            let _ = fs::copy(p, p.with_file_name("desktop.v1.json"));
            Book { looks: b.looks, ..empty() }
        }
        Ok(b) => b,
        Err(e) => {
            crate::log!("WARN", "desktop.json could not be read ({e}); kept as desktop.broken.json");
            let _ = fs::copy(p, p.with_file_name("desktop.broken.json"));
            empty()
        }
    }
}
/// Written beside the real one first, so a crash can't leave half a file.
fn save(b: &Book, p: &Path) {
    let tmp = p.with_extension("tmp");
    let ok = serde_json::to_string_pretty(b).ok().and_then(|t| fs::write(&tmp, t).ok()).and_then(|_| fs::rename(&tmp, p).ok());
    if ok.is_none() {
        crate::log!("WARN", "desktop.json could not be saved");
    }
}

// ---------- the grid ----------

pub fn grid(m: &Mon, c: &config::Config) -> Grid {
    let (w, h) = (m.w() as f64 / m.scale, m.h() as f64 / m.scale);
    let (cell_w, cell_h) = (c.desktop.icon_size + 34.0, c.desktop.icon_size + if c.desktop.labels { 54.0 } else { 26.0 });
    let (mut top, mut bottom) = (18.0, 18.0);
    if c.bar.edge == Edge::Top { top += c.bar.height } else { bottom += c.bar.height }
    let cols = (((w - 32.0) / cell_w) as i32).max(1);
    let rows = (((h - top - bottom) / cell_h) as i32).max(1);
    Grid { cols, rows, cell_w, cell_h, left: ((w - cols as f64 * cell_w) / 2.0).round(), top: top.round() }
}

fn cells(p: &Place, s: Size) -> Vec<(usize, i32, i32)> {
    (0..s.span()).flat_map(|x| (0..s.span()).map(move |y| (p.mon, p.col + x, p.row + y))).collect()
}

/// Puts every tile on a grid. Saved places win, `first` before all; a tile whose place is
/// taken or gone moves to the nearest gap; new tiles fill the main monitor column by
/// column. Returns the places and how many didn't fit anywhere.
pub fn arrange(ids: &[(String, Size)], saved: &BTreeMap<String, Place>, grids: &[(i32, i32)], main: usize, first: Option<&str>) -> (BTreeMap<String, Place>, usize) {
    let mut taken: HashSet<(usize, i32, i32)> = HashSet::new();
    let mut out = BTreeMap::new();
    let fits = |p: &Place, s: Size, t: &HashSet<(usize, i32, i32)>| {
        grids.get(p.mon).is_some_and(|g| p.col >= 0 && p.row >= 0 && p.col + s.span() <= g.0 && p.row + s.span() <= g.1)
            && cells(p, s).iter().all(|c| !t.contains(c))
    };
    let mut order: Vec<&(String, Size)> = ids.iter().collect();
    order.sort_by_key(|i| Some(i.0.as_str()) != first);
    for (id, s) in &order {
        if let Some(p) = saved.get(id).filter(|p| fits(p, *s, &taken)) {
            taken.extend(cells(p, *s));
            out.insert(id.clone(), *p);
        }
    }
    let mut lost = 0;
    for (id, s) in &order {
        if out.contains_key(id) {
            continue;
        }
        let want = saved.get(id).filter(|p| p.mon < grids.len());
        let mut mons: Vec<usize> = (0..grids.len()).collect();
        let home = want.map(|p| p.mon).unwrap_or(main);
        mons.sort_by_key(|m| *m != home);
        let spot = mons.iter().find_map(|&mon| {
            let (cols, rows) = grids[mon];
            let all = (0..cols).flat_map(|col| (0..rows).map(move |row| Place { mon, col, row })).filter(|p| fits(p, *s, &taken));
            match want.filter(|w| w.mon == mon) {
                Some(w) => all.min_by_key(|p| (p.col - w.col).pow(2) + (p.row - w.row).pow(2)),
                None => all.into_iter().next(),
            }
        });
        match spot {
            Some(p) => {
                taken.extend(cells(&p, *s));
                out.insert(id.clone(), p);
            }
            None => lost += 1,
        }
    }
    (out, lost)
}

// ---------- reading folders ----------

fn known(f: &windows::core::GUID) -> Option<PathBuf> {
    unsafe { SHGetKnownFolderPath(f, KF_FLAG_DEFAULT, None).ok().map(|p| apps::take(p).into()) }
}
const PICTURES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "mp4", "mov", "mkv", "webm", "avi", "heic"];

/// Visible contents, folders first. Only names and attributes are read, never the files,
/// so nothing gets pulled down from OneDrive.
pub fn list(dir: &Path) -> std::io::Result<Vec<Entry>> {
    const HIDDEN_OR_SYSTEM: u32 = 2 | 4;
    const IN_CLOUD: u32 = 0x40_0000 | 0x1000;
    let mut v: Vec<Entry> = fs::read_dir(dir)?
        .flatten()
        .filter_map(|e| {
            let a = e.metadata().ok()?.file_attributes();
            if a & HIDDEN_OR_SYSTEM != 0 {
                return None;
            }
            let folder = a & 0x10 != 0;
            let full = e.file_name().to_string_lossy().to_string();
            let ext = Path::new(&full).extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            let name = if !folder && matches!(ext.as_str(), "lnk" | "url") { full[..full.len() - 4].to_string() } else { full };
            Some(Entry {
                path: e.path().to_string_lossy().to_string(),
                name,
                kind: if folder { "folder" } else { "file" },
                thumb: !folder && a & IN_CLOUD == 0 && PICTURES.contains(&ext.as_str()),
            })
        })
        .collect();
    v.sort_by_cached_key(|e| (e.kind != "folder", e.name.to_lowercase()));
    Ok(v)
}

fn dress(e: &Entry, b: &Book) -> Value {
    let l = b.looks.get(&key(&e.path)).cloned().unwrap_or_default();
    json!({ "path": e.path, "name": e.name, "kind": e.kind, "thumb": e.thumb, "color": l.color, "size": l.size,
            "custom": l.icon.is_some(), "icon": format!("fs:{}|{}", e.path, l.icon.unwrap_or_default()) })
}

/// A tile, in the same shape as a file so the interface draws both alike.
fn show(t: &Tile, b: &Book) -> Value {
    let real = Path::new(&t.target);
    let dir = t.kind == Kind::File && real.is_dir();
    let ext = real.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
    json!({ "path": t.id, "name": t.name, "kind": if t.kind == Kind::Folder || dir { "folder" } else { "file" }, "type": t.kind,
            "open": if dir { t.target.clone() } else { String::new() },
            "missing": t.kind == Kind::File && !real.exists(),
            "count": if t.kind == Kind::Folder { b.inside(&t.id).count() } else { 0 },
            "thumb": t.kind == Kind::File && !dir && PICTURES.contains(&ext.as_str()),
            "color": t.look.color, "size": t.look.size, "custom": t.look.icon.is_some(),
            "icon": format!("fs:{}|{}", t.id, t.look.icon.clone().unwrap_or_default()) })
}

/// What one monitor's home shows.
pub fn view(app: &AppHandle, i: usize) -> Value {
    let cfg = app.state::<Shared>().lock().unwrap().config.clone();
    let Some(g) = screens::SCREENS.lock().unwrap().get(i).map(|s| grid(&s.mon, &cfg)) else { return Value::Null };
    with(|d| {
        let items: Vec<Value> = d
            .book
            .inside(OURS)
            .filter_map(|t| {
                let p = d.placed.get(&t.id).filter(|p| p.mon == i)?;
                let mut v = show(t, &d.book);
                v["col"] = p.col.into();
                v["row"] = p.row.into();
                Some(v)
            })
            .collect();
        json!({ "items": items, "grid": g, "extra": d.extra })
    })
}

/// Lays the desktop out again and tells every monitor.
pub fn refresh(app: &AppHandle) {
    let cfg = app.state::<Shared>().lock().unwrap().config.clone();
    layout(app, &cfg, None);
}
fn layout(app: &AppHandle, cfg: &config::Config, first: Option<&str>) {
    let mons: Vec<Mon> = screens::SCREENS.lock().unwrap().iter().map(|s| s.mon.clone()).collect();
    if mons.is_empty() {
        return;
    }
    let grids: Vec<(i32, i32)> = mons.iter().map(|m| grid(m, cfg)).map(|g| (g.cols, g.rows)).collect();
    // Windows puts the main monitor's corner at 0,0.
    let main = mons.iter().position(|m| m.rect.left == 0 && m.rect.top == 0).unwrap_or(0);
    with(|d| {
        let ids: Vec<(String, Size)> = if cfg.desktop.show { d.book.inside(OURS).map(|t| (t.id.clone(), t.look.size)).collect() } else { vec![] };
        let (placed, extra) = arrange(&ids, &d.book.places, &grids, main, first);
        for (k, p) in &placed {
            // Remember new tiles, and ones that made room for a drop. A tile that only moved
            // because its monitor is unplugged keeps its old place for when it's back.
            let had = d.book.places.get(k);
            if had.is_none() || (first.is_some() && had.is_some_and(|h| h.mon < grids.len())) {
                d.book.places.insert(k.clone(), *p);
            }
        }
        (d.placed, d.extra) = (placed, extra);
    });
    for i in 0..mons.len() {
        let _ = app.emit_to(format!("home-{i}").as_str(), "desk", view(app, i));
    }
    let _ = app.emit_to("stage", "files", ());
}
/// Changes the tiles, saves them, and shows the result.
fn change<T>(app: &AppHandle, first: Option<&str>, f: impl FnOnce(&mut Book) -> T) -> T {
    let r = with(|d| f(&mut d.book));
    let cfg = app.state::<Shared>().lock().unwrap().config.clone();
    layout(app, &cfg, first);
    with(|d| save(&d.book, &file()));
    r
}

pub fn spawn(app: AppHandle) {
    std::thread::spawn(move || {
        refresh(&app);
        crate::log!("desktop", "{} tiles", with(|d| d.book.tiles.len()));
    });
}

// ---------- making tiles ----------

/// Notes where a right-click on the desktop happened.
pub fn clicked(p: Option<POINT>) {
    *CLICKED.lock().unwrap() = p;
}
/// The grid spot under the last right-click.
fn clicked_place(cfg: &config::Config) -> Option<Place> {
    let p = (*CLICKED.lock().unwrap())?;
    let l = screens::SCREENS.lock().unwrap();
    let mon = l.iter().position(|s| screens::inside(&s.mon.rect, p))?;
    let m = &l[mon].mon;
    let g = grid(m, cfg);
    let at = |v: f64, start: f64, cell: f64, max: i32| (((v - start) / cell).floor() as i32).clamp(0, max - 1);
    Some(Place {
        mon,
        col: at((p.x - m.rect.left) as f64 / m.scale, g.left, g.cell_w, g.cols),
        row: at((p.y - m.rect.top) as f64 / m.scale, g.top, g.cell_h, g.rows),
    })
}
/// Adds tiles, each one landing at or beside the last right-click if it's for the desktop.
fn add_all(app: &AppHandle, parent: &str, new: Vec<(Kind, String, String, Look)>) -> usize {
    let cfg = app.state::<Shared>().lock().unwrap().config.clone();
    let spot = (parent == OURS).then(|| clicked_place(&cfg)).flatten();
    let n = change(app, None, |b| {
        new.iter()
            .filter(|(kind, name, target, look)| {
                let id = b.add(*kind, name, target, parent, look.clone());
                if let (Some(id), Some(p)) = (&id, spot) {
                    b.places.insert(id.clone(), p); // the layout moves clashes to the nearest gap
                }
                id.is_some()
            })
            .count()
    });
    crate::log!("desktop", "added {n} of {} to {}", new.len(), if parent == OURS { "the desktop" } else { "a folder" });
    n
}
pub fn create(app: &AppHandle, parent: &str, name: &str, size: Size, tint: Option<String>, icon: Option<String>) -> Result<(), String> {
    let name = tile_name(name).ok_or("It needs a name.")?;
    // Only the name of a picture Frosty saved a moment ago.
    let icon = icon.filter(|i| !i.contains(['/', '\\', ':']) && icons().join(i).is_file());
    let look = Look { color: tint, size, icon };
    if add_all(app, parent, vec![(Kind::Folder, name, String::new(), look)]) == 1 { Ok(()) } else { Err("That folder isn't there any more.".into()) }
}
pub fn add_apps(app: &AppHandle, parent: &str, ids: &[String]) -> usize {
    let new = search::all_apps().into_iter().filter(|a| ids.contains(&a.id)).map(|a| (Kind::App, a.name, a.id, Look::default())).collect();
    add_all(app, parent, new)
}
/// Lets you choose files, or folders, and links to them. They stay where they are.
pub fn add_files(app: &AppHandle, parent: &str, folders: bool) -> Result<(), String> {
    let owner = owner(app);
    let chosen = sta(move || unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
        // A shortcut is added as itself, so it keeps its own icon and settings.
        let mut o = d.GetOptions()? | FOS_ALLOWMULTISELECT | FOS_FORCEFILESYSTEM | FOS_NODEREFERENCELINKS;
        if folders {
            o |= FOS_PICKFOLDERS;
        }
        d.SetOptions(o)?;
        d.SetTitle(if folders { w!("Add folders") } else { w!("Add files") })?;
        d.SetOkButtonLabel(w!("Add"))?;
        apps::allow_foreground();
        d.Show(owner.map(|h| HWND(h as *mut _)))?;
        let list = d.GetResults()?;
        (0..list.GetCount()?).map(|i| Ok(apps::take(list.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?))).collect::<windows::core::Result<Vec<String>>>()
    });
    let Ok(paths) = chosen else { return Ok(()) }; // cancelled
    let new = paths.into_iter().map(|p| (Kind::File, link_name(&p), p, Look::default())).collect();
    add_all(app, parent, new);
    Ok(())
}
/// A file's name as a label: no ".lnk", and a drive shows as "D:".
pub fn link_name(p: &str) -> String {
    let path = Path::new(p);
    let full = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(p.trim_end_matches('\\').to_string());
    let l = full.to_lowercase();
    if (l.ends_with(".lnk") || l.ends_with(".url")) && full.len() > 4 { full[..full.len() - 4].to_string() } else { full }
}
pub fn move_tile(app: &AppHandle, id: &str, parent: &str) {
    let ok = change(app, None, |b| b.reparent(id, parent));
    crate::log!("desktop", "tile to {}: {ok}", if parent == OURS { "the desktop" } else { "a folder" });
}
pub fn order(app: &AppHandle, parent: &str, ids: &[String]) {
    change(app, None, |b| b.order(parent, ids));
}
/// What to open for a tile: an app or a path.
pub fn target(path: &str) -> Result<apps::Target, String> {
    if !path.starts_with(OURS) {
        allowed(path)?;
        return Ok(apps::Target::Path(path.into()));
    }
    let t = with(|d| d.book.tile(path).cloned()).ok_or("That tile isn't there any more.")?;
    if t.kind == Kind::File && !Path::new(&t.target).exists() {
        return Err("It's been moved or deleted since you added it.".into());
    }
    Ok(tile_target(&t))
}
fn tile_target(t: &Tile) -> apps::Target {
    apps::Target::Path(match t.kind {
        Kind::App => format!("shell:AppsFolder\\{}", t.target.trim_start_matches("app:")),
        _ => t.target.clone(),
    })
}

// ---------- dragging ----------

/// Follows a drag, or finishes it. `dx`,`dy` is where on the tile it was picked up. The
/// real mouse position decides the monitor, so tiles can cross between screens.
pub fn drag(app: &AppHandle, path: &str, dx: f64, dy: f64, drop_it: bool) {
    let cfg = app.state::<Shared>().lock().unwrap().config.clone();
    let i = screens::at_cursor();
    let Some(m) = screens::SCREENS.lock().unwrap().get(i).map(|s| s.mon.clone()) else { return };
    let g = grid(&m, &cfg);
    let c = screens::cursor();
    let (x, y) = ((c.x - m.rect.left) as f64 / m.scale, (c.y - m.rect.top) as f64 / m.scale);
    let k = path.to_string();
    let (cell, into, item) = with(|d| {
        let size = d.book.size(&k);
        let at = |v: f64, start: f64, cell: f64, max: i32| (((v - start) / cell).round() as i32).clamp(0, (max - size.span()).max(0));
        let cell = Place { mon: i, col: at(x - dx, g.left, g.cell_w, g.cols), row: at(y - dy, g.top, g.cell_h, g.rows) };
        // Over the middle of a Frosty folder means "put it in there".
        let into = d.book.inside(OURS).find(|t| {
            t.kind == Kind::Folder && t.id != k && d.placed.get(&t.id).is_some_and(|p| p.mon == i && over(&g, p, t.look.size, cfg.desktop.icon_size, x, y))
        });
        (cell, into.map(|t| t.id.clone()), d.book.tile(&k).map(|t| show(t, &d.book)))
    });
    let Some(item) = item else { return };
    if !drop_it {
        let last = GHOST.swap(i as isize, Relaxed);
        if last >= 0 && last != i as isize {
            let _ = app.emit_to(format!("home-{last}").as_str(), "ghost", Value::Null);
        }
        let _ = app.emit_to(format!("home-{i}").as_str(), "ghost", json!({ "item": item, "x": x - dx, "y": y - dy, "col": cell.col, "row": cell.row, "into": into }));
        return;
    }
    let last = GHOST.swap(-1, Relaxed);
    if last >= 0 {
        let _ = app.emit_to(format!("home-{last}").as_str(), "ghost", Value::Null);
    }
    match into {
        Some(t) => move_tile(app, path, &t),
        None => {
            let now = with(|d| d.placed.clone());
            change(app, Some(&k), |b| put(b, &now, &k, cell));
            crate::log!("desktop", "tile moved to monitor {i}, {},{}", cell.col, cell.row);
        }
    }
}
fn over(g: &Grid, p: &Place, s: Size, tile: f64, x: f64, y: f64) -> bool {
    let n = s.span() as f64;
    let (cx, top) = (g.left + (p.col as f64 + n / 2.0) * g.cell_w, g.top + p.row as f64 * g.cell_h + 8.0);
    let side = tile + (n - 1.0) * g.cell_h;
    (x - cx).abs() < side * 0.38 && (y - top - side / 2.0).abs() < side * 0.38
}
/// Saves a tile's new place. Dropped on another tile of the same size, the two trade.
pub fn put(b: &mut Book, now: &BTreeMap<String, Place>, k: &str, to: Place) {
    let mine = cells(&to, b.size(k));
    let hit: Vec<String> = now.iter().filter(|(o, p)| *o != k && cells(p, b.size(o)).iter().any(|c| mine.contains(c))).map(|(o, _)| o.clone()).collect();
    if let ([one], Some(from)) = (hit.as_slice(), now.get(k)) {
        if b.size(one) == b.size(k) {
            b.places.insert(one.clone(), *from);
        }
    }
    b.places.insert(k.to_string(), to);
}

/// Sorts everything back into neat columns.
pub fn tidy(app: &AppHandle) {
    let _ = fs::copy(file(), file().with_file_name("desktop.before-tidy.json"));
    change(app, None, |b| b.places.clear());
}

// ---------- changing real files (Files page) ----------

fn allowed(path: &str) -> Result<(), String> {
    if with(|d| d.book.tile(path).is_some() || d.listed.contains(&key(path))) { Ok(()) } else { Err("That item isn't there any more.".into()) }
}

/// Why a name can't be used, if it can't.
pub fn bad_name(n: &str) -> Option<&'static str> {
    let stem = n.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.ends_with(|c: char| c.is_ascii_digit()));
    if n.trim().is_empty() {
        Some("It needs a name.")
    } else if n.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*']) || n.chars().any(|c| c.is_control()) {
        Some("Names can't have < > : \" / \\ | ? or *")
    } else if n.ends_with(['.', ' ']) {
        Some("Names can't end with a dot or a space.")
    } else if device {
        Some("Windows keeps that name for itself.")
    } else if n.encode_utf16().count() > 200 {
        Some("That name is too long.")
    } else {
        None
    }
}
/// The part of a file's name that a rename keeps: its type.
pub fn suffix(path: &str) -> String {
    let p = Path::new(path);
    if p.is_dir() {
        return String::new();
    }
    p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default()
}

/// Looks and links follow a file to its new path, along with anything inside it.
fn follow(b: &mut Book, from: &str, to: &str) {
    let real = to;
    let (from, to) = (key(from), key(to));
    let under = format!("{from}\\");
    fn shift<T>(m: &mut BTreeMap<String, T>, from: &str, under: &str, to: &str) {
        let hit: Vec<String> = m.keys().filter(|k| *k == from || k.starts_with(under)).cloned().collect();
        for k in hit {
            let v = m.remove(&k).unwrap();
            m.insert(format!("{to}{}", &k[from.len()..]), v);
        }
    }
    shift(&mut b.looks, &from, &under, &to);
    for t in b.tiles.iter_mut().filter(|t| t.kind == Kind::File) {
        let k = key(&t.target);
        if k == from || k.starts_with(&under) {
            t.target = format!("{real}{}", &t.target[from.len()..]);
        }
    }
}

/// Renames the real file. Refuses to replace anything. Returns the new path.
pub fn rename(app: &AppHandle, path: &str, name: &str) -> Result<String, String> {
    if path.starts_with(OURS) {
        let name = tile_name(name).ok_or("It needs a name.")?;
        return change(app, None, |b| b.tile_mut(path).map(|t| t.name = name)).map(|_| path.into()).ok_or("That tile isn't there any more.".into());
    }
    allowed(path)?;
    let name = name.trim();
    if let Some(why) = bad_name(name) {
        return Err(why.into());
    }
    let to = rename_file(path, name)?;
    with(|d| {
        follow(&mut d.book, path, &to);
        d.listed.insert(key(&to));
        save(&d.book, &file());
    });
    crate::log!("desktop", "renamed an item");
    refresh(app);
    Ok(to)
}
fn rename_file(path: &str, name: &str) -> Result<String, String> {
    let to = Path::new(path).with_file_name(format!("{name}{}", suffix(path))).to_string_lossy().to_string();
    // With no flags set, this fails rather than replace an existing file.
    unsafe { MoveFileExW(&HSTRING::from(path), &HSTRING::from(to.as_str()), MOVE_FILE_FLAGS(0)) }.map_err(|e| {
        match WIN32_ERROR::from_error(&e) {
            Some(ERROR_ALREADY_EXISTS) | Some(ERROR_FILE_EXISTS) => "Something here already has that name.".to_string(),
            Some(ERROR_ACCESS_DENIED) => "Windows won't allow that. It may be shared with all users, or in use.".into(),
            Some(ERROR_SHARING_VIOLATION) => "It's open in another app. Close it and try again.".into(),
            _ => e.message(),
        }
    })?;
    Ok(to)
}

/// Its own COM thread: these can sit waiting on a Windows question for minutes.
fn sta<T: Send + 'static>(f: impl FnOnce() -> windows::core::Result<T> + Send + 'static) -> Result<T, String> {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let r = f().map_err(|e| e.message());
        CoUninitialize();
        r
    })
    .join()
    .unwrap_or(Err("That didn't work.".into()))
}
fn operation(flags: FILEOPERATION_FLAGS, add: impl FnOnce(&IFileOperation) -> windows::core::Result<()>) -> windows::core::Result<()> {
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        op.SetOperationFlags(flags)?;
        add(&op)?;
        op.PerformOperations()
    }
}

/// A tile just comes off Frosty; what it points to stays put. A real file on the Files page
/// goes to the Recycle Bin, and if Windows can't recycle it, it asks before deleting.
pub fn remove(app: &AppHandle, path: &str) -> Result<(), String> {
    if path.starts_with(OURS) {
        let n = change(app, None, |b| b.take(path));
        crate::log!("desktop", "removed {n} tiles");
        return Ok(());
    }
    allowed(path)?;
    let p = path.to_string();
    let r = sta(move || {
        operation(FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING, |op| unsafe {
            let a: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(p.as_str()), None)?;
            op.DeleteItem(&a, None)
        })
    });
    crate::log!("desktop", "to the Recycle Bin: {}", if r.is_ok() { "done" } else { "not done" });
    refresh(app);
    r
}

pub fn new_folder(app: &AppHandle, dir: &str) -> Result<String, String> {
    let dir = PathBuf::from(dir);
    if !dir.is_absolute() {
        return Err("That isn't a folder.".into());
    }
    for i in 1..1000 {
        let p = dir.join(if i == 1 { "New folder".into() } else { format!("New folder ({i})") });
        match fs::create_dir(&p) {
            Ok(_) => {
                let p = p.to_string_lossy().to_string();
                with(|d| d.listed.insert(key(&p)));
                refresh(app);
                return Ok(p);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err("Windows won't allow a new folder here.".into()),
        }
    }
    Err("There are too many new folders here already.".into())
}

// ---------- looks ----------

/// "#rrggbb" or nothing.
pub fn color(c: &str) -> Option<String> {
    (c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())).then(|| c.to_lowercase())
}
pub fn set_look(app: &AppHandle, path: &str, f: impl FnOnce(&mut Look)) -> Result<(), String> {
    allowed(path)?;
    change(app, None, |b| match b.tile_mut(path) {
        Some(t) => f(&mut t.look),
        None => {
            let k = key(path);
            let l = b.looks.entry(k.clone()).or_default();
            f(l);
            if *l == Look::default() {
                b.looks.remove(&k);
            }
        }
    });
    Ok(())
}

fn picture_type(b: &[u8]) -> Option<(&'static str, &'static str)> {
    match b {
        [0x89, b'P', b'N', b'G', ..] => Some(("png", "image/png")),
        [0xFF, 0xD8, 0xFF, ..] => Some(("jpg", "image/jpeg")),
        [b'G', b'I', b'F', b'8', ..] => Some(("gif", "image/gif")),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some(("webp", "image/webp")),
        [0, 0, 1, 0, ..] => Some(("ico", "image/x-icon")),
        _ => None,
    }
}

/// Dialogs open above Files if that's where the click came from, or they'd be underneath.
fn owner(app: &AppHandle) -> Option<isize> {
    let open = app.state::<Shared>().lock().unwrap().stage.open;
    open.then(|| crate::layout::find(app, "stage")).flatten().map(|h| h.0 as isize)
}
/// Lets you choose a picture, and keeps a copy so the original can go.
pub fn pick_icon(app: &AppHandle, path: &str) -> Result<(), String> {
    allowed(path)?;
    let Some(from) = ask_picture(owner(app)) else { return Ok(()) };
    let name = keep_picture(Path::new(&from))?;
    crate::log!("desktop", "new picture on an item");
    set_look(app, path, |l| l.icon = Some(name))
}
/// The same, for the Create folder menu, which stays open meanwhile.
pub fn choose_picture(app: &AppHandle) -> Result<Option<Value>, String> {
    let panel = crate::layout::find(app, "panel").map(|h| h.0 as isize);
    crate::stage::HOLD.store(true, std::sync::atomic::Ordering::Relaxed);
    let from = ask_picture(panel);
    crate::stage::unhold(app);
    let Some(from) = from else { return Ok(None) };
    let name = keep_picture(Path::new(&from))?;
    let b = fs::read(icons().join(&name)).map_err(|_| "The picture couldn't be saved.")?;
    let (_, mime) = picture_type(&b).ok_or("That file isn't a picture Frosty can use.")?;
    use base64::Engine;
    let url = format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(b));
    Ok(Some(serde_json::json!({ "name": name, "url": url })))
}
pub fn choose_folder(app: &AppHandle) -> Option<String> {
    let owner = owner(app);
    sta(move || unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
        d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_PICKFOLDERS)?;
        d.SetTitle(w!("Choose a folder to search"))?;
        apps::allow_foreground();
        d.Show(owner.map(|h| HWND(h as *mut _)))?;
        Ok(apps::take(d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?))
    })
    .ok()
}
/// None when cancelled.
fn ask_picture(owner: Option<isize>) -> Option<String> {
    sta(move || unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
        d.SetTitle(w!("Choose a picture"))?;
        d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Pictures"), pszSpec: w!("*.png;*.jpg;*.jpeg;*.webp;*.gif;*.ico") }])?;
        apps::allow_foreground();
        d.Show(owner.map(|h| HWND(h as *mut _)))?;
        Ok(apps::take(d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?))
    })
    .ok()
}
fn keep_picture(from: &Path) -> Result<String, String> {
    let size = fs::metadata(from).map_err(|_| "That picture couldn't be opened.")?.len();
    if size > 8_000_000 {
        return Err("That picture is over 8 MB. Pick a smaller one.".into());
    }
    let b = fs::read(from).map_err(|_| "That picture couldn't be opened.")?;
    let (ext, _) = picture_type(&b).ok_or("That file isn't a picture Frosty can use.")?;
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    b.hash(&mut h);
    let name = format!("{:016x}.{ext}", h.finish());
    fs::create_dir_all(icons()).and_then(|_| fs::write(icons().join(&name), &b)).map_err(|_| "The picture couldn't be saved.")?;
    Ok(name)
}

/// Picture for "fs:<path>|<custom>": your own if set, or a thumbnail, or its normal icon.
pub fn icon(id: &str) -> Option<String> {
    let (path, custom) = id.strip_prefix("fs:")?.rsplit_once('|')?;
    allowed(path).ok()?;
    if !custom.is_empty() && !custom.contains(['/', '\\']) {
        if let Ok(b) = fs::read(icons().join(custom)) {
            use base64::Engine;
            if let Some((_, mime)) = picture_type(&b) {
                return Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(b)));
            }
        }
    }
    let tile = with(|d| d.book.tile(path).cloned());
    if let Some(t) = tile.as_ref().filter(|t| t.kind == Kind::App) {
        let t = tile_target(t);
        return search::shell(move || apps::picture(&t, 192, false)).flatten();
    }
    let real = tile.map(|t| t.target);
    let path = real.as_deref().unwrap_or(path);
    let ext = Path::new(path).extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
    let cloud = fs::symlink_metadata(path).map(|m| m.file_attributes() & (0x40_0000 | 0x1000) != 0).unwrap_or(false);
    let thumb = !cloud && PICTURES.contains(&ext.as_str());
    let t = apps::Target::Path(path.to_string());
    search::shell(move || apps::picture(&t, 192, thumb)).flatten()
}

pub fn info(path: &str) -> Option<Value> {
    if path.starts_with(OURS) {
        return with(|d| {
            let t = d.book.tile(path)?;
            let mut v = show(t, &d.book);
            v["stem"] = t.name.clone().into();
            v["ext"] = "".into();
            v["parent"] = t.parent.clone().into();
            v["ours"] = true.into();
            Some(v)
        });
    }
    allowed(path).ok()?;
    let p = Path::new(path);
    let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
    let e = Entry { path: path.into(), name: name.clone(), kind: if p.is_dir() { "folder" } else { "file" }, thumb: false };
    let mut v = with(|d| dress(&e, &d.book));
    let ext = suffix(path);
    v["stem"] = name[..name.len() - ext.len()].into();
    v["ext"] = ext.into();
    Some(v)
}

// ---------- the Files page ----------

fn places() -> Vec<Value> {
    let mut v = vec![json!({ "name": "My tiles", "path": OURS, "ours": true })];
    for (f, name) in [
        (&FOLDERID_Desktop, "Windows desktop"), (&FOLDERID_Documents, "Documents"), (&FOLDERID_Downloads, "Downloads"),
        (&FOLDERID_Pictures, "Pictures"), (&FOLDERID_Videos, "Videos"), (&FOLDERID_Music, "Music"),
    ] {
        if let Some(p) = known(f) {
            v.push(json!({ "name": name, "path": p.to_string_lossy() }));
        }
    }
    for c in b'A'..=b'Z' {
        let root = format!("{}:\\", c as char);
        let kind = unsafe { GetDriveTypeW(PCWSTR(HSTRING::from(root.as_str()).as_ptr())) };
        if kind == 3 || kind == 2 {
            v.push(json!({ "name": format!("{}: drive", c as char), "path": root, "drive": true }));
        }
    }
    v
}

/// What's in a Frosty folder ("frosty:...") or a real one.
pub fn browse(path: &str) -> Result<Value, String> {
    let path = if path.is_empty() { OURS } else { path };
    if path.starts_with(OURS) {
        return with(|d| {
            let mut crumbs = vec![];
            let mut at = path.to_string();
            while at != OURS && crumbs.len() < 50 {
                let t = d.book.tile(&at).ok_or("That folder isn't there any more.")?;
                crumbs.push(json!({ "name": t.name, "path": t.id }));
                at = t.parent.clone();
            }
            crumbs.push(json!({ "name": "My tiles", "path": OURS }));
            crumbs.reverse();
            let items: Vec<Value> = d.book.inside(path).map(|t| show(t, &d.book)).collect();
            Ok(json!({ "path": path, "ours": true, "crumbs": crumbs, "places": places(), "total": items.len(), "items": items }))
        });
    }
    let dir = PathBuf::from(path);
    if !dir.is_absolute() {
        return Err("That isn't a folder.".into());
    }
    let mut items = list(&dir).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => "Windows won't let Frosty look in there.".to_string(),
        std::io::ErrorKind::NotFound => "That folder isn't there any more.".into(),
        _ => "That folder couldn't be opened.".into(),
    })?;
    let total = items.len();
    items.truncate(1500);
    let label = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(p.to_string_lossy().trim_end_matches('\\').to_string());
    let mut crumbs: Vec<Value> = dir.ancestors().map(|a| json!({ "name": label(a), "path": a.to_string_lossy() })).collect();
    crumbs.reverse();
    let view: Vec<Value> = with(|d| {
        d.listed.extend(items.iter().map(|e| key(&e.path)));
        items.iter().map(|e| dress(e, &d.book)).collect()
    });
    Ok(json!({ "path": dir.to_string_lossy(), "crumbs": crumbs, "places": places(), "items": view, "total": total }))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pl(mon: usize, col: i32, row: i32) -> Place {
        Place { mon, col, row }
    }
    fn ids(n: &[&str]) -> Vec<(String, Size)> {
        n.iter().map(|x| (x.to_string(), Size::M)).collect()
    }
    #[test]
    fn placing() {
        let grids = [(3, 5), (6, 2), (3, 5)];
        // New ones fill the main monitor down each column.
        let (p, lost) = arrange(&ids(&["a", "b", "c"]), &BTreeMap::new(), &grids, 1, None);
        assert_eq!((p["a"], p["b"], p["c"], lost), (pl(1, 0, 0), pl(1, 0, 1), pl(1, 1, 0), 0));
        // A clash moves the later one to the nearest gap; the dropped one keeps its spot.
        let saved = BTreeMap::from([("a".into(), pl(0, 1, 1)), ("b".into(), pl(0, 1, 1))]);
        let (p, _) = arrange(&ids(&["a", "b"]), &saved, &grids, 1, Some("b"));
        assert_eq!(p["b"], pl(0, 1, 1));
        assert_eq!((p["a"].col - 1).abs() + (p["a"].row - 1).abs(), 1);
        // Unplugged monitor: still shown somewhere.
        let (p, lost) = arrange(&ids(&["a"]), &BTreeMap::from([("a".into(), pl(2, 0, 0))]), &grids[..2], 1, None);
        assert_eq!((p["a"].mon, lost), (1, 0));
        // More than everything can hold is counted, never silently dropped.
        let many: Vec<(String, Size)> = (0..50).map(|i| (format!("{i:02}"), Size::M)).collect();
        let (p, lost) = arrange(&many, &BTreeMap::new(), &grids, 1, None);
        assert_eq!((p.len(), lost), (42, 8));
        // Large tiles never overlap others.
        let mut big = ids(&["a", "b", "c", "d"]);
        big[1].1 = Size::L;
        let (p, _) = arrange(&big, &BTreeMap::new(), &grids, 1, None);
        let all: Vec<_> = big.iter().flat_map(|(k, s)| cells(&p[k], *s)).collect();
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), 7);
    }
    #[test]
    fn dropping_trades_places() {
        let mut b = Book { places: BTreeMap::from([("a".into(), pl(0, 0, 0)), ("b".into(), pl(1, 2, 2))]), ..Default::default() };
        let now = b.places.clone();
        put(&mut b, &now, "a", pl(1, 2, 2));
        assert_eq!((b.places["a"], b.places["b"]), (pl(1, 2, 2), pl(0, 0, 0)));
    }
    #[test]
    fn names() {
        for bad in ["", "  ", "a/b", "what?", "con", "COM1.txt", "end.", "tab\t"] {
            assert!(bad_name(bad).is_some(), "{bad:?}");
        }
        for ok in ["My Folder", "v1.2 final", "日本語", "console", "RAY$CARZ"] {
            assert!(bad_name(ok).is_none(), "{ok:?}");
        }
        assert_eq!(color("#A9d8FF"), Some("#a9d8ff".into()));
        assert!(color("#fff").is_none() && color("red;}").is_none() && color("#12345é").is_none());
    }
    #[test]
    fn renaming_is_safe() {
        let d = std::env::temp_dir().join("frosty-rename");
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("Beats")).unwrap();
        fs::write(d.join("one.txt"), "one").unwrap();
        fs::write(d.join("two.txt"), "two").unwrap();
        let p = |n: &str| d.join(n).to_string_lossy().to_string();
        assert!(rename_file(&p("one.txt"), "two").is_err());
        assert_eq!(fs::read_to_string(p("two.txt")).unwrap(), "two"); // untouched
        assert_eq!(rename_file(&p("one.txt"), "three").unwrap(), p("three.txt")); // keeps its type
        assert_eq!(fs::read_to_string(p("three.txt")).unwrap(), "one");
        assert_eq!(rename_file(&p("Beats"), "Loops").unwrap(), p("Loops"));
        let l = list(&d).unwrap();
        assert_eq!(l.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["Loops", "three.txt", "two.txt"]);
    }
    #[test]
    fn looks_follow_files() {
        let look = Look { color: Some("#ff0000".into()), ..Default::default() };
        let mut b = Book { looks: BTreeMap::from([("c:\\d\\a".into(), look.clone()), ("c:\\d\\a\\x.txt".into(), look.clone()), ("c:\\d\\ab".into(), look)]), ..Default::default() };
        follow(&mut b, "C:\\D\\A", "C:\\D\\New");
        assert_eq!(b.looks.keys().collect::<Vec<_>>(), ["c:\\d\\ab", "c:\\d\\new", "c:\\d\\new\\x.txt"]);
        b.version = 2;
        b.add(Kind::File, "Song", "C:\\D\\New\\Song.wav", OURS, Look::default());
        follow(&mut b, "C:\\D\\New", "D:\\Beats");
        assert_eq!(b.tiles[0].target, "D:\\Beats\\Song.wav");
        let f = std::env::temp_dir().join("frosty-desktop-test.json");
        save(&b, &f);
        assert_eq!(load(&f), b);
    }
    #[test]
    fn starts_empty() {
        let f = std::env::temp_dir().join("frosty-none").join("desktop.json");
        assert!(load(&f).tiles.is_empty());
        // The 0.3 file put real files on the desktop; those go, looks stay, and it's kept.
        let d = std::env::temp_dir().join("frosty-v1");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("desktop.json"), r##"{"looks":{"c:\\a":{"color":"#ff0000","size":"l"}},"places":{"c:\\a":{"mon":1,"col":2,"row":3}}}"##).unwrap();
        let b = load(&d.join("desktop.json"));
        assert_eq!((b.version, b.tiles.len(), b.places.len(), b.looks.len()), (2, 0, 0, 1));
        assert!(d.join("desktop.v1.json").exists());
    }
    #[test]
    fn folders_and_links() {
        let mut b = Book { version: 2, ..Default::default() };
        let none = Look::default;
        let games = b.add(Kind::Folder, "  Games ", "", OURS, none()).unwrap();
        assert_eq!(b.tiles[0].name, "Games");
        let inner = b.add(Kind::Folder, "Old", "", &games, none()).unwrap();
        let steam = b.add(Kind::App, "Steam", "app:Steam", &games, none()).unwrap();
        assert!(b.add(Kind::App, "Steam", "app:steam", &games, none()).is_none()); // already there
        assert!(b.add(Kind::App, "Steam", "app:Steam", &inner, none()).is_some()); // fine elsewhere
        assert!(b.add(Kind::App, "X", "app:x", &steam, none()).is_none()); // an app isn't a folder
        assert!(b.add(Kind::Folder, "   ", "", OURS, none()).is_none());
        // A folder can't go inside itself.
        assert!(!b.reparent(&games, &inner) && !b.reparent(&games, &games));
        b.order(&games, &[steam.clone(), inner.clone()]);
        assert_eq!(b.inside(&games).map(|t| t.id.clone()).collect::<Vec<_>>(), [steam.clone(), inner.clone()]);
        assert!(b.reparent(&steam, OURS));
        assert_eq!(b.inside(OURS).count(), 2);
        assert_eq!(b.take(&games), 3); // the folder, the one inside, and what that held
        assert_eq!(b.tiles.len(), 1);
        assert_eq!((link_name("C:\\x\\OBS Studio.lnk"), link_name("D:\\"), link_name("C:\\notes.txt")), ("OBS Studio".into(), "D:".into(), "notes.txt".into()));
    }
    #[test]
    fn pictures() {
        let d = std::env::temp_dir().join("frosty-pics");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("fake.png"), "not a picture").unwrap();
        assert!(keep_picture(&d.join("fake.png")).is_err());
        assert!(keep_picture(&d.join("gone.png")).is_err());
        assert_eq!(picture_type(b"RIFF1234WEBPVP8 ").unwrap().0, "webp");
    }
    #[test]
    fn grid_fits_each_monitor() {
        let c = config::Config::default();
        for (w, h, s) in [(1080, 1920, 1.0), (3440, 1440, 1.25)] {
            let m = Mon { rect: RECT { left: 0, top: 0, right: w, bottom: h }, scale: s };
            let g = grid(&m, &c);
            assert!(g.left >= 0.0 && g.left + g.cols as f64 * g.cell_w <= w as f64 / s);
            assert!(g.top >= c.bar.height && g.top + g.rows as f64 * g.cell_h <= h as f64 / s);
            assert!(g.cols >= 7 && g.rows >= 6);
        }
    }
}
