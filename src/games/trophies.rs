//! Achievements: Steam's, from the files it keeps here, and RetroAchievements', with your own
//! account's key.
use super::net::{self, enc};
use super::{art, dir, norm, now, with, Game, Run};
use md5::{Digest, Md5};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const RA: &str = "https://retroachievements.org/API/";
static SEEN: Mutex<Option<HashMap<String, (Instant, Value)>>> = Mutex::new(None);
/// After playing, there may be new ones.
pub fn stale() {
    *SEEN.lock().unwrap() = None;
}
fn account() -> Option<(String, String)> {
    with(|l| Some((l.accounts.ra_user.clone()?, l.accounts.ra_key.clone()?)))
}
/// Remembers answers for a few minutes: the site asks apps to go easy on it.
fn ask(page: &str, args: &str) -> Result<Value, String> {
    let (user, key) = account().ok_or("Link your RetroAchievements account in Settings first.")?;
    let id = format!("{page}?{args}");
    if let Some((t, v)) = SEEN.lock().unwrap().get_or_insert_default().get(&id) {
        if t.elapsed() < Duration::from_secs(240) {
            return Ok(v.clone());
        }
    }
    let v = net::json(&format!("{RA}{page}.php?u={}&y={}{args}", enc(&user), enc(&key)), None).map_err(|e| match e {
        net::Fail::None => "RetroAchievements didn't accept that name and key.".to_string(),
        net::Fail::Later => "RetroAchievements isn't answering right now.".to_string(),
    })?;
    if v["message"].is_string() || v["errors"].is_array() {
        return Err("RetroAchievements didn't accept that name and key.".into());
    }
    SEEN.lock().unwrap().get_or_insert_default().insert(id, (Instant::now(), v.clone()));
    Ok(v)
}

// ---------- Steam ----------

fn steam(app: u32) -> Option<Value> {
    let user = super::stores::steam_user(&super::stores::steam_dir()?)?;
    let b = std::fs::read(user.join(format!("config\\librarycache\\{app}.json"))).ok()?;
    steam_list(app, &serde_json::from_slice(&b).ok()?)
}
fn steam_list(app: u32, v: &Value) -> Option<Value> {
    let d = v.as_array()?.iter().find(|e| e[0] == "achievements")?[1]["data"].clone();
    let total = d["nTotal"].as_u64().filter(|n| *n > 0)?;
    let mut seen = std::collections::HashSet::new();
    let mut items = vec![];
    for k in ["vecHighlight", "vecUnachieved", "vecAchievedHidden"] {
        for a in d[k].as_array().into_iter().flatten() {
            if !seen.insert(a["strID"].to_string()) {
                continue;
            }
            let icon = a["strImage"].as_str().unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
            items.push(json!({ "name": a["strName"], "about": a["strDescription"], "icon": format!("steam/{app}/{icon}"), "earned": (a["bAchieved"] == true).then(|| a["rtUnlocked"].as_u64().unwrap_or(1).max(1)), "rare": a["flAchieved"] }));
        }
    }
    Some(json!({ "source": "Steam", "total": total, "earned": d["nAchieved"].as_u64().unwrap_or(0), "items": sorted(items) }))
}
/// Newest first, then the ones still to get, easiest first.
fn sorted(mut l: Vec<Value>) -> Vec<Value> {
    l.sort_by(|a, b| {
        let k = |v: &Value| v["earned"].as_u64().unwrap_or(0);
        k(b).cmp(&k(a)).then(b["rare"].as_f64().unwrap_or(0.0).total_cmp(&a["rare"].as_f64().unwrap_or(0.0)))
    });
    l
}

// ---------- RetroAchievements ----------

