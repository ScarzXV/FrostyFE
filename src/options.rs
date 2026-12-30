//! Every setting the Settings page can change. Values come from the page, so each is checked
//! and kept within sensible limits here before anything uses it.
use crate::config::{Config, Edge, Fit, DEFAULT_THEME};
use crate::desktop::color;
use serde_json::Value;

/// What else has to happen for a change to show.
#[derive(Default, Debug, PartialEq, Clone, Copy)]
pub struct After {
    /// It lives in the theme file, not the layout file.
    pub theme: bool,
    /// Bars, docks or reserved space have to move.
    pub relayout: bool,
    /// Search has to look through the folders again.
    pub search: bool,
}

const MODULES: [&str; 6] = ["menu", "search", "title", "vitals", "clock", "tray"];

/// Swaps the see-through part of "rgba(r, g, b, a)".
fn alpha(rgba: &Value, a: f64) -> Option<Value> {
    let s = rgba.as_str()?.trim().strip_prefix("rgba(")?.strip_suffix(')')?;
    let p: Vec<f64> = s.split(',').map(|n| n.trim().parse().ok()).collect::<Option<_>>()?;
    (p.len() == 4).then(|| format!("rgba({}, {}, {}, {a:.2})", p[0], p[1], p[2]).into())
}
pub fn fit(s: &str) -> Option<Fit> {
    match s {
        "fill" => Some(Fit::Fill),
        "inset" => Some(Fit::Inset),
        "bare" => Some(Fit::Bare),
        _ => None,
    }
}
/// "#rrggbb" with a see-through part.
fn rgba(hex: &str, a: f64) -> Option<Value> {
    let h = color(hex)?;
    let n = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some(format!("rgba({}, {}, {}, {a:.2})", n(1)?, n(3)?, n(5)?).into())
}
fn default_theme() -> Value {
    serde_json::from_str(DEFAULT_THEME).unwrap()
}

