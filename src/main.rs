#![windows_subsystem = "windows"]

#[macro_use]
mod log;

mod apps;
mod audio;
mod capture;
mod cleanup;
mod config;
mod deck;
mod desktop;
mod ending;
mod engine;
mod games;
mod layout;
mod monitors;
mod options;
mod pad;
mod procs;
mod screens;
mod search;
mod stage;
mod system;
mod taskbar;
mod tray;
mod update;
mod vitals;

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub static QUITTING: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
pub struct State {
    pub config: config::Config,
    pub theme: Value,
    pub error: String,
    pub wallpaper: bool,
    pub items: Vec<apps::Item>,
    pub title: String,
    pub icons: HashMap<String, String>,
    pub targets: HashMap<String, Option<apps::Target>>,
    pub geom: HashMap<String, Value>,
    pub open_exes: HashSet<String>,
    pub tasks: HashSet<String>,
    pub panel: stage::Panel,
    pub stage: stage::Stage,
}
pub type Shared = Mutex<State>;

// ---------- commands (async, so none of them run on the interface thread) ----------

#[tauri::command]
async fn boot(app: AppHandle, window: WebviewWindow) -> Value {
    let st = app.state::<Shared>();
    let s = st.lock().unwrap();
    json!({
        "look": s.look(), "apps": s.clone_view(), "geom": s.geom.get(window.label()),
        "vitals": vitals::LATEST.lock().unwrap().clone(),
        "bar_out": layout::index(window.label()).and_then(|i| screens::SCREENS.lock().unwrap().get(i).map(|s| s.bar_state == screens::Dock::Shown)),
        "paused": vitals::QUIET.load(Relaxed),
        "user": std::env::var("USERNAME").unwrap_or_default(),
    })
}

/// Icon for anything the interface shows: dock apps, installed apps, results, tasks.
#[tauri::command]
async fn icon(app: AppHandle, id: String) -> String {
    let st = app.state::<Shared>();
    if let Some(i) = st.lock().unwrap().icons.get(&id) {
        return i.clone();
    }
    if id.starts_with("fs:") {
        let png = desktop::icon(&id).unwrap_or_default();
        // Your own pictures are already on disk, so don't hold a second copy.
        if id.ends_with('|') {
            st.lock().unwrap().icons.insert(id, png.clone());
        }
        return png;
    }
    if id.starts_with("app:") || id == "system" || id == "frosty" {
        // Something in the mixer.
        let exe = audio::ICONS.lock().unwrap().as_ref().and_then(|m| m.get(&id).cloned()).filter(|e| !e.is_empty());
        let Some(exe) = exe else { return String::new() };
        return search::shell(move || apps::icon_png(&apps::Target::Path(exe), 64)).flatten().unwrap_or_default();
    }
    let target = match id.strip_prefix("exe:") {
        Some(exe) if st.lock().unwrap().tasks.contains(&id) => Some(apps::Target::Path(exe.to_string())),
        _ => search::target(&id),
    };
    let Some(t) = target else { return String::new() };
    let png = search::shell(move || apps::icon_png(&t, 64)).flatten().unwrap_or_default();
    let mut s = st.lock().unwrap();
    if s.icons.len() > 3000 {
        s.icons.retain(|k, _| k.starts_with("pin:")); // long uptimes and lots of searching
    }
    s.icons.insert(id, png.clone());
    png
}

/// Left click on a dock icon with zero or one window.
#[tauri::command]
async fn click_app(app: AppHandle, id: String) {
    let (item, target) = {
        let st = app.state::<Shared>();
        let s = st.lock().unwrap();
        (s.items.iter().find(|i| i.id == id).cloned(), s.targets.get(&id).cloned().flatten())
    };
    let Some(item) = item else { return };
    match item.windows.first() {
        Some(w) if item.active => apps::minimize(w.hwnd),
        Some(w) => apps::activate(w.hwnd),
        None => {
            if let Some(t) = target {
                apps::launch(t)
            }
        }
    }
}
#[tauri::command]
async fn launch_app(app: AppHandle, id: String) {
    let t = app.state::<Shared>().lock().unwrap().targets.get(&id).cloned().flatten();
    if let Some(t) = t {
        apps::launch(t);
    }
}

