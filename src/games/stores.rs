//! Games your launchers have installed, read from the files and settings they leave behind.
//! Nothing here goes online or needs a login.
use super::{Found, Run};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::{env, fs};
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Registry::*;

pub const STORES: &[(&str, &str, &str)] = &[
    ("steam", "Steam", "#3f8fd2"), ("xbox", "Xbox", "#5fb544"), ("ea", "EA", "#ef5a5a"), ("epic", "Epic Games", "#8f98a8"), ("gog", "GOG", "#a566d6"),
    ("ubisoft", "Ubisoft", "#4b7be0"), ("battlenet", "Battle.net", "#2f9be8"), ("riot", "Riot Games", "#d6504f"), ("rockstar", "Rockstar Games", "#e8ab35"), ("pc", "PC games", "#5fc4b8"),
];

// ---------- registry ----------

pub fn reg(root: HKEY, path: &str, name: &str) -> Option<String> {
    let mut buf = [0u16; 2048];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let r = unsafe { RegGetValueW(root, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size)) };
    r.is_ok().then(|| String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())])).filter(|s| !s.is_empty())
}
pub fn reg_keys(root: HKEY, path: &str) -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut k).is_err() {
            return out;
        }
        for i in 0..20_000 {
            let mut name = [0u16; 256];
            let mut n = name.len() as u32;
            if RegEnumKeyExW(k, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            out.push(String::from_utf16_lossy(&name[..n as usize]));
        }
        let _ = RegCloseKey(k);
    }
    out
}
/// What "Installed apps" lists: name, publisher, folder, how to remove it.
struct Installed {
    key: String,
    name: String,
    publisher: String,
    dir: String,
    remove: String,
}
fn installed() -> Vec<Installed> {
    let mut out = vec![];
    for (root, base) in [
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
    ] {
        for key in reg_keys(root, base) {
            let get = |n: &str| reg(root, &format!("{base}\\{key}"), n).unwrap_or_default();
            out.push(Installed { name: get("DisplayName"), publisher: get("Publisher"), dir: get("InstallLocation").trim_matches('"').into(), remove: get("UninstallString"), key });
        }
    }
    out
}
pub fn drives() -> Vec<PathBuf> {
    let bits = unsafe { GetLogicalDrives() };
    (0..26).filter(|i| bits >> i & 1 == 1).map(|i| format!("{}:\\", (b'A' + i as u8) as char)).filter(|d| unsafe { GetDriveTypeW(&HSTRING::from(d.as_str())) } == 3).map(PathBuf::from).collect()
}
fn dirs(p: &Path) -> Vec<PathBuf> {
    fs::read_dir(p).map(|d| d.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect()).unwrap_or_default()
}
fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}
fn text(p: &Path) -> Option<String> {
    let b = fs::read(p).ok()?;
    Some(if b.starts_with(&[0xFF, 0xFE]) { String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()) } else { String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_string() })
}
/// Where an element with exactly this name starts, so "Game" doesn't find "GameList".
fn element(xml: &str, name: &str) -> Option<usize> {
    let want = format!("<{name}");
    xml.match_indices(&want).map(|m| m.0).find(|i| xml[i + want.len()..].starts_with([' ', '>', '/', '\r', '\n', '\t']))
}
/// What's between <tag ...> and </tag>.
pub fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let at = element(xml, name)?;
    let from = at + xml[at..].find('>')? + 1;
    Some(xml[from..from + xml[from..].find(&format!("</{name}>"))?].trim())
}
pub fn attr<'a>(xml: &'a str, el: &str, name: &str) -> Option<&'a str> {
    let at = element(xml, el)?;
    let el = &xml[at..at + xml[at..].find('>')?];
    let v = &el[el.find(&format!(" {name}=")).or_else(|| el.find(&format!("\n{name}=")))? + name.len() + 2..];
    let q = v.chars().next()?;
    v[1..].split(q).next()
}
/// The program that is most likely the game itself.
pub fn main_exe(dir: &Path) -> Option<PathBuf> {
    let want = super::norm(&name_of(dir)).replace(' ', "");
    let mut best: Option<(i64, PathBuf)> = None;
    let mut todo = vec![(dir.to_path_buf(), 0)];
    let mut seen = 0;
    while let Some((d, depth)) = todo.pop() {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            seen += 1;
            if seen > 6000 {
                break;
            }
            let (p, n) = (e.path(), e.file_name().to_string_lossy().to_lowercase());
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                if depth < 4 && !["redist", "__installer", "support", "directx", "easyanticheat", "battleye", "crash"].iter().any(|w| n.contains(w)) {
                    todo.push((p, depth + 1));
                }
                continue;
            }
            let Some(stem) = n.strip_suffix(".exe") else { continue };
            if ["unins", "setup", "install", "redist", "crash", "report", "helper", "touchup", "cleanup", "activation", "dxweb", "eac", "battleye", "beservice", "ue4prereq", "ueprereq", "notification", "updater", "subprocess"].iter().any(|w| stem.contains(w)) {
                continue;
            }
            let bare: String = stem.chars().filter(|c| c.is_alphanumeric()).collect();
            let mut score = (e.metadata().map(|m| m.len()).unwrap_or(0) / 1_000_000).min(60) as i64 - depth * 6;
            if !want.is_empty() && (want.starts_with(&bare) || bare.starts_with(&want)) {
                score += 70;
            }
            if stem.contains("launcher") {
                score -= 30;
            }
            if best.as_ref().is_none_or(|b| score > b.0) {
                best = Some((score, p));
            }
        }
    }
    best.map(|b| b.1)
}
fn found(store: &str, key: &str, name: &str, run: Run, dir: &str) -> Found {
    Found { id: format!("{store}:{key}"), shelf: store.into(), name: clean(name), run, dir: dir.trim_end_matches(['\\', '/']).to_lowercase(), ..Default::default() }
}
/// Without the small print some stores put in names.
fn clean(n: &str) -> String {
    n.replace(['™', '®', '©'], "").split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------- Steam ----------

/// Valve's text format: "key" "value" and "key" { ... }, as (path, value) pairs.
pub fn vdf(t: &str) -> Vec<(String, String)> {
    let (mut out, mut path, mut key) = (vec![], Vec::<String>::new(), None::<String>);
    let mut c = t.chars().peekable();
    while let Some(ch) = c.next() {
        match ch {
            '"' => {
                let mut s = String::new();
                while let Some(x) = c.next() {
                    match x {
                        '\\' => s.push(match c.next() { Some('n') => '\n', Some('t') => '\t', Some(o) => o, None => break }),
                        '"' => break,
                        x => s.push(x),
                    }
                }
                match key.take() {
                    None => key = Some(s),
                    Some(k) => out.push((path.iter().chain([&k]).map(|p| p.to_lowercase()).collect::<Vec<_>>().join("/"), s)),
                }
            }
            '{' => path.push(key.take().unwrap_or_default()),
            '}' => drop(path.pop()),
            '/' if c.peek() == Some(&'/') => while c.next().is_some_and(|x| x != '\n') {},
            _ => {}
        }
    }
    out
}
pub fn steam_dir() -> Option<PathBuf> {
    let p = reg(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath").or_else(|| reg(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"))?;
    Some(PathBuf::from(p.replace('/', "\\"))).filter(|p| p.is_dir())
}
/// The folder of whoever used Steam last.
pub fn steam_user(dir: &Path) -> Option<PathBuf> {
    let v = vdf(&text(&dir.join("config\\loginusers.vdf"))?);
    let user = v.iter().find(|(k, v)| k.ends_with("/mostrecent") && v == "1").or(v.first())?;
    let id: u64 = user.0.split('/').nth(1)?.parse().ok()?;
    Some(dir.join("userdata").join((id & 0xFFFF_FFFF).to_string())).filter(|p| p.is_dir())
}
/// Things Steam installs that aren't games.
const STEAM_TOOLS: &[u32] = &[228980, 431960, 250820, 1070560, 1391110, 1628350, 993090, 431730, 365670, 607380, 1905180, 323370, 1493710];
fn steam() -> Vec<Found> {
    let Some(dir) = steam_dir() else { return vec![] };
    let mut roots = vec![dir.clone()];
    for (k, v) in vdf(&text(&dir.join("steamapps\\libraryfolders.vdf")).unwrap_or_default()) {
        let p = PathBuf::from(&v);
        if k.ends_with("/path") && !roots.iter().any(|r| r.to_string_lossy().eq_ignore_ascii_case(&v)) {
            roots.push(p);
        }
    }
    // Hours and dates Steam already counted.
    let mut played: HashMap<u32, (u64, u64)> = HashMap::new();
    for (k, v) in steam_user(&dir).and_then(|u| text(&u.join("config\\localconfig.vdf"))).map(|t| vdf(&t)).unwrap_or_default() {
        let p: Vec<&str> = k.split('/').collect();
        let [.., "apps", id, what] = p[..] else { continue };
        let (Ok(id), Ok(n)) = (id.parse(), v.parse::<u64>()) else { continue };
        let e = played.entry(id).or_default();
        match what {
            "playtime" => e.0 = n * 60,
            "lastplayed" => e.1 = n,
            _ => {}
        }
    }
    let mut out = vec![];
    for r in roots {
        for e in fs::read_dir(r.join("steamapps")).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if !(n.starts_with("appmanifest_") && n.ends_with(".acf")) {
                continue;
            }
            let v: HashMap<String, String> = text(&e.path()).map(|t| vdf(&t).into_iter().collect()).unwrap_or_default();
            let get = |k: &str| v.get(&format!("appstate/{k}")).cloned().unwrap_or_default();
            let Ok(id) = get("appid").parse::<u32>() else { continue };
            let (name, flags) = (get("name"), get("stateflags").parse::<u32>().unwrap_or(4));
            if STEAM_TOOLS.contains(&id) || name.starts_with("Proton ") || name.contains("Steam Linux Runtime") || name.ends_with("Soundtrack") || name.ends_with("Dedicated Server") || flags & 4 == 0 {
                continue;
            }
            let at = r.join("steamapps\\common").join(get("installdir"));
            let mut f = found("steam", &id.to_string(), &name, Run::Uri(format!("steam://rungameid/{id}")), &at.to_string_lossy());
            f.steam = id;
            f.size = get("sizeondisk").parse().unwrap_or(0);
            (f.secs, f.last) = played.get(&id).copied().unwrap_or_default();
            out.push(f);
        }
    }
    out
}

