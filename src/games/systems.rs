//! Every console Frosty knows, the files its games come in, and the emulators that play them.

pub struct System {
    pub id: &'static str,
    pub name: &'static str,
    pub maker: &'static str,
    pub year: u16,
    pub color: &'static str,
    /// Its number on RetroAchievements. 0 when it has none.
    pub ra: u32,
    /// Its names in the LaunchBox database, in libretro's picture library, and on Wikipedia.
    pub lb: &'static str,
    pub libretro: &'static str,
    pub wiki: &'static str,
    /// Endings only this console uses, so a file anywhere counts.
    pub sure: &'static [&'static str],
    /// Endings others use as well. These need a folder with one of the names below.
    pub maybe: &'static [&'static str],
    pub folders: &'static [&'static str],
    /// Box shape, width over height.
    pub shape: f32,
    /// RetroArch cores that play it, best first.
    pub cores: &'static [&'static str],
}

macro_rules! systems { ($($id:literal $name:literal $maker:literal $year:literal $color:literal $ra:literal $lb:literal $lr:literal $wiki:literal [$($s:literal)*] [$($m:literal)*] [$($f:literal)*] $shape:literal [$($c:literal)*];)*) => {
    pub const SYSTEMS: &[System] = &[$(System { id: $id, name: $name, maker: $maker, year: $year, color: $color, ra: $ra, lb: $lb, libretro: $lr, wiki: $wiki, sure: &[$($s),*], maybe: &[$($m),*], folders: &[$($f),*], shape: $shape, cores: &[$($c),*] }),*];
} }
systems! {
    "nes" "NES" "Nintendo" 1983 "#d8473f" 7 "Nintendo Entertainment System" "Nintendo - Nintendo Entertainment System" "Nintendo Entertainment System" ["nes" "unf" "unif"] ["zip" "7z"] ["nes" "famicom" "nintendo entertainment system"] 0.71 ["mesen" "nestopia" "fceumm"];
    "fds" "Famicom Disk System" "Nintendo" 1986 "#c9a13b" 81 "Nintendo Famicom Disk System" "Nintendo - Family Computer Disk System" "Famicom Disk System" ["fds"] ["zip"] ["fds" "famicom disk system"] 1.0 ["mesen" "nestopia"];
    "snes" "Super Nintendo" "Nintendo" 1990 "#8a7bd6" 3 "Super Nintendo Entertainment System" "Nintendo - Super Nintendo Entertainment System" "Super Nintendo Entertainment System" ["sfc" "smc" "swc"] ["zip" "7z"] ["snes" "sfc" "super nintendo" "super famicom"] 1.38 ["snes9x" "bsnes"];
    "n64" "Nintendo 64" "Nintendo" 1996 "#4aa564" 2 "Nintendo 64" "Nintendo - Nintendo 64" "Nintendo 64" ["z64" "n64" "v64"] ["zip" "7z"] ["n64" "nintendo 64"] 1.38 ["mupen64plus_next" "parallel_n64"];
    "gb" "Game Boy" "Nintendo" 1989 "#9bae54" 4 "Nintendo Game Boy" "Nintendo - Game Boy" "Game Boy" ["gb"] ["zip" "7z"] ["gb" "game boy" "gameboy"] 1.0 ["gambatte" "mgba"];
    "gbc" "Game Boy Color" "Nintendo" 1998 "#b45fc4" 6 "Nintendo Game Boy Color" "Nintendo - Game Boy Color" "Game Boy Color" ["gbc"] ["zip" "7z"] ["gbc" "game boy color" "gameboy color"] 1.0 ["gambatte" "mgba"];
    "gba" "Game Boy Advance" "Nintendo" 2001 "#6d6fd8" 5 "Nintendo Game Boy Advance" "Nintendo - Game Boy Advance" "Game Boy Advance" ["gba" "agb"] ["zip" "7z"] ["gba" "game boy advance" "gameboy advance"] 1.0 ["mgba" "vba_next"];
    "nds" "Nintendo DS" "Nintendo" 2004 "#9fb4c8" 18 "Nintendo DS" "Nintendo - Nintendo DS" "Nintendo DS" ["nds" "dsi"] ["zip" "7z"] ["nds" "ds" "nintendo ds"] 1.12 ["melondsds" "melonds" "desmume"];
    "3ds" "Nintendo 3DS" "Nintendo" 2011 "#e0605a" 62 "Nintendo 3DS" "Nintendo - Nintendo 3DS" "Nintendo 3DS" ["cci" "cxi"] ["3ds" "cia" "3dsx"] ["3ds" "n3ds" "nintendo 3ds"] 1.12 ["citra"];
    "vb" "Virtual Boy" "Nintendo" 1995 "#d4313f" 28 "Nintendo Virtual Boy" "Nintendo - Virtual Boy" "Virtual Boy" [] ["vb" "zip"] ["vb" "virtual boy" "virtualboy"] 0.72 ["mednafen_vb"];
    "gc" "GameCube" "Nintendo" 2001 "#7767c9" 16 "Nintendo GameCube" "Nintendo - GameCube" "GameCube" ["gcm"] ["iso" "gcz" "rvz" "wia" "ciso"] ["gc" "gamecube" "ngc" "nintendo gamecube"] 0.71 ["dolphin"];
    "wii" "Wii" "Nintendo" 2006 "#7cc6e6" 19 "Nintendo Wii" "Nintendo - Wii" "Wii" ["wbfs"] ["iso" "gcz" "rvz" "wia" "wad"] ["wii" "nintendo wii"] 0.71 ["dolphin"];
    "wiiu" "Wii U" "Nintendo" 2012 "#3fa7c9" 20 "Nintendo Wii U" "Nintendo - Wii U" "Wii U" ["wua" "wux" "wud"] ["rpx"] ["wiiu" "wii u" "nintendo wii u"] 0.71 [];
    "switch" "Nintendo Switch" "Nintendo" 2017 "#ea4b4b" 0 "Nintendo Switch" "Nintendo - Nintendo Switch" "Nintendo Switch" ["nsp" "xci"] [] ["switch" "nintendo switch" "nsw"] 0.62 [];
    "ps1" "PlayStation" "Sony" 1994 "#7d8fb3" 12 "Sony Playstation" "Sony - PlayStation" "PlayStation (console)" [] ["cue" "chd" "pbp" "m3u" "bin" "img" "iso" "ecm"] ["ps1" "psx" "playstation" "playstation 1" "sony playstation"] 1.0 ["swanstation" "mednafen_psx_hw" "pcsx_rearmed"];
    "ps2" "PlayStation 2" "Sony" 2000 "#3f5fd0" 21 "Sony Playstation 2" "Sony - PlayStation 2" "PlayStation 2" [] ["iso" "chd" "cso" "zso" "bin"] ["ps2" "playstation 2" "playstation2" "sony playstation 2"] 0.71 ["pcsx2"];
    "ps3" "PlayStation 3" "Sony" 2006 "#5c6474" 82 "Sony Playstation 3" "Sony - PlayStation 3" "PlayStation 3" [] ["iso"] ["ps3" "playstation 3" "sony playstation 3"] 0.86 [];
    "ps4" "PlayStation 4" "Sony" 2013 "#2f6fd6" 0 "Sony Playstation 4" "" "PlayStation 4" [] ["elf"] ["ps4" "playstation 4"] 0.79 [];
    "psp" "PSP" "Sony" 2004 "#5f7896" 41 "Sony PSP" "Sony - PlayStation Portable" "PlayStation Portable" [] ["iso" "cso" "pbp" "chd"] ["psp" "playstation portable" "sony psp"] 0.58 ["ppsspp"];
    "vita" "PS Vita" "Sony" 2011 "#4c80c8" 0 "Sony Playstation Vita" "Sony - PlayStation Vita" "PlayStation Vita" ["vpk"] ["zip"] ["vita" "psvita" "ps vita"] 0.78 [];
    "xbox" "Xbox" "Microsoft" 2001 "#7fc241" 22 "Microsoft Xbox" "Microsoft - Xbox" "Xbox (console)" ["xiso"] ["iso"] ["xbox" "microsoft xbox" "original xbox"] 0.71 [];
    "x360" "Xbox 360" "Microsoft" 2005 "#9ad04b" 0 "Microsoft Xbox 360" "Microsoft - Xbox 360" "Xbox 360" ["xex"] ["iso" "zar"] ["xbox360" "xbox 360" "x360" "microsoft xbox 360"] 0.71 [];
    "md" "Genesis / Mega Drive" "Sega" 1988 "#4a5568" 1 "Sega Genesis" "Sega - Mega Drive - Genesis" "Sega Genesis" ["smd"] ["md" "gen" "bin" "zip" "7z"] ["genesis" "mega drive" "megadrive" "sega genesis" "md"] 0.71 ["genesis_plus_gx" "picodrive"];
    "sms" "Master System" "Sega" 1985 "#d0483f" 11 "Sega Master System" "Sega - Master System - Mark III" "Master System" ["sms"] ["zip" "7z"] ["sms" "mastersystem" "master system"] 0.71 ["genesis_plus_gx" "gearsystem"];
    "gg" "Game Gear" "Sega" 1990 "#4e8ad6" 15 "Sega Game Gear" "Sega - Game Gear" "Game Gear" ["gg"] ["zip" "7z"] ["gg" "game gear" "gamegear"] 0.72 ["genesis_plus_gx" "gearsystem"];
    "32x" "Sega 32X" "Sega" 1994 "#c2a13a" 10 "Sega 32X" "Sega - 32X" "32X" ["32x"] ["zip"] ["32x" "sega32x" "sega 32x"] 0.71 ["picodrive"];
    "scd" "Sega CD" "Sega" 1991 "#6c7fa8" 9 "Sega CD" "Sega - Mega-CD - Sega CD" "Sega CD" [] ["cue" "chd" "iso" "bin"] ["segacd" "sega cd" "mega cd" "megacd"] 0.6 ["genesis_plus_gx" "picodrive"];
    "saturn" "Saturn" "Sega" 1994 "#7c8894" 39 "Sega Saturn" "Sega - Saturn" "Sega Saturn" [] ["cue" "chd" "iso" "bin"] ["saturn" "sega saturn"] 0.6 ["mednafen_saturn" "yabasanshiro" "kronos"];
    "dc" "Dreamcast" "Sega" 1998 "#e88b3e" 40 "Sega Dreamcast" "Sega - Dreamcast" "Dreamcast" ["gdi"] ["cdi" "chd" "cue"] ["dreamcast" "dc" "sega dreamcast"] 1.0 ["flycast"];
    "arcade" "Arcade" "Many" 1971 "#e2b23c" 27 "Arcade" "MAME" "Arcade game" [] ["zip" "7z"] ["arcade" "mame" "fbneo" "fba" "neogeo" "cps1" "cps2" "cps3"] 0.75 ["fbneo" "mame" "mame2003_plus"];
    "pce" "TurboGrafx-16" "NEC" 1987 "#e07c3a" 8 "NEC TurboGrafx-16" "NEC - PC Engine - TurboGrafx 16" "TurboGrafx-16" ["pce"] ["zip" "cue" "chd"] ["pce" "pcengine" "pc engine" "tg16" "turbografx16" "turbografx-16"] 1.0 ["mednafen_pce_fast" "mednafen_pce"];
    "ngp" "Neo Geo Pocket" "SNK" 1998 "#4f9bb5" 14 "SNK Neo Geo Pocket Color" "SNK - Neo Geo Pocket Color" "Neo Geo Pocket Color" ["ngp" "ngc"] ["zip"] ["ngp" "ngpc" "neo geo pocket"] 0.8 ["mednafen_ngp"];
    "ws" "WonderSwan" "Bandai" 1999 "#8f7ad0" 53 "WonderSwan Color" "Bandai - WonderSwan Color" "WonderSwan" ["wsc"] ["ws" "zip"] ["wonderswan" "ws" "wsc"] 0.9 ["mednafen_wswan"];
    "a2600" "Atari 2600" "Atari" 1977 "#b0703c" 25 "Atari 2600" "Atari - 2600" "Atari 2600" ["a26"] ["bin" "zip"] ["atari2600" "atari 2600" "a2600"] 0.71 ["stella"];
    "a7800" "Atari 7800" "Atari" 1986 "#a5554d" 51 "Atari 7800" "Atari - 7800" "Atari 7800" ["a78"] ["bin" "zip"] ["atari7800" "atari 7800" "a7800"] 0.71 ["prosystem"];
    "lynx" "Atari Lynx" "Atari" 1989 "#c98d3a" 13 "Atari Lynx" "Atari - Lynx" "Atari Lynx" ["lnx"] ["zip"] ["lynx" "atari lynx"] 0.78 ["handy" "mednafen_lynx"];
    "jaguar" "Atari Jaguar" "Atari" 1993 "#b83c3c" 17 "Atari Jaguar" "Atari - Jaguar" "Atari Jaguar" ["j64"] ["jag" "zip"] ["jaguar" "atari jaguar"] 0.78 ["virtualjaguar"];
    "3do" "3DO" "Panasonic" 1993 "#a89a5c" 43 "3DO Interactive Multiplayer" "The 3DO Company - 3DO" "3DO" [] ["iso" "cue" "chd"] ["3do"] 0.6 ["opera"];
}
pub fn system(id: &str) -> Option<&'static System> {
    SYSTEMS.iter().find(|s| s.id == id)
}

