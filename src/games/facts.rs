//! The nerdy side of a game: what it was made with and what's in its folder.
use super::Run;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Reads the program's header: 32 or 64-bit, and when it was built.
fn program(p: &Path) -> Option<&'static str> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(p).ok()?;
    let mut b = [0u8; 64];
    f.read_exact(&mut b).ok()?;
    let at = u32::from_le_bytes([b[60], b[61], b[62], b[63]]) as u64;
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut h = [0u8; 6];
    f.read_exact(&mut h).ok()?;
    if &h[..4] != b"PE\0\0" {
        return None;
    }
    match u16::from_le_bytes([h[4], h[5]]) {
        0x8664 => Some("64-bit"),
        0x14C => Some("32-bit"),
        0xAA64 => Some("ARM64"),
        _ => None,
    }
}
/// What files in a game's folder give away. Names only, all lowercase.
pub fn clues(files: &[String]) -> (Option<&'static str>, Vec<&'static str>) {
    let any = |w: &str| files.iter().any(|f| f.contains(w));
    let name = |w: &str| files.iter().any(|f| f.rsplit('\\').next() == Some(w));
    let engine = if name("unityplayer.dll") { Some("Unity") }
        else if any("-win64-shipping.exe") || any("\\engine\\binaries\\") { Some("Unreal Engine") }
        else if name("engine2.dll") { Some("Source 2") }
        else if name("hl2.exe") || name("vphysics.dll") { Some("Source") }
        else if name("data.win") { Some("GameMaker") }
        else if files.iter().any(|f| f.ends_with(".pck")) && !any("wwise") && files.iter().filter(|f| f.ends_with(".pck")).count() < 3 { Some("Godot") }
        else if any("\\renpy\\") { Some("Ren'Py") }
        else if any("rpg_core.js") || any("rmmz_core.js") || files.iter().any(|f| f.ends_with(".rgss3a")) { Some("RPG Maker") }
        else if name("crysystem.dll") || any("\\cryengine") { Some("CryEngine") }
        else if any("\\fna.dll") { Some("FNA") } else if any("monogame.framework") { Some("MonoGame") }
        else if files.iter().any(|f| f.ends_with(".forge")) { Some("Anvil") }
        else if files.iter().any(|f| f.ends_with(".cas")) && files.iter().any(|f| f.ends_with(".toc")) { Some("Frostbite") }
        else if any("\\re_chunk_000") { Some("RE Engine") }
        else if name("adobe air.dll") { Some("Adobe AIR") }
        else { None };
    let mut tech = vec![];
    for (w, t) in [
        ("nvngx_dlssg", "DLSS Frame Generation"), ("nvngx_dlssd", "DLSS Ray Reconstruction"), ("nvngx_dlss.", "DLSS"), ("libxess", "Intel XeSS"), ("amd_fidelityfx", "AMD FSR"), ("ffx_fsr", "AMD FSR"), ("nvlowlatency", "NVIDIA Reflex"), ("sl.reflex", "NVIDIA Reflex"),
        ("d3d12core.dll", "DirectX 12"), ("dstorage.dll", "DirectStorage"), ("vulkan-1.dll", "Vulkan"), ("physx", "PhysX"), ("easyanticheat", "Easy Anti-Cheat"), ("battleye", "BattlEye"), ("denuvo", "Denuvo"), ("fmod", "FMOD sound"), ("wwise", "Wwise sound"), ("aksoundengine", "Wwise sound"), ("bink2", "Bink video"),
        ("steam_api", "Steamworks"), ("openvr_api", "VR support"), ("discord_game_sdk", "Discord presence"),
    ] {
        if any(w) && !tech.contains(&t) {
            tech.push(t);
        }
    }
    (engine, tech)
}
fn bits(run: &Run, dir: &str) -> (Vec<String>, u64, Option<PathBuf>) {
    let (mut files, mut size, mut todo) = (vec![], 0, vec![(PathBuf::from(dir), 0)]);
    while let Some((d, depth)) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            if files.len() > 60_000 {
                break;
            }
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                if depth < 9 {
                    todo.push((e.path(), depth + 1));
                }
                continue;
            }
            size += e.metadata().map(|m| m.len()).unwrap_or(0);
            files.push(e.path().to_string_lossy().to_lowercase());
        }
    }
    let exe = match run {
        Run::Exe { path, .. } if Path::new(path).is_file() => Some(PathBuf::from(path)),
        _ => super::stores::main_exe(Path::new(dir)),
    };
    (files, size, exe)
}
pub fn of(g: &super::Game) -> Value {
    let mut out = json!({});
    if let Run::Rom(p) = &g.run {
        let f = Path::new(p);
        out["file"] = f.file_name().map(|n| n.to_string_lossy().into_owned()).into();
        out["where"] = f.parent().map(|n| n.to_string_lossy().into_owned()).into();
        out["format"] = f.extension().map(|n| n.to_string_lossy().to_uppercase()).into();
        out["size"] = g.size.into();
        out["tags"] = json!(g.tags);
        let serial = super::roms::probe(f).map(|p| p.1).filter(|s| !s.is_empty());
        out["serial"] = serial.into();
        return out;
    }
    if g.dir.is_empty() || !Path::new(&g.dir).is_dir() {
        return out;
    }
    let (files, size, exe) = bits(&g.run, &g.dir);
    let (engine, tech) = clues(&files);
    out["where"] = g.dir.clone().into();
    out["size"] = size.max(g.size).into();
    out["files"] = files.len().into();
    out["engine"] = engine.into();
    out["tech"] = json!(tech);
    if let Some(e) = exe {
        out["exe"] = e.file_name().map(|n| n.to_string_lossy().into_owned()).into();
        out["bits"] = program(&e).into();
    }
    out
}
/// This PC, to hold up against what a game asks for.
pub fn pc() -> Value {
    use windows::Win32::System::Registry::*;
    use windows::Win32::System::SystemInformation::*;
    let cpu = super::stores::reg(HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString").map(|c| c.replace("(R)", "").replace("(TM)", "").split(" @").next().unwrap_or("").trim().to_string());
    let base = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let cards: Vec<String> = super::stores::reg_keys(HKEY_LOCAL_MACHINE, base).iter().filter_map(|k| super::stores::reg(HKEY_LOCAL_MACHINE, &format!("{base}\\{k}"), "DriverDesc")).filter(|d| !d.contains("Basic") && !d.contains("Virtual") && !d.contains("Remote")).collect();
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe {
        let _ = GlobalMemoryStatusEx(&mut m);
    }
    // The separate card, if there's one beside the processor's own.
    let card = cards.iter().find(|c| c.contains("RTX") || c.contains("GTX") || c.contains(" RX ") || c.contains("Arc")).or(cards.first());
    json!({ "Processor": cpu, "Graphics": card, "Memory": (m.ullTotalPhys as f64 / 1073741824.0).round() })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn engines() {
        let v = |l: &[&str]| clues(&l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(v(&["d:\\g\\unityplayer.dll", "d:\\g\\plugins\\nvngx_dlss.dll", "d:\\g\\easyanticheat\\setup.exe"]), (Some("Unity"), vec!["DLSS", "Easy Anti-Cheat"]));
        assert_eq!(v(&["d:\\g\\x\\binaries\\win64\\x-win64-shipping.exe"]).0, Some("Unreal Engine"));
        assert_eq!(v(&["d:\\g\\game.exe"]), (None, vec![]));
        assert_eq!(program(Path::new("c:\\windows\\explorer.exe")), Some("64-bit"));
        assert!(pc()["Memory"].as_f64().unwrap() > 0.0);
    }
}
