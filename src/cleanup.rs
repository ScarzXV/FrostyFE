//! "Clean up": closes your programs, but never Discord, games, or what Frosty needs.
//!
//! Open windows are asked to close the normal way, so an app with unsaved work can still
//! stop and ask. Nothing is forced shut unless you tick it, or choose to end it, yourself.
use crate::{apps, apps::Win, search, tray, vitals, Shared};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::System::Registry::*;

#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    /// Stays open, no matter what.
    Keep,
    /// Closes unless you say otherwise.
    Close,
    /// Stays open unless you say otherwise: launchers that running games lean on.
    Ask,
}

fn file(p: &str) -> &str {
    p.rsplit('\\').next().unwrap_or(p)
}
const GAME_FOLDERS: &[&str] = &[
    "\\steamapps\\common\\", "\\epic games\\", "\\xboxgames\\", "\\riot games\\", "\\gog games\\", "\\gog galaxy\\games\\", "\\ea games\\",
    "\\origin games\\", "\\ubisoft game launcher\\games\\", "\\rockstar games\\", "\\battle.net\\games\\", "\\roblox\\", "\\.minecraft\\", "\\minecraft\\",
];
pub const LAUNCHERS: &[&str] = &[
    "steam.exe", "steamwebhelper.exe", "epicgameslauncher.exe", "epicwebhelper.exe", "riotclientservices.exe", "riotclientux.exe", "riot client.exe",
    "battle.net.exe", "eadesktop.exe", "ubisoftconnect.exe", "upc.exe", "galaxyclient.exe", "xboxpcapp.exe", "curseforge.exe", "overwolf.exe",
    "prismlauncher.exe", "modrinth app.exe", "minecraftlauncher.exe", "beammp-launcher.exe",
];

/// What should happen to a program. `titles` are its window titles, `games` the programs
/// Windows itself has recognized as games. All lowercase.
pub fn judge(exe: &str, titles: &[String], games: &HashSet<String>) -> Verdict {
    let f = file(exe);
    if f.starts_with("discord") || matches!(f, "frostyfe.exe" | "wallpaper32.exe" | "wallpaper64.exe" | "wallpaperui.exe") || vitals::locked(f) {
        return Verdict::Keep;
    }
    if LAUNCHERS.contains(&f) {
        return Verdict::Ask;
    }
    // Minecraft and its servers both run as plain Java.
    let java = matches!(f, "java.exe" | "javaw.exe") && titles.iter().any(|t| t.contains("minecraft") || t.contains("server"));
    if java || games.contains(exe) || GAME_FOLDERS.iter().any(|g| exe.contains(g)) {
        return Verdict::Keep;
    }
    Verdict::Close
}

/// Programs Windows has treated as games, from its own Game Bar records.
pub fn known_games() -> HashSet<String> {
    let mut out = HashSet::new();
    unsafe {
        let mut root = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!("System\\GameConfigStore\\Children"), None, KEY_READ, &mut root).is_err() {
            return out;
        }
        for i in 0..5000 {
            let mut name = [0u16; 256];
            let mut n = name.len() as u32;
            if RegEnumKeyExW(root, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            let mut buf = [0u16; 1024];
            let mut size = std::mem::size_of_val(&buf) as u32;
            let ok = RegGetValueW(root, PCWSTR(name.as_ptr()), w!("MatchedExeFullPath"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size));
            if ok.is_ok() {
                let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
                out.insert(String::from_utf16_lossy(&buf[..end]).to_lowercase());
            }
        }
        let _ = RegCloseKey(root);
    }
    // Browsers and players can end up in there after a fullscreen video.
    out.retain(|p| !matches!(file(p), "chrome.exe" | "opera.exe" | "msedge.exe" | "firefox.exe" | "brave.exe" | "vlc.exe" | "obs64.exe" | "explorer.exe"));
    out
}

