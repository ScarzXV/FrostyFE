//! Settings live in %APPDATA%\FrostyFE:
//!   config.json          layout: what goes where
//!   themes\<name>.json   look: colors, glass, corners, background
//! Both reload live when saved.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, SystemTime};
use std::{fs, path::PathBuf};

pub const DEFAULT_THEME: &str = include_str!("../themes/frosty-dark.json");
/// The look that shipped with 0.1, so an untouched copy can be upgraded.
const THEME_V1: &str = include_str!("theme-v1.json");
const VERSION: u32 = 4;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}
impl Edge {
    /// Left or right, where things stack downwards.
    pub fn side(self) -> bool {
        matches!(self, Edge::Left | Edge::Right)
    }
}

/// How a tile's picture sits on its button.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    /// Covers the whole button.
    #[default]
    Fill,
    /// A smaller picture on glass.
    Inset,
    /// No button at all, just the picture.
    Bare,
}

/// How long Frosty's own animations take, in percent. Windows are put away on a timer once
/// their exit has played, so the timers have to follow the speed you picked.
static PACE: AtomicU32 = AtomicU32::new(100);
pub fn set_pace(theme: &Value) {
    let m = theme["motion"].as_f64().unwrap_or(1.0);
    PACE.store(if m > 0.0 { (100.0 / m.clamp(0.3, 4.0)) as u32 } else { 12 }, Relaxed);
}
pub fn paced(ms: u64) -> Duration {
    Duration::from_millis(ms * PACE.load(Relaxed) as u64 / 100)
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    pub height: f64,
    /// Slide away until the mouse touches the screen edge. While it's away, apps get the
    /// whole screen and every click. Off keeps a strip reserved for it, like a taskbar.
    pub auto_hide: bool,
    /// How long the mouse has to rest on the edge first, in milliseconds.
    pub show_ms: u64,
    pub hide_ms: u64,
    pub left: Vec<String>,
    pub center: Vec<String>,
    pub right: Vec<String>,
}
impl Default for Bar {
    fn default() -> Self {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect();
        Bar {
            edge: Edge::Top,
            height: 56.0,
            auto_hide: true,
            show_ms: 70,
            hide_ms: 180,
            left: v(&["menu", "search"]),
            center: v(&["vitals"]),
            right: v(&["clock", "tray"]),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Dock {
    pub edge: Edge,
    pub icon_size: f64,
    /// Slide away until the mouse touches the screen edge.
    pub auto_hide: bool,
    /// How long after the mouse leaves before it goes, in milliseconds.
    pub hide_ms: u64,
    /// How big the icon under the mouse gets. 1 is no growth.
    pub magnify: f64,
}
impl Dock {
    /// Window height: a grown icon, its floating label, and room to bob.
    pub fn strip(&self) -> f64 {
        (self.icon_size * self.magnify + 66.0).ceil()
    }
    /// The window itself. On the left and right, names show beside the icons and need width.
    pub fn window(&self) -> f64 {
        self.strip() + if self.edge.side() { 190.0 } else { 0.0 }
    }
}
impl Default for Dock {
    fn default() -> Self {
        Dock { edge: Edge::Bottom, icon_size: 50.0, auto_hide: true, hide_ms: 180, magnify: 1.4 }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Desktop {
    /// Show your tiles.
    pub show: bool,
    /// A medium tile. Small ones are half of it, large ones a bit over twice.
    pub icon_size: f64,
    /// For every tile that hasn't got its own.
    pub fit: Fit,
    pub labels: bool,
    /// Open with one click instead of two.
    pub one_click: bool,
}
impl Default for Desktop {
    fn default() -> Self {
        Desktop { show: true, icon_size: 96.0, fit: Fit::Fill, labels: true, one_click: false }
    }
}

/// Interface sounds. The kinds match the groups in ui/sound.js.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Sound {
    pub on: bool,
    /// 0 to 100.
    pub volume: f64,
    /// "soft", "glass" or "wood".
    pub style: String,
    pub in_games: bool,
    pub hover: bool,
    pub clicks: bool,
    pub moves: bool,
    pub tiles: bool,
}
impl Default for Sound {
    fn default() -> Self {
        Sound { on: true, volume: 45.0, style: "soft".into(), in_games: true, hover: true, clicks: true, moves: true, tiles: true }
    }
}
impl Sound {
    /// Changes one setting. False if there's no such setting, or the value makes no sense.
    pub fn set(&mut self, name: &str, v: &Value) -> bool {
        let flag = match name {
            "volume" => return v.as_f64().map(|n| self.volume = n.clamp(0.0, 100.0)).is_some(),
            "style" => return v.as_str().filter(|s| ["soft", "glass", "wood"].contains(s)).map(|s| self.style = s.into()).is_some(),
            "on" => &mut self.on,
            "in_games" => &mut self.in_games,
            "hover" => &mut self.hover,
            "clicks" => &mut self.clicks,
            "moves" => &mut self.moves,
            "tiles" => &mut self.tiles,
            _ => return false,
        };
        v.as_bool().map(|b| *flag = b).is_some()
    }
}

/// Frosty Launcher.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Games {
    /// Back to the launcher when a game started from it ends.
    pub come_back: bool,
    /// Pictures in the slices lean gently as you move through them.
    pub drift: bool,
    /// Cards tip toward the mouse or stick.
    pub tilt: bool,
    /// How far the cards lean over, in degrees.
    pub slant: f64,
    /// Width and name size, in percent of the usual.
    pub width: f64,
    pub name: f64,
    pub gap: f64,
    pub round: f64,
    /// How much bigger the chosen card is, in percent.
    pub grow: f64,
    pub music: bool,
    pub music_volume: f64,
}
impl Default for Games {
    fn default() -> Self {
        Games { come_back: true, drift: true, tilt: true, slant: 9.0, width: 100.0, name: 100.0, gap: 14.0, round: 30.0, grow: 12.0, music: true, music_volume: 35.0 }
    }
}
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Pad {
    pub on: bool,
    /// The PS or Xbox button opens the launcher from anywhere but a game.
    pub home: bool,
    pub touch: bool,
    /// "shelf" follows what's on screen, "accent" is your highlight color, or "off".
    pub light: String,
    pub rumble: bool,
    pub swap: bool,
}
impl Default for Pad {
    fn default() -> Self {
        Pad { on: true, home: true, touch: true, light: "shelf".into(), rumble: true, swap: false }
    }
}

/// Stream Deck keys. Off until you say yes.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Deck {
    pub on: bool,
    /// You've said whether you have one.
    pub asked: bool,
    /// Which one you have, or "auto".
    pub model: String,
}
impl Default for Deck {
    fn default() -> Self {
        Deck { on: false, asked: false, model: "auto".into() }
    }
}

/// Programs you ticked or unticked in Clean up, by file name such as "opera.exe".
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Cleanup {
    pub keep: Vec<String>,
    pub close: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    /// The intro has been shown.
    pub welcomed: bool,
    pub theme: String,
    /// Your own highlight color, over the theme's. "#rrggbb"
    pub accent: Option<String>,
    /// "auto" shows the desktop wallpaper while Wallpaper Engine runs,
    /// "always" always does, "never" always uses the theme's background.
    pub wallpaper: String,
    /// Clicks and mouse effects on empty desktop go to the live wallpaper.
    pub wallpaper_clicks: bool,
    /// Pressing the Windows key alone opens Frosty's Start.
    pub win_key: bool,
    /// Look for new versions now and then. Installing one is always up to you.
    pub auto_update: bool,
    /// Where updates come from on GitHub.
    pub update_repo: String,
    /// Collect app tray icons into the dock menu.
    pub tray_icons: bool,
    /// Extra folders for search, on top of your user folders and other drives.
    pub search_folders: Vec<String>,
    pub search_url: String,
    pub clock_24h: bool,
    pub clock_seconds: bool,
    pub clock_date: bool,
    pub home_clock: bool,
    pub bar: Bar,
    pub dock: Dock,
    pub desktop: Desktop,
    pub sound: Sound,
    pub games: Games,
    pub pad: Pad,
    pub cleanup: Cleanup,
    pub audio: crate::audio::Audio,
    pub deck: Deck,
    /// The version whose news and guide you've seen.
    pub seen: String,
}
impl Default for Config {
    fn default() -> Self {
        Config {
            version: 0, // files from 0.1 have no version
            welcomed: false,
            theme: "frosty-dark".into(),
            accent: None,
            wallpaper: "auto".into(),
            wallpaper_clicks: true,
            win_key: true,
            auto_update: true,
            update_repo: "ScarzXV/FrostyFE".into(),
            tray_icons: true,
            search_folders: vec![],
            search_url: "https://www.google.com/search?q=".into(),
            clock_24h: false,
            clock_seconds: false,
            clock_date: false,
            home_clock: false,
            bar: Bar::default(),
            dock: Dock::default(),
            desktop: Desktop::default(),
            sound: Sound::default(),
            games: Games::default(),
            pad: Pad::default(),
            cleanup: Cleanup::default(),
            audio: Default::default(),
            deck: Deck::default(),
            seen: String::new(),
        }
    }
}

pub fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("FrostyFE")
}
pub fn config_path() -> PathBuf {
    dir().join("config.json")
}
pub fn theme_path(name: &str) -> PathBuf {
    // Theme names are plain file names, never paths.
    let safe: String = name.chars().filter(|c| c.is_alphanumeric() || "-_ ".contains(*c)).collect();
    dir().join("themes").join(format!("{safe}.json"))
}

/// Writes the starter files the first time. Never overwrites anything.
pub fn ensure_files() {
    let _ = fs::create_dir_all(dir().join("themes"));
    if !config_path().exists() {
        let _ = fs::write(config_path(), serde_json::to_string_pretty(&Config { version: VERSION, ..Config::default() }).unwrap());
    }
    let t = theme_path("frosty-dark");
    if !t.exists() {
        let _ = fs::write(t, DEFAULT_THEME);
    }
    upgrade();
}

/// Moves 0.1 files to the new defaults. Anything you changed yourself stays.
fn upgrade() {
    let Ok(mut c) = parse::<Config>(config_path()) else { return };
    if c.version >= VERSION {
        return;
    }
    let _ = fs::copy(config_path(), dir().join(format!("config.v{}.json", c.version.max(1))));
    if c.version < 2 {
        upgrade_1(&mut c);
    }
    if c.version < 3 {
        c.home_clock = false; // the big clock and date made way for your desktop in 0.3
    }
    c.welcomed = true; // already knows their way around
    c.version = VERSION;
    save(&c);
}

/// Called with settings that were read successfully, never over a broken file.
pub fn save(c: &Config) {
    let _ = fs::write(config_path(), serde_json::to_string_pretty(c).unwrap());
}

pub fn save_theme(name: &str, t: &Value) {
    let _ = fs::write(theme_path(name), serde_json::to_string_pretty(t).unwrap());
}

fn upgrade_1(c: &mut Config) {
    let d = Config::default();
    if c.bar.center == ["title"] {
        c.bar.center = d.bar.center;
    }
    if c.bar.height == 52.0 {
        c.bar.height = d.bar.height;
    }
    if c.dock.icon_size == 38.0 {
        c.dock.icon_size = d.dock.icon_size;
    }
    let t = theme_path("frosty-dark");
    if let Ok(now) = parse::<Value>(t.clone()) {
        if now == serde_json::from_str::<Value>(THEME_V1).unwrap() {
            let _ = fs::write(t, DEFAULT_THEME);
        }
    }
}

/// Fills anything missing in `over` from `base`, so a partial theme still works.
pub fn merge(base: &Value, over: &Value) -> Value {
    match (base, over) {
        (Value::Object(b), Value::Object(o)) => {
            let mut out = b.clone();
            for (k, v) in o {
                let merged = b.get(k).map(|bv| merge(bv, v)).unwrap_or_else(|| v.clone());
                out.insert(k.clone(), merged);
            }
            Value::Object(out)
        }
        _ => over.clone(),
    }
}

fn parse<T: serde::de::DeserializeOwned>(path: PathBuf) -> Result<T, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
    let text = fs::read_to_string(&path).map_err(|_| format!("Couldn't open {name}"))?;
    // Notepad may save a BOM.
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("{name}: {e}"))
}