/// Only windows that are in the dock right now can be acted on.
fn known(app: &AppHandle, hwnd: isize) -> bool {
    app.state::<Shared>().lock().unwrap().items.iter().any(|i| i.windows.iter().any(|w| w.hwnd == hwnd))
}
#[tauri::command]
async fn focus_window(app: AppHandle, hwnd: isize) {
    if known(&app, hwnd) {
        apps::activate(hwnd)
    }
}
#[tauri::command]
async fn close_window(app: AppHandle, hwnd: isize) {
    if known(&app, hwnd) {
        apps::close(hwnd)
    }
}

/// Notes from the pages: errors, and how the last open went.
#[tauri::command]
async fn note(window: WebviewWindow, text: String) {
    log!(window.label(), "{}", text.chars().take(600).collect::<String>());
}

/// The dock's icons need this much room.
#[tauri::command]
async fn dock_size(app: AppHandle, window: WebviewWindow, w: f64) {
    let cfg = app.state::<Shared>().lock().unwrap().config.clone();
    let mut l = screens::SCREENS.lock().unwrap();
    if let Some(s) = layout::index(window.label()).and_then(|i| l.get_mut(i)) {
        s.dock_w = w;
        screens::place_dock(s, &cfg);
    }
}

/// Where the bar's glass boxes are, so the mouse can pass between them.
#[tauri::command]
async fn bar_boxes(window: WebviewWindow, boxes: Vec<(f64, f64)>) {
    let mut l = screens::SCREENS.lock().unwrap();
    if let Some(s) = layout::index(window.label()).and_then(|i| l.get_mut(i)) {
        s.bar_boxes = boxes;
    }
}

/// Where the tiles are, so everything between them can belong to the wallpaper.
#[tauri::command]
async fn home_boxes(window: WebviewWindow, boxes: Vec<[f64; 4]>) {
    let mut l = screens::SCREENS.lock().unwrap();
    if let Some(s) = layout::index(window.label()).and_then(|i| l.get_mut(i)) {
        s.tiles = boxes;
    }
}

#[tauri::command]
async fn all_apps() -> Vec<search::App> {
    search::all_apps()
}
#[tauri::command]
async fn search_for(q: String) -> search::Results {
    search::query(&q)
}
#[tauri::command]
async fn open_result(app: AppHandle, id: String) {
    let t = match id.strip_prefix("web:") {
        Some(q) => {
            let base = app.state::<Shared>().lock().unwrap().config.search_url.clone();
            base.starts_with("http").then(|| apps::Target::Path(format!("{base}{}", search::encode(q))))
        }
        None => search::target(&id),
    };
    if let Some(t) = t {
        apps::launch(t);
        stage::close(&app);
    }
}
#[tauri::command]
async fn reveal(app: AppHandle, id: String) {
    if let (true, Some(apps::Target::Path(p))) = (id.starts_with("file:"), search::target(&id)) {
        apps::launch(apps::Target::Run("explorer.exe".into(), format!("/select,\"{p}\"")));
        stage::close(&app);
    }
}

#[tauri::command]
async fn end_task(id: String) {
    log!("tasks", "end {}", id.rsplit('\\').next().unwrap_or(""));
    vitals::send(vitals::Msg::End(id));
}
#[tauri::command]
async fn cleanup_plan(app: AppHandle) -> Value {
    cleanup::plan(&app)
}
#[tauri::command]
async fn cleanup_run(app: AppHandle, on: Vec<String>, off: Vec<String>) -> Value {
    cleanup::run(&app, on, off)
}
#[tauri::command]
async fn cleanup_end(keys: Vec<String>) {
    cleanup::end_hidden(keys)
}
#[tauri::command]
async fn media(what: String) {
    log!("media", "{what}");
    vitals::send(vitals::Msg::Media(what));
}
#[tauri::command]
async fn set_volume(pct: u32) {
    system::set_volume(pct)
}
#[tauri::command]
async fn set_mute(mute: bool) {
    system::set_mute(mute);
    vitals::send(vitals::Msg::Poll);
}

// ---------- the mixer ----------

