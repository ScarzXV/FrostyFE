# FrostyFE

A customizable front end for Windows: a frosted home screen, top bar and dock on every monitor.

**[Download the beta](https://github.com/ScarzXV/FrostyFE/releases)** and run `FrostyFE-Setup.exe`.
For 64-bit Windows 10 and 11.

## Using it

- **Desktop:** starts empty. Right-click > Create folder, and pick a name, size and color.
- **Add things:** right-click the desktop or inside a folder > Add > Apps, File or Folder.
  Tiles are links: removing one never touches the app or file.
- **Move things:** drag tiles around the grid and across monitors. Dropping one on another trades
  places; dropping on a folder puts it inside. Inside a folder, drag to reorder.
- **Right-click a tile** to rename it, or change its picture, color or size. Pictures can fill the
  button, sit on it, or drop the button altogether ("Picture only").
- **Widgets:** right-click the desktop > Add a widget. Notes, to-do list, calculator, timer, clock,
  PC stats, now playing and keep playing. Click one to edit it, right-click it for its choices.
- **Right-click empty desktop** also has icon size, theme color, names and one-click open.
- **Files:** your Frosty folders, plus your real ones in the sidebar. Rename, delete and new folder
  on real files there change the real thing. Backspace goes up, F2 renames.
- **Bar:** rest the mouse on the very top of the screen. It leaves when the mouse does, and
  while it's away apps have the whole screen. It never comes out over a fullscreen game.
- **Dock:** push the mouse to the very bottom of the screen. It hides again when you leave.
- Both can live on any side of the screen: Settings > Bar and dock.
- **Apps:** tap the Windows key. Only what you add is on it. Start typing to glide over to Search.
- **Games:** Frosty Launcher. Every store and console is a slanted card; open one for its games. The dice pick a game for you, and it can play your own music. Settings > Games changes how the cards look. Add folders
  or single games inside, and right-click anything for its options. Settings > Games has artwork
  and RetroAchievements.
- **Controllers** work on every page. The PS or Xbox button opens the launcher.
- **Mixer:** right-click the volume on the bar, or open the quick panel. Every app has a slider, and
  an EQ of its own behind the EQ button. Drag the points; double-click one to zero it, scroll to make
  it wider or narrower, hold Shift to go slowly.
- **Stream Deck:** Settings > Stream Deck. Frosty's keys live in Elgato's own app.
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

`FrostyFE-Setup.exe` adds Microsoft WebView2 if the PC doesn't have it, and needs no administrator
password. Windows may say it "protected your PC", because the installer isn't signed. Choose
**More info > Run anyway**.

Frosty looks for a new version every few hours (not during games) and shows a dot on the snowflake
when there is one. Nothing is downloaded until you choose **Update and restart Frosty** in the
snowflake menu: Frosty closes, a small window shows the update going in, and Frosty opens again. If
it fails, the old version comes back, and `logs\update.log` says why. To stop it looking, set
`auto_update` to `false` in `config.json`.

### What Frosty does on your PC, and why

- Listens for the Windows key, to open its Start instead. Other keys are passed on, never stored or sent.
- Reads the colors around its own menus from the screen, to draw the frosted glass. They're never saved.
- Runs a small second copy of itself that brings the taskbar back if Frosty ever crashes.
- Goes online by itself only to look for updates here on GitHub.
- If you allow it, looks through your drives and launchers for games. The list stays on your PC.
- If you allow it, gets game artwork and details from Steam, LaunchBox, libretro and Wikipedia, by the
  games' names. RetroAchievements and SteamGridDB are only used once you add your own key. Keys are
  kept in `%APPDATA%\FrostyFE\games\library.json`.

- While an app's EQ is on, Frosty turns that app's own volume almost off and plays its sound itself.
  The real volume is written to `%APPDATA%\FrostyFE\volumes.json` first and put back when the EQ goes
  off, when Frosty closes, and by the small second copy if Frosty crashes. Sound is never recorded.
- If you turn on Stream Deck, its plugin talks to Frosty over two local pipes only your account can open.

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
- `bar`: `auto_hide` (`false` keeps it out, with a strip reserved), `show_ms`, `hide_ms`, `edge` (`top`, `bottom`, `left` or `right`), `height`, and the boxes in `left`, `center`, `right`
  (`menu`, `search`, `vitals`, `title`, `clock`, `tray`)
- `dock`: `edge`, `icon_size`, `auto_hide`, `hide_ms`, `magnify`
- `desktop`: `show`, `icon_size`, `fit` (`fill`, `inset` or `bare`), `labels`, `one_click`
- `accent`: your own highlight color, such as `"#b08cff"`, over the theme's
- `home_clock`, `clock_date`: the big desktop clock, and the date in the bar (both off)
- `win_key`: set to `false` to keep the Windows Start menu on the Windows key (applies right
  away)
- `tray_icons`: set to `false` to leave app tray icons to Windows
- `search_folders`: extra folders to search. Your user folders and other drives are included.

`themes\frosty-dark.json` is the look. Copy it under a new name, then set `theme` in
`config.json` to that name. Anything you leave out comes from the default.

`motion` in the theme is animation speed. `0` turns animation off. Windows' own animation
switch is not used.

Your tiles are in `desktop.json`, and pictures you choose are copied to `icons`.

Pins come from the Windows taskbar.

## Building it yourself

    cargo run --release

Needs Rust and WebView2. To release a version: change it in `Cargo.toml` and `tauri.conf.json`, push,
then on GitHub choose **Actions > Release > Run workflow**. It builds the installer and publishes it.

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
- `src/audio/` the mixer: `mod.rs` apps, volumes and devices, `tap.rs` one app's sound in and out, `dsp.rs` the EQ
- `src/deck.rs` the link to the Stream Deck plugin, `deck/` the plugin (`deck/pack.py` packs it)
- `src/ending.rs` why Frosty closed last time
- `src/update.rs` updates
- `ui/widgets.js` the desktop widgets
- `ui/mixer.js` the mixer, the EQ and Stream Deck choices
- `ui/sound.js` the interface sounds, played live from a few notes
- `ui/settings.js` the Settings page and the intro
- `ui/preview.js` the live test desktop on the Settings page
- `src/options.rs` checks and applies every setting
- `installer/` the installer, `.github/workflows/release.yml` what builds it
- `src/config.rs` settings and themes
- `ui/` everything you see, one file per part