/// The code RetroAchievements knows a cartridge by. Discs go by name instead.
pub fn code(sys: &str, b: &[u8]) -> Option<String> {
    let mut v;
    let b = match sys {
        "nes" if b.starts_with(b"NES\x1a") => &b[16..],
        "fds" if b.starts_with(b"FDS\x1a") => &b[16..],
        "snes" if b.len() % 8192 == 512 => &b[512..],
        "pce" if b.len() % 131072 == 512 => &b[512..],
        "a7800" if b.get(1..10) == Some(b"ATARI7800") => &b[128..],
        "lynx" if b.starts_with(b"LYNX\0") => &b[64..],
        "n64" => {
            // Three byte orders are in use; the code is made from the console's own.
            v = b.to_vec();
            match b.first()? {
                0x37 => v.chunks_exact_mut(2).for_each(|c| c.swap(0, 1)),
                0x40 => v.chunks_exact_mut(4).for_each(|c| c.reverse()),
                _ => {}
            }
            &v
        }
        "nes" | "fds" | "snes" | "pce" | "a7800" | "lynx" | "gb" | "gbc" | "gba" | "md" | "sms" | "gg" | "32x" | "vb" | "ngp" | "ws" | "a2600" | "jaguar" => b,
        _ => return None,
    };
    Some(Md5::digest(b).iter().map(|b| format!("{b:02x}")).collect())
}
/// Every game a console has achievements for. Kept for a week.
fn console(ra: u32) -> Result<Value, String> {
    let f = dir().join(format!("ra-{ra}.json"));
    if let Some(v) = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).filter(|v| now().saturating_sub(v["at"].as_u64().unwrap_or(0)) < 7 * 86400) {
        return Ok(v["games"].clone());
    }
    let v = ask("API_GetGameList", &format!("&i={ra}&h=1&f=1"))?;
    let _ = std::fs::write(f, serde_json::to_vec(&json!({ "at": now(), "games": v })).unwrap_or_default());
    Ok(v)
}
fn find(g: &Game) -> Result<Option<u64>, String> {
    let Some(sys) = super::systems::system(&g.shelf).filter(|s| s.ra > 0) else { return Ok(None) };
    let list = console(sys.ra)?;
    let list = list.as_array().cloned().unwrap_or_default();
    if let Run::Rom(p) = &g.run {
        let zip = p.to_lowercase().ends_with(".zip") || p.to_lowercase().ends_with(".7z");
        let c = std::fs::metadata(p).ok().filter(|m| !zip && m.len() < 140_000_000).and_then(|_| std::fs::read(p).ok()).and_then(|b| code(sys.id, &b));
        if let Some(x) = c.and_then(|c| list.iter().find(|x| x["Hashes"].as_array().is_some_and(|h| h.iter().any(|h| h.as_str().is_some_and(|h| h.eq_ignore_ascii_case(&c)))))) {
            return Ok(x["ID"].as_u64());
        }
    }
    let want = norm(&g.name);
    // "Game A | Game B" lists other names. Hacks and demos start with ~.
    let hit = list.iter().find(|x| x["Title"].as_str().is_some_and(|t| !t.starts_with('~') && t.split('|').any(|t| norm(t) == want)));
    Ok(hit.and_then(|x| x["ID"].as_u64()))
}
fn when(s: &Value) -> Option<u64> {
    // "2026-12-27 08:30:00", always UTC.
    let n: Vec<i64> = s.as_str()?.split(['-', ' ', ':', 'T']).filter_map(|p| p.get(..p.len().min(4))?.trim_end_matches('Z').parse().ok()).collect();
    let [y, m, d, h, mi, sec, ..] = n[..] else { return None };
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + d - 1 - 719468;
    Some((days * 86400 + h * 3600 + mi * 60 + sec) as u64)
}
fn retro(id: u64) -> Result<Value, String> {
    let v = ask("API_GetGameInfoAndUserProgress", &format!("&g={id}"))?;
    let players = v["NumDistinctPlayers"].as_f64().unwrap_or(0.0).max(1.0);
    let items: Vec<Value> = v["Achievements"].as_object().into_iter().flatten().map(|(_, a)| {
        let hard = when(&a["DateEarnedHardcore"]);
        let earned = hard.or(when(&a["DateEarned"]));
        let badge = a["BadgeName"].as_str().unwrap_or("00000");
        json!({ "name": a["Title"], "about": a["Description"], "icon": format!("ra/Badge/{badge}{}.png", if earned.is_some() { "" } else { "_lock" }), "earned": earned, "hard": hard.is_some(), "points": a["Points"], "rare": (a["NumAwarded"].as_f64().unwrap_or(0.0) / players * 1000.0).round() / 10.0 })
    }).collect();
    Ok(json!({ "source": "RetroAchievements", "total": items.len(), "earned": items.iter().filter(|i| !i["earned"].is_null()).count(), "items": sorted(items), "link": format!("https://retroachievements.org/game/{id}") }))
}
/// Achievements for one game, or nothing when it has none.
pub fn of(g: &Game) -> Result<Value, String> {
    if super::systems::system(&g.shelf).is_none() {
        return Ok(if g.shelf == "steam" { steam(g.steam) } else { None }.unwrap_or(Value::Null));
    }
    if account().is_none() {
        return Ok(Value::Null);
    }
    let known = art::info(&g.id)["ra"].as_u64();
    let id = match known {
        Some(n) => Some(n),
        None => find(g)?,
    };
    let Some(id) = id else { return Ok(Value::Null) };
    if known.is_none() {
        art::learn(&g.id, json!({ "ra": id }));
    }
    retro(id).map(|v| if v["total"] == 0 { Value::Null } else { v })
}
/// Everything for the trophy page: your RetroAchievements card and how far along your Steam games are.
pub fn showcase() -> Value {
    let mut out = json!({});
    if account().is_some() {
        match ask("API_GetUserSummary", "&g=12&a=24") {
            Ok(v) => {
                let games: Vec<Value> = v["RecentlyPlayed"].as_array().into_iter().flatten().map(|g| {
                    let a = &v["Awarded"][g["GameID"].to_string().trim_matches('"')];
                    json!({ "name": g["Title"], "system": g["ConsoleName"], "icon": format!("ra{}", g["ImageIcon"].as_str().unwrap_or("")), "earned": a["NumAchieved"], "total": a["NumPossibleAchievements"], "last": when(&g["LastPlayed"]) })
                }).collect();
                let mut fresh: Vec<Value> = v["RecentAchievements"].as_object().into_iter().flatten().flat_map(|(_, l)| l.as_object().into_iter().flatten().map(|(_, a)| a.clone()).collect::<Vec<_>>()).map(|a| {
                    json!({ "name": a["Title"], "about": a["Description"], "game": a["GameTitle"], "points": a["Points"], "icon": format!("ra/Badge/{}.png", a["BadgeName"].as_str().unwrap_or("00000")), "earned": when(&a["DateAwarded"]) })
                }).collect();
                fresh.sort_by_key(|a| std::cmp::Reverse(a["earned"].as_u64()));
                out["ra"] = json!({ "user": v["User"], "pic": format!("ra{}", v["UserPic"].as_str().unwrap_or("")), "points": v["TotalPoints"], "soft": v["TotalSoftcorePoints"], "true": v["TotalTruePoints"], "rank": v["Rank"], "of": v["TotalRanked"], "since": v["MemberSince"], "motto": v["Motto"], "games": games, "fresh": fresh });
            }
            Err(e) => out["error"] = e.into(),
        }
    }
    let list: Vec<Game> = with(|l| l.games.iter().filter(|g| g.shelf == "steam" && !g.hidden).cloned().collect());
    let mut fresh = vec![];
    let mut games: Vec<Value> = list.iter().filter_map(|g| {
        let v = steam(g.steam)?;
        fresh.extend(v["items"].as_array().into_iter().flatten().filter(|a| !a["earned"].is_null()).take(6).map(|a| { let mut a = a.clone(); a["game"] = g.name.clone().into(); a }));
        Some(json!({ "id": g.id, "name": g.name, "cover": g.cover, "earned": v["earned"], "total": v["total"], "last": g.last }))
    }).collect();
    games.sort_by_key(|g| std::cmp::Reverse(g["last"].as_u64()));
    fresh.sort_by_key(|a| std::cmp::Reverse(a["earned"].as_u64()));
    fresh.truncate(24);
    if !games.is_empty() {
        out["steam"] = json!({ "games": games, "fresh": fresh });
    }
    out
}
/// Checks a name and key before keeping them.
pub fn link(user: &str, key: &str) -> Result<(), String> {
    let before = with(|l| l.accounts.clone());
    super::set_account("ra_user", user)?;
    super::set_account("ra_key", key)?;
    stale();
    let r = if user.trim().is_empty() || key.trim().is_empty() { Err("Both the name and the key are needed.".to_string()) } else { ask("API_GetUserSummary", "&g=12&a=24").and_then(|v| if v["User"].is_string() { Ok(()) } else { Err("RetroAchievements didn't accept that name and key.".into()) }) };
    if r.is_err() {
        super::change(|l| l.accounts = before);
        super::save_now();
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codes() {
        let plain = Md5::digest(b"game").iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(code("gb", b"game").unwrap(), plain);
        let mut nes = b"NES\x1a".to_vec();
        nes.extend([0; 12]);
        nes.extend(b"game");
        assert_eq!(code("nes", &nes).unwrap(), plain);
        // The same cartridge in each byte order.
        let z = [0x80, 0x37, 0x12, 0x40, 1, 2, 3, 4];
        assert_eq!(code("n64", &z), code("n64", &[0x37, 0x80, 0x40, 0x12, 2, 1, 4, 3]));
        assert_eq!(code("n64", &z), code("n64", &[0x40, 0x12, 0x37, 0x80, 4, 3, 2, 1]));
        assert!(code("ps2", b"x").is_none());
    }
    #[test]
    fn dates() {
        assert_eq!(when(&json!("1970-01-02 00:00:01")), Some(86401));
        assert_eq!(when(&json!("2026-12-27 08:30:00")), Some(1798360200));
        assert_eq!(when(&Value::Null), None);
    }
    #[test]
    fn steam_file() {
        let a = |id: &str, on: bool, r: f64| json!({ "strID": id, "strName": id, "strDescription": "d", "bAchieved": on, "rtUnlocked": 5, "strImage": "https://x/apps/1/ab.jpg", "flAchieved": r });
        let v = json!([["news", { "data": [] }], ["achievements", { "version": 2, "data": { "nAchieved": 1, "nTotal": 3, "vecHighlight": [a("A", true, 50.0)], "vecUnachieved": [a("B", false, 2.0), a("C", false, 40.0)], "vecAchievedHidden": [] } }]]);
        let l = steam_list(7, &v).unwrap();
        assert_eq!((l["earned"].as_u64(), l["total"].as_u64()), (Some(1), Some(3)));
        assert_eq!(l["items"].as_array().unwrap().iter().map(|i| i["name"].as_str().unwrap()).collect::<Vec<_>>(), ["A", "C", "B"]);
        assert_eq!(l["items"][0]["icon"], "steam/7/ab.jpg");
        assert!(steam_list(7, &json!({ "odd": 1 })).is_none());
    }
}