#[tauri::command]
async fn mixer_state(eq: Option<String>) -> Value {
    audio::watch(true, eq.as_deref().unwrap_or_default());
    audio::look()
}
/// Said every couple of seconds while the mixer is on screen, so levels keep coming.
#[tauri::command]
async fn mixer_watch(on: bool, eq: Option<String>) {
    audio::watch(on, eq.as_deref().unwrap_or_default())
}
#[tauri::command]
async fn mixer_set(key: String, what: String, value: Value) {
    match (what.as_str(), value.as_f64(), value.as_bool(), value.as_str()) {
        ("vol", Some(v), ..) => audio::send(audio::Cmd::Vol(key, (v / 100.0) as f32)),
        ("mute", _, Some(on), _) => audio::send(audio::Cmd::Mute(key, Some(on))),
        ("device", .., Some(id)) => audio::send(audio::Cmd::Device(id.into())),
        _ => {}
    }
}
#[tauri::command]
async fn eq_get(app: AppHandle, key: String) -> Value {
    let st = app.state::<Shared>();
    let s = st.lock().unwrap();
    json!({ "eq": s.config.audio.eq.get(&key).cloned().unwrap_or_default(), "presets": s.config.audio.presets,
            "all": s.config.audio.eq.iter().map(|(k, e)| json!({ "key": k, "on": e.on, "preset": e.preset })).collect::<Vec<_>>() })
}
/// Changes one app's EQ. While a point is being dragged nothing is saved yet.
fn eq_change(app: &AppHandle, key: &str, keep: bool, f: impl FnOnce(&mut audio::dsp::Eq)) {
    if !key.starts_with("app:") {
        return;
    }
    let saved = {
        let st = app.state::<Shared>();
        let mut s = st.lock().unwrap();
        let mut e = s.config.audio.eq.remove(key).unwrap_or_default();
        let was = e.on;
        f(&mut e);
        if e.on != was {
            log!("eq", "{} for {}", if e.on { "on" } else { "off" }, key.rsplit('\\').next().unwrap_or(key));
        }
        s.config.audio.eq.insert(key.into(), e.sane());
        (keep && s.error.is_empty()).then(|| s.config.clone())
    };
    if let Some(c) = saved {
        config::save(&c);
    }
    audio::send(audio::Cmd::Eq(key.into()));
}
#[tauri::command]
async fn eq_set(app: AppHandle, key: String, eq: audio::dsp::Eq, keep: bool) {
    eq_change(&app, &key, keep, |e| *e = eq);
}
/// Keeps an EQ under a name, or forgets it.
#[tauri::command]
async fn eq_preset(app: AppHandle, name: String, eq: Option<audio::dsp::Eq>) -> Result<(), String> {
    let name: String = name.trim().chars().take(40).collect();
    if name.is_empty() {
        return Err("Give it a name first.".into());
    }
    change(&app, true, |c, _| {
        c.audio.presets.retain(|p| !p.preset.eq_ignore_ascii_case(&name));
        if let Some(e) = eq {
            c.audio.presets.push(audio::dsp::Eq { preset: name, on: false, ..e }.sane());
            let n = c.audio.presets.len();
            c.audio.presets.drain(..n.saturating_sub(40));
        }
        Some(options::After::default())
    })
}
/// Turns off every EQ, or just takes apps out of the list.
#[tauri::command]
async fn eq_forget(app: AppHandle, key: String) -> Result<(), String> {
    change(&app, true, |c, _| { c.audio.eq.remove(&key); Some(options::After::default()) })?;
    audio::send(audio::Cmd::Eq(key));
    Ok(())
}

#[tauri::command]
async fn deck_state() -> Value {
    deck::state()
}
#[tauri::command]
async fn deck_install() -> Result<(), String> {
    deck::install()
}

#[tauri::command]
async fn tray_state(app: AppHandle) -> Value {
    let (wifi, bt) = vitals::radios();
    json!({ "wifi": wifi, "bluetooth": bt, "battery": system::battery(), "icons": tray_icons(app).await })
}
#[tauri::command]
async fn tray_icons(app: AppHandle) -> Vec<tray::View> {
    let on = app.state::<Shared>().lock().unwrap().config.tray_icons;
    if on { tray::view() } else { vec![] }
}
#[tauri::command]
async fn tray_click(id: String, button: String) {
    tray::click(&id, &button)
}
#[tauri::command]
async fn set_radio(wifi: bool, on: bool) -> bool {
    let ok = vitals::set_radio(wifi, on);
    log!("radio", "{} on {on}: allowed {ok}", if wifi { "wifi" } else { "bluetooth" });
    ok
}
#[tauri::command]
async fn power(app: AppHandle, what: String) {
    log!("app", "power: {what}");
    stage::close(&app);
    system::power(&what)
}