// ---------- the others ----------

fn epic() -> Vec<Found> {
    let base = PathBuf::from(env::var_os("ProgramData").unwrap_or_default()).join("Epic\\EpicGamesLauncher\\Data\\Manifests");
    let list = fs::read_dir(base).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "item"));
    list.filter_map(|e| serde_json::from_str::<Value>(&text(&e.path())?).ok()).filter_map(|v| epic_item(&v)).collect()
}
fn epic_item(v: &Value) -> Option<Found> {
    let s = |k: &str| v[k].as_str().unwrap_or_default();
    let main = s("MainGameAppName");
    let game = v["AppCategories"].as_array().is_none_or(|c| c.iter().any(|c| c == "games"));
    if s("AppName").is_empty() || !game || (!main.is_empty() && main != s("AppName")) || s("AppName").starts_with("UE_") {
        return None;
    }
    let uri = format!("com.epicgames.launcher://apps/{}%3A{}%3A{}?action=launch&silent=true", s("CatalogNamespace"), s("CatalogItemId"), s("AppName"));
    let mut f = found("epic", s("AppName"), s("DisplayName"), Run::Uri(uri), s("InstallLocation"));
    f.size = v["InstallSize"].as_u64().unwrap_or(0);
    Some(f)
}
fn gog() -> Vec<Found> {
    let base = r"SOFTWARE\WOW6432Node\GOG.com\Games";
    let list = reg_keys(HKEY_LOCAL_MACHINE, base).into_iter().filter_map(|id| {
        let get = |n: &str| reg(HKEY_LOCAL_MACHINE, &format!("{base}\\{id}"), n).unwrap_or_default();
        (get("dependsOn").is_empty() && Path::new(&get("exe")).is_file()).then(|| found("gog", &id, &get("gameName"), Run::Exe { path: get("exe"), args: get("launchParam") }, &get("path")))
    });
    list.collect()
}
/// EA leaves a description of each game in its folder.
fn ea(apps: &[Installed]) -> Vec<Found> {
    let mut places: Vec<PathBuf> = apps.iter().filter(|a| a.publisher.contains("Electronic Arts")).map(|a| PathBuf::from(&a.dir)).collect();
    for k in reg_keys(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\EA Games").iter().chain(&reg_keys(HKEY_LOCAL_MACHINE, r"SOFTWARE\EA Games")) {
        for base in [r"SOFTWARE\WOW6432Node\EA Games", r"SOFTWARE\EA Games"] {
            places.extend(reg(HKEY_LOCAL_MACHINE, &format!("{base}\\{k}"), "Install Dir").map(PathBuf::from));
        }
    }
    for d in drives() {
        for sub in ["EA Games", "Origin Games", "Program Files\\EA Games", "Program Files (x86)\\Origin Games", "Games\\EA Games"] {
            places.extend(dirs(&d.join(sub)));
        }
    }
    let mut seen = HashSet::new();
    places.into_iter().filter(|p| seen.insert(p.to_string_lossy().trim_end_matches('\\').to_lowercase())).filter_map(|p| ea_folder(&p)).collect()
}
fn ea_folder(p: &Path) -> Option<Found> {
    let x = text(&p.join("__Installer\\installerdata.xml"))?;
    // Two layouts: titles by language, or one metadata block.
    let name = x.find("locale=\"en_US\"").and_then(|at| { let r = &x[at..]; r.find('>').map(|i| r[i + 1..].split('<').next().unwrap_or("").trim().to_string()) }).filter(|n| !n.is_empty() && n.len() < 100);
    let name = name.map(|n| super::unescape(&n)).unwrap_or_else(|| name_of(p));
    let id = tag(&x, "contentID").unwrap_or_default().to_string();
    let run = match main_exe(p) {
        Some(e) => Run::Exe { path: e.to_string_lossy().into(), args: String::new() },
        None if !id.is_empty() => Run::Uri(format!("origin2://game/launch/?offerIds={id}")),
        None => return None,
    };
    Some(found("ea", if id.is_empty() { &name } else { &id }, &name, run, &p.to_string_lossy()))
}
fn ubisoft(apps: &[Installed]) -> Vec<Found> {
    let base = r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs";
    let list = reg_keys(HKEY_LOCAL_MACHINE, base).into_iter().filter_map(|id| {
        let dir = reg(HKEY_LOCAL_MACHINE, &format!("{base}\\{id}"), "InstallDir")?.replace('/', "\\");
        let name = apps.iter().find(|a| a.key == format!("Uplay Install {id}") && !a.name.is_empty()).map(|a| a.name.clone()).unwrap_or_else(|| name_of(Path::new(dir.trim_end_matches('\\'))));
        Path::new(&dir).is_dir().then(|| found("ubisoft", &id, &name, Run::Uri(format!("uplay://launch/{id}/0")), &dir))
    });
    list.collect()
}
fn battlenet(apps: &[Installed]) -> Vec<Found> {
    const CODES: &[(&str, &str)] = &[
        ("prometheus", "Pro"), ("s1", "S1"), ("s2", "S2"), ("wow", "WoW"), ("wow_classic", "WoWC"), ("diablo3", "D3"), ("fenris", "Fen"), ("hs_beta", "WTCG"), ("heroes", "Hero"), ("w3", "W3"), ("osi", "OSI"),
        ("odin", "ODIN"), ("lazarus", "LAZR"), ("zeus", "ZEUS"), ("viper", "VIPR"), ("fore", "FORE"), ("auks", "AUKS"), ("anbs", "ANBS"), ("wlby", "WLBY"), ("rtro", "RTRO"),
    ];
    let bnet = apps.iter().find(|a| a.name == "Battle.net").map(|a| Path::new(&a.dir).join("Battle.net.exe")).filter(|p| p.is_file());
    let list = apps.iter().filter(|a| a.remove.contains("Battle.net") && a.remove.contains("--uid=")).filter_map(|a| {
        let uid = a.remove.split("--uid=").nth(1)?.split([' ', '"']).next()?.to_lowercase();
        let run = match (CODES.iter().find(|c| c.0 == uid), &bnet) {
            (Some((_, code)), Some(b)) => Run::Exe { path: b.to_string_lossy().into(), args: format!("--exec=\"launch {code}\"") },
            _ => Run::Exe { path: main_exe(Path::new(&a.dir))?.to_string_lossy().into(), args: String::new() },
        };
        Some(found("battlenet", &uid, &a.name, run, &a.dir))
    });
    list.collect()
}
fn riot() -> Vec<Found> {
    let data = PathBuf::from(env::var_os("ProgramData").unwrap_or_default()).join("Riot Games");
    let v: Value = text(&data.join("RiotClientInstalls.json")).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let Some(client) = v["rc_default"].as_str().or(v["rc_live"].as_str()).map(|p| p.replace('/', "\\")).filter(|p| Path::new(p).is_file()) else { return vec![] };
    let names = [("league_of_legends", "League of Legends"), ("valorant", "VALORANT"), ("bacon", "Legends of Runeterra"), ("lion", "2XKO")];
    let list = dirs(&data.join("Metadata")).into_iter().filter_map(|d| {
        let full = name_of(&d);
        let (product, line) = full.rsplit_once('.')?;
        let t = text(&d.join(format!("{full}.product_settings.yaml")))?;
        let dir = t.lines().find_map(|l| l.trim().strip_prefix("product_install_full_path:"))?.trim().trim_matches('"').replace('/', "\\");
        let name = names.iter().find(|n| n.0 == product)?.1;
        Path::new(&dir).is_dir().then(|| found("riot", product, name, Run::Exe { path: client.clone(), args: format!("--launch-product={product} --launch-patchline={line}") }, &dir))
    });
    list.collect()
}
fn rockstar() -> Vec<Found> {
    let base = r"SOFTWARE\WOW6432Node\Rockstar Games";
    let list = reg_keys(HKEY_LOCAL_MACHINE, base).into_iter().filter(|k| !k.contains("Launcher") && !k.contains("Social Club")).filter_map(|k| {
        let dir = reg(HKEY_LOCAL_MACHINE, &format!("{base}\\{k}"), "InstallFolder")?;
        // Bought elsewhere? Then that store already has it.
        let run = Run::Exe { path: main_exe(Path::new(&dir))?.to_string_lossy().into(), args: String::new() };
        (!dir.to_lowercase().contains("\\steamapps\\")).then(|| found("rockstar", &k, &k, run, &dir))
    });
    list.collect()
}