/// Is this a game? Used to go quiet while one is on screen.
pub fn is_game(w: &Win) -> bool {
    static SEEN: Mutex<Option<(Instant, HashSet<String>)>> = Mutex::new(None);
    let f = file(&w.ident.exe);
    // Kept open for other reasons, not because they're games.
    if f.starts_with("discord") || f.starts_with("wallpaper") || vitals::locked(f) {
        return false;
    }
    let mut c = SEEN.lock().unwrap();
    if c.as_ref().is_none_or(|(t, _)| t.elapsed() > Duration::from_secs(60)) {
        *c = Some((Instant::now(), known_games()));
    }
    judge(&w.ident.exe, &[w.title.to_lowercase()], &c.as_ref().unwrap().1) == Verdict::Keep
}

/// Windows made by browsers, players and chat apps. Fullscreen in one of these is a video.
const APP_CLASSES: &[&str] = &["Chrome_WidgetWin_1", "Chrome_WidgetWin_0", "MozillaWindowClass", "ApplicationFrameWindow", "CabinetWClass", "PPTFrameClass", "screenClass", "wmplayer"];
const PLAYERS: &[&str] = &["vlc.exe", "mpv.exe", "mpvnet.exe", "mpc-hc64.exe", "mpc-hc.exe", "mpc-be64.exe", "potplayermini64.exe", "plex.exe", "plex htpc.exe", "kodi.exe", "obs64.exe", "photos.exe"];
/// Is a fullscreen window something you're playing? Games nobody has heard of count as well:
/// it's enough that it isn't a browser, a player or an app.
pub fn is_play(w: &Win) -> bool {
    let class = crate::taskbar::class_of(windows::Win32::Foundation::HWND(w.hwnd as *mut _));
    is_game(w) || playlike(file(&w.ident.exe), &class)
}
fn playlike(exe: &str, class: &str) -> bool {
    !APP_CLASSES.contains(&class) && !PLAYERS.contains(&exe) && !exe.starts_with("discord") && !exe.starts_with("wallpaper") && !exe.is_empty() && !vitals::locked(exe)
}

/// Store apps all share one host program, so those go by their app id.
fn key(w: &Win) -> String {
    if file(&w.ident.exe) == "applicationframehost.exe" { format!("app:{}", w.ident.aumid) } else { w.ident.exe.clone() }
}
fn grouped() -> BTreeMap<String, Vec<Win>> {
    let mut m: BTreeMap<String, Vec<Win>> = BTreeMap::new();
    for w in apps::open_windows(&mut HashMap::new()) {
        if !w.ident.exe.is_empty() {
            m.entry(key(&w)).or_default().push(w);
        }
    }
    m
}
fn titles(w: &[Win]) -> Vec<String> {
    w.iter().map(|w| w.title.to_lowercase()).collect()
}
/// Your own past choice wins over the usual one, but never over Keep.
fn ticked(v: Verdict, background: bool, name: &str, keep: &[String], close: &[String]) -> bool {
    let has = |l: &[String]| l.iter().any(|x| x.eq_ignore_ascii_case(name));
    v != Verdict::Keep && (has(close) || (!has(keep) && v == Verdict::Close && !background))
}