#[tauri::command]
async fn open_stage(app: AppHandle, window: WebviewWindow, page: String) {
    let on = layout::index(window.label());
    if ["start", "games", "files", "search", "tasks", "settings"].contains(&page.as_str()) {
        stage::open(&app, &page, on);
    }
}
/// The stage changed page by itself.
#[tauri::command]
async fn stage_page(app: AppHandle, page: String) {
    vitals::TASKS.store(page == "tasks", Relaxed);
    if page == "tasks" {
        vitals::send(vitals::Msg::Poll);
    }
    app.state::<Shared>().lock().unwrap().stage.set_page(page);
}
#[tauri::command]
async fn stage_ready(app: AppHandle, turn: u32) {
    stage::ready(&app, turn)
}
#[tauri::command]
async fn close_stage(app: AppHandle) {
    stage::close(&app)
}
#[tauri::command]
async fn open_panel(app: AppHandle, window: WebviewWindow, kind: String, id: Option<String>, x: f64, y: Option<f64>, size: Option<[f64; 2]>) {
    if kind == "desk" && window.label().starts_with("home") {
        return stage::desk_menu(&app, window.label());
    }
    stage::open_panel(&app, window.label(), &kind, id, x, y, size)
}
#[tauri::command]
async fn measure_panel(app: AppHandle, turn: u32, w: f64, h: f64) -> Vec<u8> {
    stage::measure_panel(&app, turn, w, h)
}
#[tauri::command]
async fn show_panel(app: AppHandle, turn: u32) {
    stage::show_panel(&app, turn)
}
#[tauri::command]
async fn close_panel(app: AppHandle) {
    stage::hide_panel(&app)
}

// ---------- desktop ----------

#[tauri::command]
async fn desk_state(app: AppHandle, window: WebviewWindow) -> Value {
    layout::index(window.label()).map(|i| desktop::view(&app, i)).unwrap_or_default()
}
#[tauri::command]
async fn desk_drag(app: AppHandle, path: String, dx: f64, dy: f64, done: bool) {
    desktop::drag(&app, &path, dx, dy, done)
}
#[tauri::command]
async fn open_files(app: AppHandle, window: WebviewWindow, path: String) {
    let on = layout::index(window.label());
    stage::open_files(&app, &path, on)
}
#[tauri::command]
async fn browse(path: String) -> Result<Value, String> {
    desktop::browse(&path)
}
#[tauri::command]
async fn item_info(path: String) -> Option<Value> {
    desktop::info(&path)
}
#[tauri::command]
async fn open_item(app: AppHandle, path: String) -> Result<(), String> {
    apps::launch(desktop::target(&path)?);
    stage::close(&app);
    Ok(())
}
#[tauri::command]
async fn show_item(app: AppHandle, path: String) {
    if let Ok(apps::Target::Path(path)) = desktop::target(&path) {
        apps::launch(apps::Target::Run("explorer.exe".into(), format!("/select,\"{path}\"")));
        stage::close(&app);
    }
}
#[tauri::command]
async fn rename_item(app: AppHandle, path: String, name: String) -> Result<String, String> {
    desktop::rename(&app, &path, &name)
}
#[tauri::command]
async fn delete_item(app: AppHandle, path: String) -> Result<(), String> {
    desktop::remove(&app, &path)
}
#[tauri::command]
async fn new_folder(app: AppHandle, dir: String) -> Result<String, String> {
    desktop::new_folder(&app, &dir)
}
fn size(s: &str) -> desktop::Size {
    match s {
        "s" => desktop::Size::S,
        "l" => desktop::Size::L,
        _ => desktop::Size::M,
    }
}
#[tauri::command]
async fn tile_create(app: AppHandle, parent: String, name: String, size: String, color: Option<String>, icon: Option<String>, fit: Option<String>) -> Result<(), String> {
    let look = desktop::Look { color: color.as_deref().and_then(desktop::color), icon, size: self::size(&size), fit: fit.as_deref().and_then(options::fit) };
    desktop::create(&app, &parent, &name, look)
}
/// A picture for a folder that's still being made.
#[tauri::command]
async fn choose_picture(app: AppHandle) -> Result<Option<Value>, String> {
    desktop::choose_picture(&app)
}
#[tauri::command]
async fn tile_apps(app: AppHandle, parent: String, ids: Vec<String>) -> usize {
    desktop::add_apps(&app, &parent, &ids)
}
#[tauri::command]
async fn tile_files(app: AppHandle, parent: String, folders: bool) -> Result<(), String> {
    desktop::add_files(&app, &parent, folders)
}
#[tauri::command]
async fn tile_move(app: AppHandle, path: String, parent: String) {
    desktop::move_tile(&app, &path, &parent)
}
#[tauri::command]
async fn tile_order(app: AppHandle, parent: String, ids: Vec<String>) {
    desktop::order(&app, &parent, &ids)
}
#[tauri::command]
async fn pick_icon(app: AppHandle, path: String) -> Result<(), String> {
    desktop::pick_icon(&app, &path)
}
#[tauri::command]
async fn set_look(app: AppHandle, path: String, what: String, value: Option<String>) -> Result<(), String> {
    desktop::set_look(&app, &path, |l| match what.as_str() {
        "color" => l.color = value.as_deref().and_then(desktop::color),
        "size" => l.size = size(value.as_deref().unwrap_or("m")),
        "fit" => l.fit = value.as_deref().and_then(options::fit),
        "icon" => l.icon = None,
        _ => {}
    })
}
/// Every tile back to one size and one picture style: the ones in Settings.
#[tauri::command]
async fn tile_match(app: AppHandle) {
    desktop::match_all(&app)
}
#[tauri::command]
async fn widget_add(app: AppHandle, kind: String) -> Result<(), String> {
    desktop::add_widget(&app, &kind)
}
/// What you wrote in a note, ticked off a list, or set a timer to.
#[tauri::command]
async fn widget_save(app: AppHandle, id: String, data: Value) -> Result<(), String> {
    desktop::save_widget(&app, &id, data)
}

