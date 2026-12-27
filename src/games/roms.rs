//! Finds emulators and the games that go with them, and tells discs apart by what's on them.
use super::systems::*;
use super::{Found, Run};
use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

fn low(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}
fn ext(p: &Path) -> String {
    p.extension().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

// ---------- what a disc is ----------

struct Disc {
    f: File,
    /// Bytes per sector in the file, and where the data in each starts.
    sector: u64,
    skip: u64,
}
impl Disc {
    fn at(&mut self, pos: u64, n: usize) -> Option<Vec<u8>> {
        let mut b = vec![0; n];
        self.f.seek(SeekFrom::Start(pos)).ok()?;
        self.f.read_exact(&mut b).ok()?;
        Some(b)
    }
    fn open(p: &Path) -> Option<Disc> {
        let mut d = Disc { f: File::open(p).ok()?, sector: 2048, skip: 0 };
        for (sector, skip) in [(2048, 0), (2352, 24), (2352, 16), (2336, 8)] {
            if d.at(16 * sector + skip + 1, 5).is_some_and(|b| b == b"CD001") {
                (d.sector, d.skip) = (sector, skip);
                return Some(d);
            }
        }
        Some(d)
    }
    fn read(&mut self, lba: u64, size: usize) -> Option<Vec<u8>> {
        let mut out = vec![];
        for i in 0..size.div_ceil(2048).min(64) as u64 {
            out.extend(self.at((lba + i) * self.sector + self.skip, 2048)?);
        }
        out.truncate(size);
        Some(out)
    }
    /// A file in the disc's main folder.
    fn file(&mut self, name: &str) -> Option<Vec<u8>> {
        let head = self.read(16, 2048)?;
        let u = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let dir = self.read(u(&head[158..]) as u64, (u(&head[166..]) as usize).min(65536))?;
        let mut i = 0;
        while i + 33 < dir.len() {
            let n = dir[i] as usize;
            if n == 0 {
                i = (i / 2048 + 1) * 2048; // entries never cross a sector
                continue;
            }
            let e = dir.get(i..i + n)?;
            let id = e.get(33..33 + e[32] as usize)?;
            if String::from_utf8_lossy(id).split(';').next().is_some_and(|x| x.eq_ignore_ascii_case(name)) {
                return self.read(u(&e[2..]) as u64, (u(&e[10..]) as usize).min(8192));
            }
            i += n;
        }
        None
    }
}
/// The console a disc picture is for, and the number printed on the disc if it has one.
pub fn probe(p: &Path) -> Option<(&'static str, String)> {
    let mut d = Disc::open(p)?;
    let head = d.at(0, 0x100)?;
    let be = |o: usize| u32::from_be_bytes([head[o], head[o + 1], head[o + 2], head[o + 3]]);
    let code = |b: &[u8]| String::from_utf8_lossy(b).trim_matches(|c: char| !c.is_ascii_alphanumeric()).to_string();
    match &head[..4] {
        b"RVZ\x01" | b"WIA\x01" => return Some((if be(0x48) == 1 { "gc" } else { "wii" }, code(&head[0x58..0x5E]))),
        b"WBFS" => return Some(("wii", d.at(0x200, 6).map(|b| code(&b)).unwrap_or_default())),
        b"CISO" if be(0x18) != 0x5D1C9EA3 => {
            // PSP's packed discs share these letters with the GameCube's.
            let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
            return Some((if size == 0 || size == 0x18 { "psp" } else { "gc" }, String::new()));
        }
        _ => {}
    }
    if be(0x1C) == 0xC233_9F3D {
        return Some(("gc", code(&head[..6])));
    }
    if be(0x18) == 0x5D1C_9EA3 {
        return Some(("wii", code(&head[..6])));
    }
    for (at, sys) in [(0x10000, "xbox"), (0x1831_0000, "xbox"), (0xFDA_0000, "x360"), (0x209_0000, "x360")] {
        if d.at(at, 20).is_some_and(|b| b == b"MICROSOFT*XBOX*MEDIA") {
            return Some((sys, String::new()));
        }
    }
    let start = if d.sector == 2048 { head[..64].to_vec() } else { d.at(d.skip, 64)? };
    let start = String::from_utf8_lossy(&start).into_owned();
    if start.starts_with("SEGA SEGASATURN") {
        return Some(("saturn", start.get(32..42).unwrap_or("").trim().into()));
    }
    if start.starts_with("SEGA SEGAKATANA") {
        return Some(("dc", String::new()));
    }
    if start.starts_with("SEGADISCSYSTEM") || start.starts_with("SEGABOOTDISC") {
        return Some(("scd", String::new()));
    }
    let vol = String::from_utf8_lossy(&d.read(16, 2048)?[8..40]).trim().to_uppercase();
    if vol.starts_with("PSP GAME") {
        let id = d.file("UMD_DATA.BIN").map(|b| String::from_utf8_lossy(&b).split('|').next().unwrap_or("").to_string()).unwrap_or_default();
        return Some(("psp", id));
    }
    if d.file("PS3_DISC.SFB").is_some() {
        return Some(("ps3", String::new()));
    }
    if let Some(b) = d.file("SYSTEM.CNF") {
        let t = String::from_utf8_lossy(&b).to_uppercase();
        let id = t.split(['\\', ':', ';', '\r', '\n', ' ']).find(|w| w.len() >= 11 && w.as_bytes()[4] == b'_').unwrap_or("").replace('_', "-").replace('.', "");
        return Some((if t.contains("BOOT2") { "ps2" } else { "ps1" }, id));
    }
    vol.starts_with("PLAYSTATION").then_some(("ps1", String::new()))
}
/// The name inside a PlayStation game's own info file.
pub fn sfo(b: &[u8], want: &str) -> Option<String> {
    let u32at = |o: usize| b.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let u16at = |o: usize| b.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    if !b.starts_with(b"\0PSF") {
        return None;
    }
    let (keys, data, n) = (u32at(8)?, u32at(12)?, u32at(16)?);
    (0..n.min(200)).find_map(|i| {
        let e = 20 + i * 16;
        let k = b.get(keys + u16at(e)?..)?.split(|c| *c == 0).next()?;
        (k == want.as_bytes()).then_some(())?;
        let at = data + u32at(e + 12)?;
        Some(String::from_utf8_lossy(b.get(at..at + u32at(e + 4)?)?).trim_matches('\0').trim().to_string())
    })
}

// ---------- names ----------

/// "Legend of Zelda, The (USA) (Rev 1) [!]" to "The Legend of Zelda", with what was in brackets.
pub fn tidy(stem: &str) -> (String, Vec<String>) {
    let (mut name, mut tags, mut cur, mut depth) = (String::new(), vec![], String::new(), 0);
    for c in stem.chars() {
        match c {
            '(' | '[' if depth == 0 => depth = 1,
            ')' | ']' if depth == 1 => {
                depth = 0;
                tags.push(std::mem::take(&mut cur));
            }
            _ if depth > 0 => cur.push(c),
            _ => name.push(c),
        }
    }
    if name.trim().is_empty() {
        name = stem.into();
    }
    if !name.contains(' ') {
        name = name.replace(['_', '.'], " ");
    }
    let mut name = name.replace('_', " ").split_whitespace().collect::<Vec<_>>().join(" ");
    for the in ["The", "A", "An", "Les", "Le", "La", "Die", "Der", "Das", "El"] {
        // Also in the middle: "Legend of Zelda, The - Link's Awakening".
        for (from, to) in [(format!(", {the} - "), " - "), (format!(", {the}"), "")] {
            if let Some(i) = name.find(&from).filter(|i| !to.is_empty() || i + from.len() == name.len()) {
                name = format!("{the} {}{to}{}", &name[..i], &name[i + from.len()..]);
            }
        }
    }
    (name.trim_matches([' ', '-']).to_string(), tags)
}
fn disc_no(tags: &[String]) -> Option<u32> {
    tags.iter().find_map(|t| t.to_lowercase().strip_prefix("disc ").or(t.to_lowercase().strip_prefix("disk ")).or(t.to_lowercase().strip_prefix("cd ")).and_then(|n| n.split(' ').next()?.parse().ok()))
}

// ---------- which console a file is for ----------

fn named(dirs: &[String]) -> Option<&'static System> {
    // The closest folder wins: "Roms\Sony\PS2" is a PS2 folder.
    dirs.iter().rev().take(4).find_map(|d| SYSTEMS.iter().find(|s| s.folders.contains(&d.as_str()) || s.name.eq_ignore_ascii_case(d) || (!s.lb.is_empty() && s.lb.eq_ignore_ascii_case(d)) || (!s.libretro.is_empty() && s.libretro.eq_ignore_ascii_case(d))))
}
fn takes(s: &System, e: &str) -> bool {
    s.sure.contains(&e) || s.maybe.contains(&e)
}
/// `dirs` are the names of the folders above it, lowercase.
fn console(p: &Path, e: &str, dirs: &[String]) -> Option<&'static System> {
    let by_name = named(dirs).filter(|s| takes(s, e));
    match e {
        "iso" | "gcz" | "rvz" | "wia" | "ciso" | "cso" => {
            // What's on the disc beats the folder's name.
            let by_disc = probe(p).and_then(|(s, _)| system(s));
            by_disc.or(by_name)
        }
        "cue" => first_track(p).and_then(|t| probe(&t)).and_then(|(s, _)| system(s)).or(by_name),
        "3ds" => by_name.or_else(|| {
            let mut f = File::open(p).ok()?;
            let mut b = [0; 4];
            f.seek(SeekFrom::Start(0x100)).ok()?;
            f.read_exact(&mut b).ok()?;
            (&b == b"NCSD").then(|| system("3ds")).flatten() // not a 3DS Max file
        }),
        _ => SYSTEMS.iter().find(|s| s.sure.contains(&e)).or(by_name),
    }
}
/// Every file a list like .cue, .gdi or .m3u points to.
fn parts(p: &Path) -> Vec<PathBuf> {
    if std::fs::metadata(p).is_ok_and(|m| m.len() > 200_000) {
        return vec![];
    }
    let t = String::from_utf8_lossy(&std::fs::read(p).unwrap_or_default()).into_owned();
    let dir = p.parent().unwrap_or(Path::new(""));
    let names: Vec<String> = match ext(p).as_str() {
        "cue" => t.lines().filter_map(|l| l.trim().strip_prefix("FILE ")).filter_map(|l| if l.starts_with('"') { l.split('"').nth(1) } else { l.rsplit_once(' ').map(|x| x.0) }).map(String::from).collect(),
        "gdi" => t.lines().skip(1).filter_map(|l| if l.contains('"') { l.split('"').nth(1) } else { l.split_whitespace().nth(4) }).map(String::from).collect(),
        _ => t.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect(),
    };
    names.into_iter().map(|n| dir.join(n)).collect()
}
fn first_track(p: &Path) -> Option<PathBuf> {
    parts(p).into_iter().next().filter(|p| p.is_file())
}

