# FrostyFE

A customizable front end for Windows: a frosted home screen, top bar and dock on every monitor.

## Run

    cargo run --release

Needs Rust (MSVC toolchain) and Microsoft Edge WebView2, which Windows 11 already has.

## Using it

- **Desktop:** starts empty. Right-click > Create folder, and pick a name, size and color.
- **Add things:** right-click the desktop or inside a folder > Add > Apps, File or Folder.
  Tiles are links: removing one never touches the app or file.
- **Move things:** drag tiles around the grid and across monitors. Dropping one on another trades
  places; dropping on a folder puts it inside. Inside a folder, drag to reorder.
- **Right-click a tile** to rename it, or change its picture, color or size.
- **Right-click empty desktop** also has icon size, theme color, names and one-click open.
- **Files:** your Frosty folders, plus your real ones in the sidebar. Rename, delete and new folder
  on real files there change the real thing. Backspace goes up, F2 renames.
- **Top bar:** rest the mouse on the very top of the screen. It leaves when the mouse does, and
  while it's away apps have the whole screen. It never comes out over a fullscreen game.
- **Dock:** push the mouse to the very bottom of the screen. It hides again when you leave.
- **Start:** tap the Windows key. Start typing to glide over to Search.
- **Tasks:** click the CPU / memory / graphics numbers in the top bar.
- **Clean up** (in Tasks): closes your apps but keeps Discord, games, Wallpaper Engine and Frosty.
  You see the list first and can untick anything; it remembers. Apps are asked to close, never
  forced, so unsaved work can still stop them. Background programs are off unless you tick them.
- **Between pages:** Ctrl+Tab. Esc closes.
- **Dock menu** (top right): Wi-Fi, Bluetooth, volume, media, and your app tray icons.

## Getting the normal taskbar back

- Frosty menu > Close Frosty
- Ctrl+Alt+Shift+F closes it from anywhere, even if it's stuck
- If it crashes, a small helper process restores the taskbar and desktop icons
- Last resort: `FrostyFE.exe --restore`

## Games and speed

- A fullscreen game on any monitor pauses every Frosty animation. The bar and dock on your other
  monitors still work, they just don't move. Usage numbers refresh every 5 seconds.
- While you're playing it, Frosty stops measuring and all but stops checking.
- Drawing is done by the graphics card. The log names the one in use.

## Installing and updating

Run `FrostyFE-Setup.exe`. It adds Microsoft WebView2 if the PC doesn't have it, and needs no
administrator password. Nothing else is needed: Frosty comes ready built.

**Check for updates** is in the snowflake menu. If there's a newer version, Frosty downloads it,
closes, installs it and opens again. If that fails, the old version comes back, and
`logs\update.log` says why.

While the repo is private, Frosty asks once for a GitHub key: a fine-grained token that can only
read this one repo (**Contents: Read-only**). It's kept in Windows Credential Manager, not in any
file. Keys run out after at most a year, and Frosty asks for a new one then.

To release a version: change it in `Cargo.toml` and `tauri.conf.json`, push, then on
GitHub choose **Actions > Release > Run workflow**. It builds the installer and publishes it.

## When something's wrong

Everything Frosty does is noted in `app\logs\frosty.log`, with the last five sessions kept.
Press **Ctrl+Alt+Shift+L** while the problem is on screen to mark the spot and write down which
windows are where. The log has program names and events only: no window titles, nothing you
type or search for.

## Customizing

Both files are in `%APPDATA%\FrostyFE` and reload as soon as you save.

`config.json` is the layout:

- `wallpaper`: `auto` shows Wallpaper Engine when it's running, `always` shows whatever
  wallpaper you have, `never` uses the theme's own background
- `bar`: `auto_hide` (`false` keeps it out, with a strip reserved), `show_ms`, `hide_ms`, `edge`, `height`, and the boxes in `left`, `center`, `right`
  (`menu`, `search`, `vitals`, `title`, `clock`, `tray`)
- `dock`: `edge`, `icon_size`, `auto_hide`, `hide_ms`, `magnify`
- `desktop`: `show`, `icon_size`, `labels`, `one_click`
- `accent`: your own highlight color, such as `"#b08cff"`, over the theme's
- `home_clock`, `clock_date`: the big desktop clock, and the date in the bar (both off)
- `win_key`: set to `false` to keep the Windows Start menu on the Windows key (applies right
  away)
- `tray_icons`: set to `false` to leave app tray icons to Windows (needs a restart of Frosty)
- `search_folders`: extra folders to search. Your user folders and other drives are included.

`themes\frosty-dark.json` is the look. Copy it under a new name, then set `theme` in
`config.json` to that name. Anything you leave out comes from the default.

`motion` in the theme is animation speed. `0` turns animation off. Windows' own animation
switch is not used.

Your tiles are in `desktop.json`, and pictures you choose are copied to `icons`.

Pins come from the Windows taskbar.

## Code map

- `src/engine.rs` main loop, window events, Windows key
- `src/layout.rs` the windows on each monitor
- `src/screens.rs` dock gesture, frosted backing for the bar
- `src/stage.rs` Start / Search / Tasks layer and pop-outs
- `src/search.rs` app list, file names, settings
- `src/vitals.rs` usage numbers, media, radios, processes
- `src/cleanup.rs` what Clean up closes and keeps
- `src/tray.rs` app tray icons
- `src/apps.rs` pins, open windows, icons
- `src/taskbar.rs` hiding and restoring the Windows taskbar
- `src/desktop.rs` tiles, the grid, Files, and every change to real files
- `src/log.rs` the event log
- `src/update.rs` Check for updates
- `installer/` the installer, `.github/workflows/release.yml` what builds it
- `src/config.rs` settings and themes
- `ui/` everything you see, one file per part