/// A setting changed from a menu or the Settings page. Shows at once; saved when `keep`.
#[tauri::command]
async fn set_option(app: AppHandle, name: String, value: Value, keep: bool) -> Result<(), String> {
    change(&app, keep, |c, t| options::set(c, t, &name, &value))?;
    if name.starts_with("deck.") {
        log!("deck", "{name} is now {value}");
        deck::apply(&app);
    }
    Ok(())
}
/// What the guide needs to know: the version, and what's been answered before.
#[tauri::command]
async fn guide_state(app: AppHandle) -> Value {
    let (search, art) = games::with(|l| (l.search, l.art));
    let asked = app.state::<Shared>().lock().unwrap().config.deck.asked;
    json!({ "version": update::VERSION, "search": search, "art": art, "asked": asked })
}
/// The guide for this version has been shown.
#[tauri::command]
async fn seen_news(app: AppHandle) -> Result<(), String> {
    change(&app, true, |c, _| {
        (c.welcomed, c.seen) = (true, update::VERSION.into());
        Some(options::After::default())
    })
}
/// Puts one tab of the Settings page back to how it came.
#[tauri::command]
async fn reset_options(app: AppHandle, tab: String) -> Result<(), String> {
    log!("action", "reset {tab} settings");
    change(&app, true, |c, t| options::reset(c, t, &tab))
}
fn change(app: &AppHandle, keep: bool, f: impl FnOnce(&mut config::Config, &mut Value) -> Option<options::After>) -> Result<(), String> {
    let (look, after, cfg) = {
        let st = app.state::<Shared>();
        let mut g = st.lock().unwrap();
        let s = &mut *g;
        if !s.error.is_empty() {
            return Err("Fix the mistake in your settings file first.".into());
        }
        let Some(after) = f(&mut s.config, &mut s.theme) else { return Err("That setting didn't work.".into()) };
        if keep {
            config::save(&s.config);
            if after.theme {
                config::save_theme(&s.config.theme, &s.theme);
            }
        }
        engine::WIN_KEY.store(s.config.win_key, Relaxed);
        (s.look(), after, s.config.clone())
    };
    let _ = app.emit("config", look);
    if cfg.tray_icons {
        tray::start(app);
    }
    if after.relayout && keep {
        if let Some(t) = engine::TX.get() {
            let _ = t.send(engine::Msg::Relayout);
        }
    }
    if after.search {
        search::forget();
        search::refresh(&cfg);
    }
    if !after.theme {
        desktop::refresh(app);
    }
    Ok(())
}
/// Lets you choose a folder for search. None when cancelled.
#[tauri::command]
async fn choose_folder(app: AppHandle) -> Option<String> {
    desktop::choose_folder(&app)
}

// ---------- games ----------