// ---------- looking ----------

#[derive(Default)]
pub struct Haul {
    /// Program path of each emulator, by its name.
    pub emus: BTreeMap<String, String>,
    pub games: Vec<Found>,
}
/// Every kind of file in one folder, sorted out together so a disc's pieces stay one game.
fn folder(dir: &Path, files: Vec<PathBuf>, only: Option<&'static System>, out: &mut Haul) {
    let dirs: Vec<String> = dir.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
    let mut inside = HashSet::new();
    for f in files.iter().filter(|f| matches!(ext(f).as_str(), "cue" | "gdi" | "m3u")) {
        for p in parts(f) {
            inside.insert(p.to_string_lossy().to_lowercase());
        }
    }
    let mut discs: BTreeMap<(String, String), Vec<(u32, String, u64)>> = BTreeMap::new();
    for f in files {
        let (e, path) = (ext(&f), f.to_string_lossy().into_owned());
        if inside.contains(&path.to_lowercase()) || !SYSTEMS.iter().any(|s| takes(s, &e)) {
            continue;
        }
        // A track without its .cue still counts, but not beside one of the same name.
        if matches!(e.as_str(), "bin" | "img") && f.with_extension("cue").is_file() {
            continue;
        }
        let size = std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
        if size < 256 && !matches!(e.as_str(), "cue" | "m3u" | "gdi") {
            continue;
        }
        let Some(s) = only.filter(|s| takes(s, &e)).or_else(|| if only.is_none() { console(&f, &e, &dirs) } else { None }) else { continue };
        let stem = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        // Consoles' own start-up files are not games.
        if s.id == "arcade" && ["neogeo", "pgm", "qsound", "cpzn1", "decocass", "skns", "isgsm"].contains(&stem.to_lowercase().as_str()) || stem.to_lowercase().contains("bios") {
            continue;
        }
        let (name, tags) = tidy(&stem);
        let name = if stem.eq_ignore_ascii_case("eboot") || name.len() < 2 { tidy(&dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).0 } else { name };
        match disc_no(&tags) {
            Some(n) => discs.entry((s.id.into(), name)).or_default().push((n, path, size)),
            None => out.games.push(rom(s, &name, &path, size, tags)),
        }
    }
    for ((sys, name), mut l) in discs {
        l.sort();
        let mut g = rom(system(&sys).unwrap(), &name, &l[0].1, l.iter().map(|x| x.2).sum(), vec![]);
        g.discs = l.into_iter().map(|x| x.1).collect();
        out.games.push(g);
    }
}
fn rom(s: &System, name: &str, path: &str, size: u64, tags: Vec<String>) -> Found {
    Found { id: format!("rom:{}", path.to_lowercase()), shelf: s.id.into(), name: name.into(), run: Run::Rom(path.into()), size, tags: tags.into_iter().filter(|t| t.len() < 40).take(5).collect(), ..Default::default() }
}