/// Changes one setting. None when there's no such setting or the value makes no sense, and
/// then nothing has changed.
pub fn set(c: &mut Config, t: &mut Value, name: &str, v: &Value) -> Option<After> {
    let none = After::default();
    let num = |lo: f64, hi: f64| v.as_f64().filter(|n| n.is_finite()).map(|n| n.clamp(lo, hi));
    let edge = || match v.as_str()? {
        "top" => Some(Edge::Top),
        "bottom" => Some(Edge::Bottom),
        "left" => Some(Edge::Left),
        "right" => Some(Edge::Right),
        _ => None,
    };
    if let Some(n) = name.strip_prefix("sound.") {
        return c.sound.set(n, v).then_some(none);
    }
    if let Some(n) = name.strip_prefix("theme.") {
        return theme(t, n, v).map(|_| After { theme: true, ..none });
    }
    let moved = After { relayout: true, ..none };
    match name {
        // desktop
        "icon_size" => c.desktop.icon_size = num(48.0, 200.0)?,
        "fit" => c.desktop.fit = fit(v.as_str()?)?,
        "labels" => c.desktop.labels = v.as_bool()?,
        "one_click" => c.desktop.one_click = v.as_bool()?,
        "tiles" => c.desktop.show = v.as_bool()?,
        "home_clock" => c.home_clock = v.as_bool()?,
        // look
        "accent" => c.accent = v.as_str().and_then(color),
        // wallpaper
        "wallpaper" => c.wallpaper = v.as_str().filter(|s| ["auto", "always", "never"].contains(s))?.into(),
        "wallpaper_clicks" => c.wallpaper_clicks = v.as_bool()?,
        // bar
        "bar.edge" => { c.bar.edge = edge()?; return Some(moved); }
        "bar.height" => { c.bar.height = num(48.0, 110.0)?; return Some(moved); }
        "bar.auto_hide" => { c.bar.auto_hide = v.as_bool()?; return Some(moved); }
        "bar.show_ms" => c.bar.show_ms = num(0.0, 1000.0)? as u64,
        "bar.hide_ms" => c.bar.hide_ms = num(50.0, 3000.0)? as u64,
        "bar.parts" => {
            let zone = |k: &str| v[k].as_array().map(|l| l.iter().filter_map(|m| MODULES.iter().find(|x| m == **x).map(|x| x.to_string())).collect::<Vec<_>>());
            let (l, m, r) = (zone("left")?, zone("center")?, zone("right")?);
            let all: Vec<&String> = l.iter().chain(&m).chain(&r).collect();
            // Each once, and never without the snowflake: it's the way back to everything.
            if !all.iter().any(|x| *x == "menu") || (1..all.len()).any(|i| all[..i].contains(&all[i])) {
                return None;
            }
            (c.bar.left, c.bar.center, c.bar.right) = (l, m, r);
        }
        // dock
        "dock.edge" => { c.dock.edge = edge()?; return Some(moved); }
        "dock.icon_size" => { c.dock.icon_size = num(24.0, 110.0)?; return Some(moved); }
        "dock.magnify" => { c.dock.magnify = num(1.0, 2.0)?; return Some(moved); }
        "dock.auto_hide" => { c.dock.auto_hide = v.as_bool()?; return Some(moved); }
        "dock.hide_ms" => c.dock.hide_ms = num(50.0, 3000.0)? as u64,
        // search
        "search_url" => c.search_url = v.as_str().filter(|s| s.starts_with("https://") && s.len() < 300 && !s.contains(char::is_whitespace))?.into(),
        "search_folders" => {
            let l: Vec<String> = v.as_array()?.iter().filter_map(|p| p.as_str().map(String::from)).filter(|p| std::path::Path::new(p).is_absolute()).take(20).collect();
            c.search_folders = l;
            return Some(After { search: true, ..none });
        }
        // general
        "clock_24h" => c.clock_24h = v.as_bool()?,
        "clock_seconds" => c.clock_seconds = v.as_bool()?,
        "clock_date" => c.clock_date = v.as_bool()?,
        "win_key" => c.win_key = v.as_bool()?,
        "tray_icons" => c.tray_icons = v.as_bool()?,
        "auto_update" => c.auto_update = v.as_bool()?,
        // games and controllers
        "games.come_back" => c.games.come_back = v.as_bool()?,
        "games.drift" => c.games.drift = v.as_bool()?,
        "games.tilt" => c.games.tilt = v.as_bool()?,
        "games.slant" => c.games.slant = num(0.0, 18.0)?,
        "games.width" => c.games.width = num(60.0, 160.0)?,
        "games.name" => c.games.name = num(50.0, 150.0)?,
        "games.gap" => c.games.gap = num(0.0, 60.0)?,
        "games.round" => c.games.round = num(0.0, 70.0)?,
        "games.grow" => c.games.grow = num(0.0, 30.0)?,
        "games.music" => c.games.music = v.as_bool()?,
        "games.music_volume" => c.games.music_volume = num(0.0, 100.0)?,
        "pad.on" => c.pad.on = v.as_bool()?,
        "pad.home" => c.pad.home = v.as_bool()?,
        "pad.touch" => c.pad.touch = v.as_bool()?,
        "pad.rumble" => c.pad.rumble = v.as_bool()?,
        "pad.swap" => c.pad.swap = v.as_bool()?,
        "pad.light" => c.pad.light = v.as_str().filter(|s| ["shelf", "accent", "off"].contains(s))?.into(),
        "deck.on" => c.deck.on = v.as_bool()?,
        "deck.asked" => c.deck.asked = v.as_bool()?,
        "deck.model" => c.deck.model = v.as_str().filter(|s| ["auto", "classic", "mini", "xl", "plus", "plusxl", "neo", "pedal", "studio"].contains(s))?.into(),
        "audio.delay" => c.audio.delay = v.as_str().filter(|s| ["quick", "normal", "safe"].contains(s))?.into(),
        "welcomed" => c.welcomed = v.as_bool()?,
        _ => return None,
    }
    Some(none)
}