#[tauri::command]
async fn games_state() -> Value {
    games::view()
}
#[tauri::command]
async fn games_recent() -> Vec<Value> {
    games::recent(6)
}
#[tauri::command]
async fn games_systems() -> Value {
    games::all_systems()
}
/// Your answer to whether Frosty may look for games, or fetch artwork.
#[tauri::command]
async fn games_allow(what: String, yes: bool) {
    games::answer(&what, yes)
}
#[tauri::command]
async fn games_look() {
    std::thread::spawn(|| games::look(true));
}
/// Everything for a game's own page. The slower parts come in game_facts and game_trophies.
#[tauri::command]
async fn game_info(id: String) -> Option<Value> {
    let g = games::with(|l| l.game(&id).cloned())?;
    let sys = games::with(|l| l.shelf(&g.shelf).map(|s| (s.name.clone(), s.system.clone(), s.player.clone())))?;
    let args = match &g.run {
        games::Run::Exe { args, .. } => Some(args.clone()),
        _ => None,
    };
    let emu = games::systems::emu(&sys.2).map(|e| e.name.to_string()).or_else(|| sys.2.rsplit('\\').next().filter(|f| !f.is_empty()).map(|f| f.trim_end_matches(".exe").to_string()));
    Some(json!({ "game": g, "info": games::art::info(&id), "shelf": sys.0, "system": sys.1, "machine": games::art::machine(&sys.1), "player": emu, "args": args, "pc": games::facts::pc() }))
}
#[tauri::command]
async fn game_facts(id: String) -> Option<Value> {
    let g = games::with(|l| l.game(&id).cloned())?;
    Some(games::facts::of(&g))
}
#[tauri::command]
async fn game_trophies(id: String) -> Result<Value, String> {
    let g = games::with(|l| l.game(&id).cloned()).ok_or("That game isn't in your library any more.")?;
    games::trophies::of(&g)
}
#[tauri::command]
async fn trophies() -> Value {
    games::trophies::showcase()
}
#[tauri::command]
async fn game_play(window: WebviewWindow, app: AppHandle, id: String, disc: Option<usize>) -> Result<(), String> {
    let from = (window.label() == "stage").then(|| stage::on(&app));
    games::play::start(&id, disc.unwrap_or(0), from)
}
#[tauri::command]
async fn game_set(id: String, what: String, value: Value) -> Result<(), String> {
    games::set(&id, &what, &value)
}
#[tauri::command]
async fn game_remove(id: String) {
    games::remove(&id)
}
#[tauri::command]
async fn game_folder(id: String) {
    let at = games::with(|l| l.game(&id).map(|g| match &g.run {
        games::Run::Rom(p) => format!("/select,\"{p}\""),
        games::Run::Exe { path, .. } => format!("/select,\"{path}\""),
        _ => format!("\"{}\"", g.dir),
    }));
    if let Some(a) = at.filter(|a| a.len() > 2) {
        apps::launch(apps::Target::Run("explorer.exe".into(), a));
    }
}
#[tauri::command]
async fn shelf_set(id: String, what: String, value: Value) -> Result<(), String> {
    games::set_shelf(&id, &what, &value)
}
#[tauri::command]
async fn shelf_new(system: String, name: String, color: String, player: String) -> Result<String, String> {
    games::new_shelf(&system, &name, &color, &player)
}
/// Brings every hidden game back.
#[tauri::command]
async fn games_unhide() {
    games::change(|l| l.games.iter_mut().for_each(|g| g.hidden = false));
}
/// Opens the launcher a shelf of your own was made for.
#[tauri::command]
async fn shelf_open(id: String) {
    let p = games::with(|l| l.shelf(&id).map(|s| s.player.clone())).unwrap_or_default();
    if std::path::Path::new(&p).is_file() {
        apps::launch(apps::Target::Path(p));
    }
}
/// Adds a folder's games, now and whenever Frosty looks again. Gives back how many were new.
#[tauri::command]
async fn shelf_folder(app: AppHandle, id: String) -> Result<Option<usize>, String> {
    let sys = games::with(|l| l.shelf(&id).map(|s| (s.system.clone(), s.folders.clone()))).ok_or("That shelf isn't there any more.")?;
    let Some(p) = desktop::choose(&app, "folder", "Choose a folder of games") else { return Ok(None) };
    let mut l = sys.1;
    if !l.contains(&p) {
        l.push(p.clone());
    }
    games::set_shelf(&id, "folders", &json!(l))?;
    let n = games::add_from(&id, &sys.0, std::path::Path::new(&p));
    games::art::start();
    Ok(Some(n))
}
#[tauri::command]
async fn shelf_file(app: AppHandle, id: String) -> Result<Option<String>, String> {
    let Some(p) = desktop::choose(&app, "file", "Choose a game") else { return Ok(None) };
    games::add_file(&id, &p).map(Some)
}
#[tauri::command]
async fn music_list(shelf: String) -> Vec<Value> {
    games::music::list(&shelf)
}
/// Lets you choose the launcher's music, or none. True when something changed.
#[tauri::command]
async fn music_choose(app: AppHandle, what: String) -> bool {
    let at = match what.as_str() {
        "none" => String::new(),
        "folder" => match desktop::choose(&app, "folder", "Choose a folder of music") { Some(p) => p, None => return false },
        _ => match desktop::choose(&app, "song", "Choose a song") { Some(p) => p, None => return false },
    };
    games::change(|l| l.music = at);
    true
}
/// Lets you choose a picture or a program. None when cancelled.
#[tauri::command]
async fn choose_path(app: AppHandle, what: String) -> Option<String> {
    desktop::choose(&app, &what, match what.as_str() { "exe" => "Choose a program", "song" => "Choose a song", "folder" => "Choose a folder", _ => "Choose a picture" })
}
#[tauri::command]
async fn games_account(what: String, value: String) -> Result<(), String> {
    games::set_account(&what, &value)
}
#[tauri::command]
async fn ra_link(user: String, key: String) -> Result<(), String> {
    games::trophies::link(&user, &key)
}
/// A web page about a game, in your browser. Only the sites Frosty itself uses.
#[tauri::command]
async fn open_link(app: AppHandle, url: String) {
    let ok = ["https://retroachievements.org/", "https://store.steampowered.com/app/", "https://www.steamgriddb.com/", "https://www.youtube.com/", "https://gamesdb.launchbox-app.com/"];
    if ok.iter().any(|o| url.starts_with(o)) && !url.contains(char::is_whitespace) {
        apps::launch(apps::Target::Path(url));
        stage::close(&app);
    }
}