const SKIP: &[&str] = &[
    "windows", "$recycle.bin", "system volume information", "programdata", "node_modules", ".git", "winsxs", "windowsapps", "xboxgames", "steamapps", "epic games", "recovery", "perflogs", "msocache", "cache", "temp", "tmp", "__pycache__",
    ".cargo", ".rustup", "target", "site-packages", "logs", "crashdumps", "packages", "microsoft", "nvidia", "amd", "intel", "shaders", "textures", "saves", "savestates", "system", "bios",
];
/// Looks through folders for emulators and games. `only` is the console a folder was added for.
pub fn look(roots: &[(PathBuf, usize)], only: Option<&'static System>, keep_going: &dyn Fn(usize) -> bool) -> Haul {
    let mut out = Haul::default();
    let (mut todo, mut n): (Vec<(PathBuf, usize)>, usize) = (roots.to_vec(), 0);
    let mut seen = HashSet::new();
    while let Some((dir, depth)) = todo.pop() {
        if !seen.insert(dir.to_string_lossy().to_lowercase()) {
            continue;
        }
        let mut files = vec![];
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            n += 1;
            let (p, Ok(t)) = (e.path(), e.file_type()) else { continue };
            if t.is_dir() {
                let l = low(&p);
                if p.join("PS3_GAME\\PARAM.SFO").is_file() && only.is_none_or(|s| s.id == "ps3") {
                    let b = std::fs::read(p.join("PS3_GAME\\PARAM.SFO")).unwrap_or_default();
                    let name = sfo(&b, "TITLE").unwrap_or_else(|| tidy(&e.file_name().to_string_lossy()).0);
                    let run = p.join("PS3_GAME\\USRDIR\\EBOOT.BIN");
                    out.games.push(rom(system("ps3").unwrap(), &name.replace('\n', " "), &run.to_string_lossy(), 0, vec![]));
                } else if depth > 0 && (only.is_some() || !SKIP.contains(&l.as_str())) && !l.starts_with('.') {
                    todo.push((p, depth - 1));
                }
            } else if t.is_file() {
                if let Some(e) = (ext(&p) == "exe").then(|| emu(&low(&p))).flatten() {
                    let new = p.to_string_lossy().into_owned();
                    let old = out.emus.entry(e.name.into()).or_insert_with(|| new.clone());
                    // Two copies? The one used most recently.
                    let when = |p: &str| std::fs::metadata(p).and_then(|m| m.modified()).ok();
                    if *old != new && when(&new) > when(old) {
                        *old = new;
                    }
                }
                files.push(p);
            }
        }
        folder(&dir, files, only, &mut out);
        if !keep_going(n) {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join("frosty-roms").join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    /// A tiny disc with one file in its main folder.
    fn disc(volume: &str, name: &str, body: &[u8]) -> Vec<u8> {
        let mut b = vec![0u8; 2048 * 20];
        b[16 * 2048 + 1..][..5].copy_from_slice(b"CD001");
        b[16 * 2048 + 8..][..volume.len()].copy_from_slice(volume.as_bytes());
        b[16 * 2048 + 158..][..4].copy_from_slice(&18u32.to_le_bytes());
        b[16 * 2048 + 166..][..4].copy_from_slice(&2048u32.to_le_bytes());
        let id = format!("{name};1");
        let e = &mut b[18 * 2048..];
        e[0] = (33 + id.len()) as u8;
        e[2..6].copy_from_slice(&19u32.to_le_bytes());
        e[10..14].copy_from_slice(&(body.len() as u32).to_le_bytes());
        e[32] = id.len() as u8;
        e[33..33 + id.len()].copy_from_slice(id.as_bytes());
        b[19 * 2048..][..body.len()].copy_from_slice(body);
        b
    }
    #[test]
    fn names() {
        let t = |s: &str| tidy(s).0;
        assert_eq!(t("Legend of Zelda, The - A Link to the Past (USA) [!]"), "The Legend of Zelda - A Link to the Past");
        assert_eq!(t("Crash_Bandicoot_(USA)"), "Crash Bandicoot");
        assert_eq!(t("Simpsons, The (Europe) (En,Fr)"), "The Simpsons");
        assert_eq!(tidy("Final Fantasy VII (USA) (Disc 2)").1, ["USA", "Disc 2"]);
        assert_eq!(t("(Demo)"), "(Demo)");
    }
    #[test]
    fn discs() {
        let d = at("discs");
        std::fs::write(d.join("a.iso"), disc("PLAYSTATION", "SYSTEM.CNF", b"BOOT2 = cdrom0:\\SLUS_209.46;1\r\nVER = 1.00")).unwrap();
        std::fs::write(d.join("b.iso"), disc("PLAYSTATION", "SYSTEM.CNF", b"BOOT = cdrom:\\SCUS_949.00;1\r\n")).unwrap();
        std::fs::write(d.join("c.iso"), disc("PSP GAME", "UMD_DATA.BIN", b"ULUS-10041|1234")).unwrap();
        assert_eq!(probe(&d.join("a.iso")), Some(("ps2", "SLUS-20946".into())));
        assert_eq!(probe(&d.join("b.iso")), Some(("ps1", "SCUS-94900".into())));
        assert_eq!(probe(&d.join("c.iso")), Some(("psp", "ULUS-10041".into())));
        let mut gc = vec![0u8; 0x20000];
        gc[..6].copy_from_slice(b"GALE01");
        gc[0x1C..0x20].copy_from_slice(&0xC233_9F3Du32.to_be_bytes());
        std::fs::write(d.join("d.iso"), gc).unwrap();
        assert_eq!(probe(&d.join("d.iso")), Some(("gc", "GALE01".into())));
        std::fs::write(d.join("linux.iso"), disc("Ubuntu", "README", b"hi")).unwrap();
        assert_eq!(probe(&d.join("linux.iso")), None);
    }
    #[test]
    fn a_messy_drive() {
        let d = at("drive");
        let put = |p: &str, b: &[u8]| {
            let f = d.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, b).unwrap();
        };
        let some = vec![7u8; 4096];
        put("Emulators\\DuckStation\\duckstation-qt-x64-ReleaseLTCG.exe", &some);
        put("Emulators\\DuckStation\\updater.exe", &some);
        put("Emulators\\mamebuilder\\mamebuilder.exe", &some);
        put("Roms\\PS1\\Final Fantasy VII (USA) (Disc 1).cue", b"FILE \"Final Fantasy VII (USA) (Disc 1).bin\" BINARY\r\n  TRACK 01 MODE2/2352");
        put("Roms\\PS1\\Final Fantasy VII (USA) (Disc 1).bin", &some);
        put("Roms\\PS1\\Final Fantasy VII (USA) (Disc 2).cue", b"FILE \"Final Fantasy VII (USA) (Disc 2).bin\" BINARY\r\n");
        put("Roms\\PS1\\Final Fantasy VII (USA) (Disc 2).bin", &some);
        put("Roms\\PS1\\scph1001 bios.bin", &some);
        put("Roms\\Genesis\\Sonic (World).md", &some);
        put("Project\\readme.md", &some); // a text file, not a Mega Drive game
        put("Downloads\\Metroid Fusion (USA).gba", &some);
        put("Downloads\\setup.iso", &disc("SETUP", "A", b"x"));
        put("steamapps\\common\\x\\thing.gba", &some);
        put("PS3\\Skate 3\\PS3_GAME\\PARAM.SFO", b"nope");
        let h = look(&[(d.clone(), 5)], None, &|_| true);
        assert_eq!(h.emus.keys().collect::<Vec<_>>(), ["DuckStation"]);
        let mut g: Vec<_> = h.games.iter().map(|g| (g.shelf.as_str(), g.name.as_str(), g.discs.len())).collect();
        g.sort();
        assert_eq!(g, [("gba", "Metroid Fusion", 0), ("md", "Sonic", 0), ("ps1", "Final Fantasy VII", 2), ("ps3", "Skate 3", 0)]);
        // A folder you add for one console takes only what that console plays.
        let h = look(&[(d.join("Roms"), 5)], system("ps1"), &|_| true);
        assert!(h.games.iter().all(|g| g.shelf == "ps1") && h.games.len() == 1);
    }
}