fn theme(t: &mut Value, name: &str, v: &Value) -> Option<()> {
    let num = |lo: f64, hi: f64| v.as_f64().filter(|n| n.is_finite()).map(|n| n.clamp(lo, hi));
    let d = default_theme();
    // If someone wrote a color another way, start again from the usual one.
    let fade = |now: &Value, usual: &Value, a: f64| alpha(now, a).or_else(|| alpha(usual, a));
    match name {
        "text" | "text_dim" | "warm" => t[name] = color(v.as_str()?)?.into(),
        "font" => {
            let f = v.as_str()?.trim();
            if f.is_empty() || f.len() > 60 || !f.chars().all(|c| c.is_alphanumeric() || " -_".contains(c)) {
                return None;
            }
            t["font"] = format!("'{f}', 'Segoe UI Variable Display', 'Segoe UI', system-ui, sans-serif").into();
        }
        "motion" => t["motion"] = num(0.0, 3.0)?.into(),
        "gap" => t["gap"] = num(0.0, 30.0)?.into(),
        "margin" => t["margin"] = num(0.0, 60.0)?.into(),
        "stage_dim" => t["stage_dim"] = num(0.0, 0.9)?.into(),
        "glass" => {
            let a = num(0.0, 0.4)?;
            t["glass"]["tint"] = fade(&t["glass"]["tint"], &d["glass"]["tint"], a)?;
            t["glass"]["tint_hover"] = fade(&t["glass"]["tint_hover"], &d["glass"]["tint_hover"], a + 0.09)?;
        }
        "edge" => t["glass"]["edge"] = fade(&t["glass"]["edge"], &d["glass"]["edge"], num(0.0, 1.0)?)?,
        "blur" => t["glass"]["blur"] = num(0.0, 60.0)?.into(),
        "saturation" => t["glass"]["saturation"] = num(0.0, 300.0)?.into(),
        "radius" => t["glass"]["radius"] = num(0.0, 20.0)?.into(),
        "panel_tint" => t["panel"]["tint"] = fade(&t["panel"]["tint"], &d["panel"]["tint"], num(0.0, 0.95)?)?,
        "panel_radius" => t["panel"]["radius"] = num(0.0, 44.0)?.into(),
        "shadow" => t["panel"]["shadow"] = format!("0 12px 30px rgba(0, 0, 0, {:.2})", num(0.0, 1.0)?).into(),
        "background.color" => t["background"]["color"] = color(v.as_str()?)?.into(),
        "background.animate" => t["background"]["animate"] = v.as_bool()?.into(),
        // A bigger number is quicker.
        "background.speed" => {
            let k = num(0.2, 6.0)?;
            let base = d["background"]["blobs"].as_array()?.clone();
            for (i, b) in t["background"]["blobs"].as_array_mut()?.iter_mut().enumerate() {
                b["seconds"] = (base[i % base.len()]["seconds"].as_f64()? / k).round().into();
            }
            t["background"]["speed"] = k.into();
        }
        "background.glows" => {
            let want: Vec<&str> = v.as_array()?.iter().filter_map(|c| c.as_str()).filter(|c| color(c).is_some()).collect();
            let blobs = t["background"]["blobs"].as_array_mut()?;
            if want.is_empty() || want.len() != v.as_array()?.len() {
                return None;
            }
            const DEEP: [f64; 4] = [0.50, 0.42, 0.30, 0.20];
            for (i, b) in blobs.iter_mut().enumerate() {
                b["color"] = rgba(want[i % want.len()], DEEP[i % 4])?;
            }
        }
        _ => return None,
    }
    Some(())
}