// ---------- Xbox ----------

/// The short code Windows makes from a publisher's name: part of every Store app's id.
pub fn publisher_id(publisher: &str) -> String {
    use sha2::{Digest, Sha256};
    let b: Vec<u8> = publisher.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    let h = Sha256::digest(&b);
    let n = h[..8].iter().fold(0u128, |a, b| a << 8 | *b as u128) << 1; // 64 bits, padded to 65
    (0..13).map(|i| b"0123456789abcdefghjkmnpqrstvwxyz"[(n >> (60 - i * 5) & 31) as usize] as char).collect()
}
fn xbox() -> Vec<Found> {
    let mut places = vec![];
    for d in drives() {
        // Where the Xbox app was told to put games on this drive.
        let mut roots = vec![d.join("XboxGames")];
        if let Ok(b) = fs::read(d.join(".GamingRoot")) {
            let t = String::from_utf16_lossy(&b.get(8..).unwrap_or_default().chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
            roots.extend(t.split('\0').filter(|s| !s.is_empty()).map(|s| d.join(s.trim_start_matches('\\'))));
        }
        for g in roots.iter().flat_map(|r| dirs(r)) {
            places.push((g.join("Content"), name_of(&g)));
        }
    }
    let base = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
    for k in reg_keys(HKEY_CURRENT_USER, base) {
        if let Some(root) = reg(HKEY_CURRENT_USER, &format!("{base}\\{k}"), "PackageRootFolder") {
            places.push((root.into(), String::new()));
        }
    }
    let mut seen = HashSet::new();
    places.into_iter().filter_map(|(p, n)| xbox_game(&text(&p.join("MicrosoftGame.config"))?, &p, &n)).filter(|f| seen.insert(f.id.clone())).collect()
}
fn xbox_game(x: &str, dir: &Path, folder: &str) -> Option<Found> {
    let (id, publisher) = (attr(x, "Identity", "Name")?, super::unescape(attr(x, "Identity", "Publisher")?));
    if ["Microsoft.GamingApp", "Microsoft.GamingServices", "Microsoft.Xbox"].iter().any(|s| id.starts_with(s)) {
        return None;
    }
    let family = format!("{id}_{}", publisher_id(&publisher));
    let exe = attr(x, "Executable", "Name").unwrap_or_default().replace('/', "\\");
    let app = attr(x, "Executable", "Id").unwrap_or("Game");
    let shown = attr(x, "ShellVisuals", "DefaultDisplayName").map(super::unescape).filter(|n| !n.starts_with("ms-resource"));
    let name = shown.or_else(|| Some(folder.to_string()).filter(|f| !f.is_empty())).unwrap_or_else(|| id.rsplit('.').next().unwrap_or(id).to_string());
    let mut f = found("xbox", &family.to_lowercase(), &name, Run::App(format!("{family}!{app}")), &dir.to_string_lossy());
    f.exe = exe.rsplit('\\').next().unwrap_or("").to_lowercase();
    // Its own square and wide pictures, for when nothing better is found.
    for a in ["Square480x480Logo", "SplashScreenImage"] {
        f.pictures.push(attr(x, "ShellVisuals", a).map(|p| dir.join(p)).filter(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
    }
    Some(f)
}

// ---------- everything else ----------

/// Games Windows itself noticed, and well-known ones that aren't from a store.
fn loose(have: &[Found]) -> Vec<Found> {
    let mut out: Vec<Found> = vec![];
    for exe in crate::cleanup::known_games() {
        let p = Path::new(&exe);
        let f = name_of(p);
        let busy = ["\\windows\\", "\\windowsapps\\", "\\appdata\\local\\temp\\", "\\$recycle", "\\riot games\\", "\\xboxgames\\"].iter().any(|w| exe.contains(w));
        if busy || !p.is_file() || super::systems::emu(&f).is_some() || crate::cleanup::LAUNCHERS.contains(&f.as_str()) || APPS.iter().any(|a| f.contains(a)) {
            continue;
        }
        if have.iter().any(|h| !h.dir.is_empty() && exe.starts_with(&format!("{}\\", h.dir))) || out.iter().any(|o| exe.starts_with(&format!("{}\\", o.dir))) {
            continue;
        }
        // "bin64\game.exe" belongs to the folder above.
        let mut dir = p.parent();
        while let Some(d) = dir.filter(|d| ["bin", "bin64", "bin32", "binaries", "win64", "win32", "x64", "x86", "game", "release"].contains(&name_of(d).as_str())) {
            dir = d.parent();
        }
        let Some(dir) = dir.filter(|d| d.parent().is_some()) else { continue };
        let id = crate::apps::Ident { exe: exe.clone(), ..Default::default() };
        let shown = crate::search::shell(move || crate::apps::target_for(&id).1).flatten().filter(|n| n.len() > 2 && !n.to_lowercase().contains("bootstrap") && !n.contains("Shipping"));
        let name = shown.unwrap_or_else(|| title(&name_of(dir)));
        out.push(found("pc", &exe, &name, Run::Exe { path: exe.clone(), args: String::new() }, &dir.to_string_lossy()));
    }
    const KNOWN: &[&str] = &["Minecraft Launcher", "Minecraft", "Prism Launcher", "Modrinth App", "Roblox Player", "osu!", "Geometry Dash", "BeamMP Launcher", "BeamMP-Launcher", "Lunar Client", "ATLauncher", "Terraria", "Vintage Story"];
    for a in crate::search::all_apps() {
        if KNOWN.contains(&a.name.as_str()) && !have.iter().chain(&out).any(|h| h.name == a.name) {
            if let Some(aumid) = a.id.strip_prefix("app:") {
                out.push(found("pc", &format!("app:{aumid}"), &a.name, Run::App(aumid.into()), ""));
            }
        }
    }
    out
}
const APPS: &[&str] = &["chrome", "opera", "msedge", "firefox", "brave", "obs", "discord", "spotify", "code", "blender", "unrealeditor", "unity.exe", "photoshop", "premiere", "afterfx", "resolve", "capcut", "fl64", "vlc", "wallpaper", "java", "medal", "streamlabs", "tiktok", "launcher", "setup", "teams", "zoom", "slack"];
/// "beamng.drive" to "Beamng.Drive": better than nothing until its real name is found.
fn title(s: &str) -> String {
    let mut up = true;
    s.replace(['_', '-'], " ").chars().map(|c| { let r = if up { c.to_ascii_uppercase() } else { c }; up = c == ' ' || c == '.'; r }).collect()
}

/// Everything installed, and the stores that were looked at.
pub fn all(mut say: impl FnMut(&str)) -> Vec<Found> {
    let apps = installed();
    let mut out = vec![];
    for (id, name, _) in STORES {
        say(name);
        let l = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match *id {
            "steam" => steam(),
            "xbox" => xbox(),
            "ea" => ea(&apps),
            "epic" => epic(),
            "gog" => gog(),
            "ubisoft" => ubisoft(&apps),
            "battlenet" => battlenet(&apps),
            "riot" => riot(),
            "rockstar" => rockstar(),
            _ => loose(&out),
        }))
        .unwrap_or_default();
        crate::log!("games", "{name}: {} found", l.len());
        // The same folder from two launchers is one game: the store that sold it comes first.
        for f in l {
            if f.dir.is_empty() || !out.iter().any(|o: &Found| o.dir == f.dir) {
                out.push(f);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn valve_files() {
        let v = vdf("\"AppState\"\n{\n\t\"appid\"\t\t\"1145360\"\n\t\"name\"\t\t\"Hades \\\"x\\\"\"\n\t\"UserConfig\"\n\t{\n\t\t\"language\"\t\t\"english\"\n\t}\n}\n");
        assert_eq!(v[0], ("appstate/appid".into(), "1145360".into()));
        assert_eq!(v[1].1, "Hades \"x\"");
        assert_eq!(v[2].0, "appstate/userconfig/language");
        assert!(vdf("\"a\" { \"b").is_empty()); // cut short
    }
    #[test]
    fn xbox_ids() {
        // Known pairs: Windows' own calculator and Minecraft.
        assert_eq!(publisher_id("CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US"), "8wekyb3d8bbwe");
        let x = r#"<?xml version="1.0"?><Game configVersion="1"><Identity Name="Studio.Racer" Publisher="CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US" Version="1.0"/><ExecutableList><Executable Name="Bin\Racer.exe" Id="Game" TargetDeviceFamily="PC"/></ExecutableList><ShellVisuals DefaultDisplayName="Racer &amp; Friends" StoreLogo="a.png"/></Game>"#;
        let f = xbox_game(x, Path::new("D:\\XboxGames\\Racer\\Content"), "Racer").unwrap();
        assert_eq!((f.name.as_str(), f.exe.as_str()), ("Racer & Friends", "racer.exe"));
        assert_eq!(f.run, Run::App("Studio.Racer_8wekyb3d8bbwe!Game".into()));
    }
    #[test]
    fn epic_games_only() {
        let v = serde_json::json!({ "AppName": "Sugar", "DisplayName": "Rocket League®", "CatalogNamespace": "n", "CatalogItemId": "i", "InstallLocation": "D:\\Epic\\rocketleague", "AppCategories": ["public", "games"], "MainGameAppName": "Sugar" });
        let f = epic_item(&v).unwrap();
        assert_eq!((f.name.as_str(), f.dir.as_str()), ("Rocket League", "d:\\epic\\rocketleague"));
        let mut dlc = v.clone();
        dlc["AppName"] = "Extra".into();
        assert!(epic_item(&dlc).is_none());
    }
    #[test]
    fn looks_at_this_pc() {
        all(|_| {});
    }
}