// ---------- controllers ----------

#[tauri::command]
async fn pads() -> Value {
    json!({ "list": pad::list(), "game_bar": pad::game_bar() })
}
#[tauri::command]
async fn pad_light(color: String) {
    pad::light(&color)
}
#[tauri::command]
async fn pad_buzz(strong: bool) {
    pad::buzz(strong)
}
#[tauri::command]
async fn pad_point(app: AppHandle, window: WebviewWindow, x: f64, y: f64) {
    pad::point(&app, window.label(), x, y)
}
#[tauri::command]
async fn game_bar(on: bool) {
    pad::set_game_bar(on)
}
#[tauri::command]
async fn media_art() -> String {
    vitals::cover()
}

#[tauri::command]
async fn tidy(app: AppHandle) {
    desktop::tidy(&app)
}

#[tauri::command]
async fn action(app: AppHandle, name: String) {
    log!("action", "{name}");
    let open = |p: &str| apps::launch(apps::Target::Path(p.to_string()));
    match name.as_str() {
        "notifications" => apps::win_key(Some(VK_N)),
        "settings" => open("ms-settings:"),
        "sound" => open("ms-settings:sound"),
        "network" => open("ms-settings:network"),
        "bluetooth" => open("ms-settings:bluetooth"),
        "desktop" => open("shell:Desktop"),
        "edit_layout" => open(&config::config_path().to_string_lossy()),
        "edit_theme" => {
            let t = app.state::<Shared>().lock().unwrap().config.theme.clone();
            open(&config::theme_path(&t).to_string_lossy())
        }
        "taskbar" => {
            let want = !engine::TASKBAR_WANTED.load(Relaxed);
            engine::TASKBAR_WANTED.store(want, Relaxed);
            if want {
                taskbar::show()
            } else {
                taskbar::hide()
            }
            if let Some(t) = engine::TX.get() {
                let _ = t.send(engine::Msg::Relayout);
            }
        }
        "quit" => quit(&app, "Close Frosty in the menu"),
        _ => {}
    }
}

#[tauri::command]
async fn update_state() -> Value {
    update::state()
}
/// Check for updates, and install one if there is one.
#[tauri::command]
async fn update_now(app: AppHandle) {
    std::thread::spawn(move || update::run(&app));
}

pub fn fail(text: &str) {
    unsafe {
        MessageBoxW(None, &windows::core::HSTRING::from(text), w!("FrostyFE"), MB_ICONERROR);
    }
}