/// What a clean up would do right now. Changes nothing.
pub fn plan(app: &AppHandle) -> Value {
    let c = app.state::<Shared>().lock().unwrap().config.cleanup.clone();
    let games = known_games();
    let open = grouped();
    let look = |id: apps::Ident| {
        search::shell(move || {
            let (t, name) = apps::target_for(&id);
            (name, t.and_then(|t| apps::icon_png(&t, 64)))
        })
        .unwrap_or_default()
    };
    let mut rows = vec![];
    for (k, ws) in &open {
        let v = judge(&ws[0].ident.exe, &titles(ws), &games);
        let (name, icon) = look(ws[0].ident.clone());
        let name = name.unwrap_or_else(|| file(k).trim_end_matches(".exe").to_string());
        rows.push(json!({ "key": k, "name": name, "icon": icon, "count": ws.len(), "verdict": v, "background": false,
                          "on": ticked(v, false, file(k), &c.keep, &c.close) }));
    }
    // Things with a tray icon and no window. Off unless you've ticked them before: this is
    // where firewalls, macro pads and drivers live.
    for exe in tray::owners() {
        if open.contains_key(&exe) || file(&exe) == "explorer.exe" {
            continue;
        }
        let v = judge(&exe, &[], &games);
        let (name, icon) = look(apps::Ident { exe: exe.clone(), ..Default::default() });
        let name = name.unwrap_or_else(|| file(&exe).trim_end_matches(".exe").to_string());
        rows.push(json!({ "key": exe, "name": name, "icon": icon, "count": 0, "verdict": v, "background": true,
                          "on": ticked(v, true, file(&exe), &c.keep, &c.close) }));
    }
    json!({ "rows": rows })
}

/// Closes what was ticked, and remembers ticks that differ from the usual.
pub fn run(app: &AppHandle, on: Vec<String>, off: Vec<String>) -> Value {
    let games = known_games();
    let open = grouped();
    let may = |k: &String| judge(k, &open.get(k).map(|w| titles(w)).unwrap_or_default(), &games);
    let on: Vec<String> = on.into_iter().filter(|k| may(k) != Verdict::Keep).collect();
    remember(app, &on, &off, |k| (may(k), !open.contains_key(k)));

    let (windowed, background): (Vec<String>, Vec<String>) = on.into_iter().partition(|k| open.contains_key(k));
    for w in windowed.iter().flat_map(|k| &open[k]) {
        apps::close(w.hwnd);
    }
    let owners = tray::owners();
    let background: Vec<String> = background.into_iter().filter(|k| owners.contains(k)).collect();
    for k in &background {
        vitals::send(vitals::Msg::End(format!("exe:{k}")));
    }
    crate::log!("cleanup", "asked {} apps to close, ended {} in the background", windowed.len(), background.len());

    // Give them time to finish up, but stop waiting once they're all gone.
    let start = Instant::now();
    let (mut still, mut hidden) = (vec![], vec![]);
    while start.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(400));
        let now = grouped();
        still = windowed.iter().filter(|k| now.contains_key(*k)).map(|k| json!({ "key": k, "hwnd": now[k][0].hwnd })).collect();
        let running = vitals::running();
        hidden = windowed
            .iter()
            .filter(|k| !now.contains_key(*k) && !k.starts_with("app:") && file(k) != "explorer.exe" && running.contains(*k))
            .cloned()
            .collect();
        if still.is_empty() && hidden.is_empty() {
            break;
        }
    }
    for s in &still {
        crate::log!("cleanup", "still open: {}", file(s["key"].as_str().unwrap_or("")));
    }
    crate::log!("cleanup", "{} still open, {} left in the background", still.len(), hidden.len());
    vitals::send(vitals::Msg::Poll);
    json!({ "closed": windowed.len() + background.len() - still.len() - hidden.len(), "still": still, "hidden": hidden })
}

fn remember(app: &AppHandle, on: &[String], off: &[String], usual: impl Fn(&String) -> (Verdict, bool)) {
    let st = app.state::<Shared>();
    let mut s = st.lock().unwrap();
    if !s.error.is_empty() {
        return; // a broken settings file is never written over
    }
    let before = s.config.cleanup.clone();
    let c = &mut s.config.cleanup;
    for (list, want) in [(on, true), (off, false)] {
        for k in list {
            let name = file(k).to_string();
            c.keep.retain(|x| *x != name);
            c.close.retain(|x| *x != name);
            let (v, bg) = usual(k);
            if v != Verdict::Keep && ticked(v, bg, &name, &[], &[]) != want {
                if want { c.close.push(name) } else { c.keep.push(name) }
            }
        }
    }
    if s.config.cleanup != before {
        crate::config::save(&s.config);
    }
}