/// Puts one tab's settings back to how they came. Your pictures, tiles and folders stay.
pub fn reset(c: &mut Config, t: &mut Value, tab: &str) -> Option<After> {
    let d = Config::default();
    let mut after = After::default();
    match tab {
        "look" => {
            let keep = t["background"].clone();
            *t = default_theme();
            t["background"] = keep;
            c.accent = d.accent;
            after.theme = true;
        }
        "bars" => {
            (c.bar, c.dock) = (d.bar, d.dock);
            let u = default_theme();
            for k in ["gap", "margin"] {
                t[k] = u[k].clone();
            }
            (after.theme, after.relayout) = (true, true);
        }
        "desk" => (c.desktop, c.home_clock) = (d.desktop, d.home_clock),
        "wall" => {
            (c.wallpaper, c.wallpaper_clicks) = (d.wallpaper, d.wallpaper_clicks);
            t["background"] = default_theme()["background"].clone();
            after.theme = true;
        }
        "sound" => c.sound = d.sound,
        "pad" => c.pad = d.pad,
        // Only how it looks; music and coming back stay as they were.
        "games" => c.games = crate::config::Games { come_back: c.games.come_back, music: c.games.music, music_volume: c.games.music_volume, ..d.games },
        _ => return None,
    }
    Some(after)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn fresh() -> (Config, Value) {
        (Config::default(), default_theme())
    }
    #[test]
    fn values_are_checked() {
        let (mut c, mut t) = fresh();
        let mut go = |n: &str, v: Value| set(&mut c, &mut t, n, &v);
        assert_eq!(go("dock.icon_size", json!(9000)), Some(After { relayout: true, ..Default::default() }));
        assert_eq!(go("bar.edge", json!("middle")), None);
        for e in ["left", "right", "bottom", "top"] {
            assert!(go("bar.edge", json!(e)).unwrap().relayout && go("dock.edge", json!(e)).unwrap().relayout);
        }
        assert!(go("fit", json!("bare")).is_some() && go("fit", json!("huge")).is_none());
        assert_eq!(go("wallpaper", json!("sometimes")), None);
        assert_eq!(go("search_url", json!("file:///c:/x")), None);
        assert_eq!(go("theme.font", json!("x'; } body { color: red")), None);
        assert_eq!(go("theme.text", json!("red")), None);
        assert_eq!(go("made.up", json!(1)), None);
        assert_eq!(go("theme.font", json!("Georgia")), Some(After { theme: true, ..Default::default() }));
        assert_eq!(go("theme.glass", json!(0.2)).unwrap().theme, true);
        assert_eq!(go("theme.background.glows", json!(["#ff0000", "#00ff00"])).unwrap().theme, true);
        assert_eq!(go("theme.background.speed", json!(2)).unwrap().theme, true);
        assert_eq!(c.dock.icon_size, 110.0);
        assert!(t["font"].as_str().unwrap().starts_with("'Georgia', "));
        assert_eq!(t["glass"]["tint"], "rgba(200, 216, 250, 0.20)");
        assert_eq!(t["glass"]["tint_hover"], "rgba(215, 228, 255, 0.29)");
        assert_eq!(t["background"]["blobs"][3]["color"], "rgba(0, 255, 0, 0.20)");
        assert_eq!(t["background"]["blobs"][0]["seconds"], 35.0);
    }
    #[test]
    fn the_snowflake_stays() {
        let (mut c, mut t) = fresh();
        let was = c.bar.clone();
        assert!(set(&mut c, &mut t, "bar.parts", &json!({ "left": ["search"], "center": [], "right": [] })).is_none());
        assert!(set(&mut c, &mut t, "bar.parts", &json!({ "left": ["menu", "clock"], "center": [], "right": ["clock"] })).is_none());
        assert_eq!(c.bar, was);
        assert!(set(&mut c, &mut t, "bar.parts", &json!({ "left": [], "center": ["clock", "nonsense"], "right": ["menu"] })).is_some());
        assert_eq!((c.bar.left.len(), c.bar.center.clone(), c.bar.right.clone()), (0, vec!["clock".to_string()], vec!["menu".to_string()]));
    }
    #[test]
    fn resets_only_its_own_tab() {
        let (mut c, mut t) = fresh();
        for (n, v) in [("accent", json!("#ff0000")), ("dock.magnify", json!(2)), ("theme.motion", json!(2)), ("theme.background.color", json!("#123456")), ("labels", json!(false))] {
            set(&mut c, &mut t, n, &v).unwrap();
        }
        reset(&mut c, &mut t, "look").unwrap();
        assert!(c.accent.is_none() && t["motion"] == 1.0);
        assert!(c.dock.magnify == 2.0 && t["background"]["color"] == "#123456" && !c.desktop.labels);
        reset(&mut c, &mut t, "wall").unwrap();
        reset(&mut c, &mut t, "bars").unwrap();
        reset(&mut c, &mut t, "desk").unwrap();
        assert!(c == Config::default() && t == default_theme());
        assert!(reset(&mut c, &mut t, "everything").is_none());
    }
}