pub struct Emu {
    pub name: &'static str,
    /// The start of its program's file name, lowercase.
    pub exe: &'static [&'static str],
    /// {rom} is the game, {core} a RetroArch core, {dir} the game's folder, {stem} its bare name.
    pub args: &'static str,
    pub plays: &'static [&'static str],
}
pub const EMUS: &[Emu] = &[
    Emu { name: "DuckStation", exe: &["duckstation"], args: "-batch -fullscreen -- \"{rom}\"", plays: &["ps1"] },
    Emu { name: "PCSX2", exe: &["pcsx2"], args: "-batch -fullscreen -- \"{rom}\"", plays: &["ps2"] },
    Emu { name: "RPCS3", exe: &["rpcs3"], args: "--no-gui --fullscreen \"{rom}\"", plays: &["ps3"] },
    Emu { name: "shadPS4", exe: &["shadps4"], args: "\"{rom}\"", plays: &["ps4"] },
    Emu { name: "PPSSPP", exe: &["ppsspp"], args: "--fullscreen \"{rom}\"", plays: &["psp"] },
    Emu { name: "Vita3K", exe: &["vita3k"], args: "-F \"{rom}\"", plays: &["vita"] },
    Emu { name: "Dolphin", exe: &["dolphin"], args: "-b -e \"{rom}\"", plays: &["gc", "wii"] },
    Emu { name: "Cemu", exe: &["cemu"], args: "-f -g \"{rom}\"", plays: &["wiiu"] },
    Emu { name: "Ryujinx", exe: &["ryujinx"], args: "--fullscreen \"{rom}\"", plays: &["switch"] },
    Emu { name: "Azahar", exe: &["azahar", "citra-qt", "lime3ds"], args: "-f \"{rom}\"", plays: &["3ds"] },
    Emu { name: "melonDS", exe: &["melonds"], args: "-f \"{rom}\"", plays: &["nds"] },
    Emu { name: "mGBA", exe: &["mgba"], args: "-f \"{rom}\"", plays: &["gba", "gbc", "gb"] },
    Emu { name: "Snes9x", exe: &["snes9x"], args: "-fullscreen \"{rom}\"", plays: &["snes"] },
    Emu { name: "Mesen", exe: &["mesen"], args: "--fullscreen \"{rom}\"", plays: &["nes", "fds", "snes", "gb", "gbc", "pce", "sms", "gg"] },
    Emu { name: "Project64", exe: &["project64"], args: "\"{rom}\"", plays: &["n64"] },
    Emu { name: "RMG", exe: &["rmg"], args: "-f -n \"{rom}\"", plays: &["n64"] },
    Emu { name: "Flycast", exe: &["flycast"], args: "\"{rom}\"", plays: &["dc"] },
    Emu { name: "Redream", exe: &["redream"], args: "\"{rom}\"", plays: &["dc"] },
    Emu { name: "xemu", exe: &["xemu"], args: "-full-screen -dvd_path \"{rom}\"", plays: &["xbox"] },
    Emu { name: "Xenia", exe: &["xenia"], args: "--fullscreen=true \"{rom}\"", plays: &["x360"] },
    Emu { name: "MAME", exe: &["mame"], args: "-rompath \"{dir}\" {stem}", plays: &["arcade"] },
    Emu { name: "Stella", exe: &["stella"], args: "-fullscreen 1 \"{rom}\"", plays: &["a2600"] },
    Emu { name: "ares", exe: &["ares"], args: "--fullscreen \"{rom}\"", plays: &["n64", "md", "sms", "gg", "32x", "scd", "snes", "nes", "pce", "ngp", "ws"] },
    Emu { name: "RetroArch", exe: &["retroarch"], args: "-f -L \"{core}\" \"{rom}\"", plays: &[] },
];
/// Which emulator a program is, going by its file name.
pub fn emu(exe: &str) -> Option<&'static Emu> {
    let f = exe.rsplit(['\\', '/']).next().unwrap_or(exe).to_lowercase();
    let f = f.strip_suffix(".exe")?;
    // Helpers that sit beside the real thing.
    if ["update", "unins", "setup", "install", "crash", "helper", "debug", "nogui", "tool", "regtest", "cli"].iter().any(|w| f.contains(w)) {
        return None;
    }
    // "ares" and "mame" are short enough to be the start of something else.
    EMUS.iter().find(|e| e.exe.iter().any(|x| f == *x || (f.starts_with(x) && (x.len() > 4 || !f[x.len()..].starts_with(|c: char| c.is_alphabetic())))))
}