pub fn quit(app: &AppHandle, why: &str) {
    log!("app", "closing: {why}");
    QUITTING.store(true, Relaxed);
    ending::note(why);
    audio::close();
    for (l, w) in app.webview_windows() {
        if layout::index(&l).is_some() {
            if let Some(h) = layout::hwnd(&w) {
                layout::release(h);
            }
        }
    }
    taskbar::restore();
    app.exit(0);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("--watchdog") => return taskbar::watchdog(args.get(2).and_then(|p| p.parse().ok()).unwrap_or(0)),
        Some("--restore") => {
            taskbar::restore();
            return audio::restore();
        }
        _ => {}
    }
    // One copy at a time.
    let _lock = unsafe { CreateMutexW(None, true, w!("FrostyFE-running")) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return;
    }

    log::start();
    log!("app", "FrostyFE {} starting, WebView2 {}", env!("CARGO_PKG_VERSION"), tauri::webview_version().unwrap_or("missing".into()));
    config::ensure_files();
    let (cfg, theme, error) = match config::load() {
        Ok((c, t)) => (c, t, String::new()),
        Err(e) => (config::Config::default(), serde_json::from_str(config::DEFAULT_THEME).unwrap(), e),
    };
    engine::WIN_KEY.store(cfg.win_key, Relaxed);
    let with_tray = cfg.tray_icons;
    log!("app", "settings: {}", serde_json::to_string(&config::Config { search_folders: vec![], ..cfg.clone() }).unwrap_or_default());
    if !error.is_empty() {
        log!("WARN", "settings not used: {error}");
    }
    ending::last_time();
    update::at_start();
    taskbar::spawn_watchdog();

    let app = tauri::Builder::default()
        .manage(Mutex::new(State { config: cfg, theme, error, ..Default::default() }))
        .invoke_handler(tauri::generate_handler![
            boot, note, icon, click_app, launch_app, focus_window, close_window, dock_size, bar_boxes, home_boxes, all_apps, search_for, open_result,
            reveal, end_task, cleanup_plan, cleanup_run, cleanup_end, media, set_volume, set_mute, tray_state, tray_icons, tray_click, set_radio, power,
            open_stage, stage_page, stage_ready, close_stage, open_panel, measure_panel, show_panel, close_panel, action,
            desk_state, desk_drag, open_files, browse, item_info, open_item, show_item, rename_item, delete_item, new_folder,
            pick_icon, set_look, set_option, tidy, tile_create, choose_picture, tile_apps, tile_files, tile_move, tile_order, reset_options, choose_folder, tile_match, widget_add, widget_save, update_state, update_now, media_art,
            games_state, games_recent, games_systems, games_allow, games_look, games_unhide, game_info, game_facts, game_trophies, trophies, game_play, mixer_state, mixer_watch, mixer_set, eq_get, eq_set, eq_preset, eq_forget, deck_state, deck_install, seen_news, guide_state, game_set, game_remove, game_folder,
            shelf_set, shelf_new, shelf_open, shelf_folder, shelf_file, choose_path, music_list, music_choose, games_account, ra_link, open_link, pads, pad_light, pad_buzz, pad_point, game_bar
        ])
        .register_asynchronous_uri_scheme_protocol("art", |_, req, reply| {
            let path = req.uri().path().to_string();
            let range = req.headers().get("range").and_then(|r| r.to_str().ok()).map(String::from);
            std::thread::spawn(move || {
                if let Some(id) = path.strip_prefix("/music/") {
                    let r = tauri::http::Response::builder();
                    return reply.respond(match games::music::serve(id, range.as_deref()) {
                        Some(p) => r.status(206).header("Content-Type", p.mime).header("Accept-Ranges", "bytes").header("Content-Range", format!("bytes {}-{}/{}", p.from, p.from + p.body.len() as u64 - 1, p.len)).body(p.body),
                        None => r.status(404).body(vec![]),
                    }.unwrap());
                }
                let r = tauri::http::Response::builder().header("Access-Control-Allow-Origin", "*");
                reply.respond(match games::pics::serve(&path) {
                    Some((b, mime)) => r.header("Content-Type", mime).header("Cache-Control", "max-age=31536000, immutable").body(b),
                    None => r.status(404).body(vec![]),
                }.unwrap());
            });
        })
        .setup(move |app| {
            let (tx, rx) = std::sync::mpsc::channel();
            let _ = engine::TX.set(tx);
            let h = app.handle().clone();
            engine::spawn_hooks(h.clone());
            update::listen_for_close(h.clone());
            update::spawn(h.clone());
            // Windows are created off the main thread; doing it here can deadlock WebView2.
            std::thread::spawn(move || {
                let a = h.clone();
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                    stage::build(&h);
                    engine::run(h, rx, with_tray);
                }));
                if r.is_err() {
                    quit(&a, "something went wrong, see above");
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!());

    match app {
        Ok(app) => app.run(|_, e| {
            if let tauri::RunEvent::ExitRequested { code: None, api, .. } = e {
                api.prevent_exit(); // windows come and go with monitors
            }
        }),
        Err(_) => taskbar::restore(),
    }
}
