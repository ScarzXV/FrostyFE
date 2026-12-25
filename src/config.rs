//! Settings live in %APPDATA%\FrostyFE:
//!   config.json          layout: what goes where
//!   themes\<name>.json   look: colors, glass, corners, background
//! Both reload live when saved.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, path::PathBuf, time::SystemTime};

pub const DEFAULT_THEME: &str = include_str!("../themes/frosty-dark.json");
/// The look that shipped with 0.1, so an untouched copy can be upgraded.
const THEME_V1: &str = include_str!("theme-v1.json");
const VERSION: u32 = 3;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Top,
    Bottom,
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
    pub icon_size: f64,
    pub labels: bool,
    /// Open with one click instead of two.
    pub one_click: bool,
}
impl Default for Desktop {
    fn default() -> Self {
        Desktop { show: true, icon_size: 96.0, labels: true, one_click: false }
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
    pub cleanup: Cleanup,
}
impl Default for Config {
    fn default() -> Self {
        Config {
            version: 0, // files from 0.1 have no version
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
            cleanup: Cleanup::default(),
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
    c.home_clock = false; // the big clock and date made way for your desktop in 0.3
    c.version = VERSION;
    save(&c);
}

/// Called with settings that were read successfully, never over a broken file.
pub fn save(c: &Config) {
    let _ = fs::write(config_path(), serde_json::to_string_pretty(c).unwrap());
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
        assert_eq!((c.version, c.bar.center, c.dock.icon_size), (3, vec!["vitals".to_string()], 50.0));
        assert!(!c.home_clock && c.desktop.show);
        assert!(c.clock_24h && c.dock.edge == Edge::Top); // your own choices stay
        assert_eq!(t["panel"]["radius"], 28);
        // A theme someone edited is left as it is, with new parts filled in.
        fs::write(theme_path("frosty-dark"), r##"{"accent":"#ff0000"}"##).unwrap();
        ensure_files();
        let (_, t) = load().unwrap();
        assert_eq!((&t["accent"], &t["stage_dim"]), (&"#ff0000".into(), &0.42.into()));
        assert!(theme_path("../../x").ends_with("themes/x.json"));
    }
}