/// Ends apps that closed their window but kept running, when you ask for it.
pub fn end_hidden(keys: Vec<String>) {
    let games = known_games();
    let open = grouped();
    for k in keys.iter().filter(|k| !open.contains_key(*k) && judge(k, &[], &games) != Verdict::Keep) {
        crate::log!("cleanup", "ending {}", file(k));
        vitals::send(vitals::Msg::End(format!("exe:{k}")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn who_stays() {
        let games = HashSet::from(["d:\\beamng\\bin64\\beamng.drive.x64.exe".to_string()]);
        let j = |e: &str, t: &str| judge(e, &[t.to_lowercase()], &games);
        for e in [
            "c:\\users\\a\\appdata\\local\\discord\\app-1.0.9\\discord.exe", "c:\\x\\discordptb.exe", "d:\\steamlibrary\\steamapps\\common\\rust\\rustclient.exe",
            "d:\\beamng\\bin64\\beamng.drive.x64.exe", "c:\\x\\wallpaper_engine\\wallpaper64.exe", "c:\\f\\frostyfe.exe", "c:\\windows\\system32\\dwm.exe",
        ] {
            assert_eq!(j(e, ""), Verdict::Keep, "{e}");
        }
        assert_eq!(j("c:\\java\\bin\\javaw.exe", "Minecraft 26.2"), Verdict::Keep);
        assert_eq!(j("c:\\java\\bin\\java.exe", "Minecraft server"), Verdict::Keep);
        assert_eq!(j("c:\\java\\bin\\javaw.exe", "Some Tool"), Verdict::Close);
        assert_eq!(j("c:\\steam\\steam.exe", ""), Verdict::Ask);
        for e in ["c:\\p\\opera.exe", "c:\\p\\spotify.exe", "c:\\p\\fl64.exe", "c:\\windows\\explorer.exe"] {
            assert_eq!(j(e, "minecraft guide"), Verdict::Close, "{e}");
        }
    }
    #[test]
    fn games_on_screen() {
        let w = |e: &str, t: &str| Win { hwnd: 1, title: t.into(), ident: apps::Ident { exe: e.into(), ..Default::default() }, rect: Default::default(), minimized: false, framed: false };
        assert!(is_game(&w("c:\\java\\javaw.exe", "Minecraft 26.2 - Multiplayer")));
        assert!(is_game(&w("d:\\steamlibrary\\steamapps\\common\\rust\\rust.exe", "Rust")));
        assert!(!is_game(&w("c:\\p\\opera.exe", "Minecraft video")) && !is_game(&w("c:\\d\\discord.exe", "Discord")));
        assert!(playlike("unknowngame.exe", "UnityWndClass") && playlike("pcsx2-qt.exe", "Qt691QWindowIcon"));
        for (e, c) in [("opera.exe", "Chrome_WidgetWin_1"), ("discord.exe", "Chrome_WidgetWin_1"), ("vlc.exe", "Qt5QWindowIcon"), ("explorer.exe", "CabinetWClass")] {
            assert!(!playlike(e, c), "{e}");
        }
    }
    #[test]
    fn choices() {
        use Verdict::*;
        let l = |s: &str| vec![s.to_string()];
        assert!(ticked(Close, false, "opera.exe", &[], &[]));
        assert!(!ticked(Close, false, "opera.exe", &l("opera.exe"), &[]));
        assert!(!ticked(Close, true, "portmaster.exe", &[], &[])); // background is opt-in
        assert!(ticked(Close, true, "streamdeck.exe", &[], &l("streamdeck.exe")));
        assert!(!ticked(Ask, false, "steam.exe", &[], &[]) && ticked(Ask, false, "steam.exe", &[], &l("steam.exe")));
        assert!(!ticked(Keep, false, "discord.exe", &[], &l("discord.exe"))); // even if asked
    }
    #[test]
    fn reads_the_pc() {
        known_games();
        grouped();
        assert!(!vitals::running().is_empty());
    }
}