pub fn load() -> Result<(Config, Value), String> {
    let mut c: Config = parse(config_path())?;
    c.bar.height = c.bar.height.clamp(32.0, 160.0);
    c.dock.icon_size = c.dock.icon_size.clamp(20.0, 128.0);
    c.dock.magnify = c.dock.magnify.clamp(1.0, 2.0);
    c.desktop.icon_size = c.desktop.icon_size.clamp(48.0, 200.0);
    c.accent = c.accent.as_deref().and_then(crate::desktop::color);
    let theme: Value = parse(theme_path(&c.theme))?;
    let base: Value = serde_json::from_str(DEFAULT_THEME).unwrap();
    Ok((c, merge(&base, &theme)))
}

pub fn stamp(theme: &str) -> [Option<SystemTime>; 2] {
    [config_path(), theme_path(theme)].map(|p| fs::metadata(p).and_then(|m| m.modified()).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upgrades_01_files() {
        std::env::set_var("APPDATA", std::env::temp_dir().join("frosty-cfg"));
        let _ = fs::remove_dir_all(dir());
        fs::create_dir_all(dir().join("themes")).unwrap();
        let v1 = r#"{"theme":"frosty-dark","clock_24h":true,"bar":{"height":52.0,"center":["title"]},"dock":{"edge":"top","height":80.0,"icon_size":38.0}}"#;
        fs::write(config_path(), v1).unwrap();
        fs::write(theme_path("frosty-dark"), THEME_V1).unwrap();
        ensure_files();
        let (c, t) = load().unwrap();
        assert_eq!((c.version, c.bar.center, c.dock.icon_size), (VERSION, vec!["vitals".to_string()], 50.0));
        assert!(!c.home_clock && c.desktop.show);
        assert!(c.clock_24h && c.dock.edge == Edge::Top); // your own choices stay
        assert!(c.welcomed); // no intro for someone who already uses Frosty
        assert_eq!(t["panel"]["radius"], 28);
        // A theme someone edited is left as it is, with new parts filled in.
        fs::write(theme_path("frosty-dark"), r##"{"accent":"#ff0000"}"##).unwrap();
        ensure_files();
        let (_, t) = load().unwrap();
        assert_eq!((&t["accent"], &t["stage_dim"]), (&"#ff0000".into(), &0.42.into()));
        assert!(theme_path("../../x").ends_with("themes/x.json"));
    }
    #[test]
    fn sounds() {
        let mut s = Sound::default();
        assert!(s.set("volume", &serde_json::json!(250)) && s.volume == 100.0);
        assert!(s.set("style", &serde_json::json!("wood")) && !s.set("style", &serde_json::json!("loud")) && s.style == "wood");
        assert!(s.set("hover", &serde_json::json!(false)) && !s.hover && s.clicks);
        assert!(!s.set("hover", &serde_json::json!("x")) && !s.set("nothing", &serde_json::json!(true)));
        // Settings from before sounds existed still load, with sounds on and calm.
        let c: Config = serde_json::from_str(r#"{ "version": 3 }"#).unwrap();
        assert!(c.sound == Sound::default() && c.sound.in_games);
    }
}
