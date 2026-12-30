"use strict";
// The Settings page, and the short intro shown the first time Frosty starts.
const HEAR = [["hover", "Hover"], ["tap", "Click"], ["open", "Open"], ["slide", "Slide"], ["drop", "Drop"], ["done", "Finished"]];
// ---------- controls ----------
const put = (name, value, keep = true) => invoke("set_option", { name, value, keep }).then(() => pvFocus(name, value)).catch(e => { note("setting " + name + ": " + e); sound("no"); });
const words = (text, hint) => el("span", "words", el("em", "", text), hint && el("small", "", hint));
const part = (title, ...kids) => el("section", "part", title && el("h3", "", title), ...kids);
/** A line with its name on the left and whatever changes it on the right. */
const line = (text, hint, control) => el("div", "set", words(text, hint), control);
function sw(text, hint, on, set) {
  const b = button("row flip set", text, () => { on = !on; b.setAttribute("aria-pressed", on); set(on); }, words(text, hint), el("i", "knob"));
  b.setAttribute("aria-pressed", on);
  return b;
}
/** Shows the change while it moves, saves when it's let go. */
function slide(text, hint, name, now, [min, max, step], show = v => v) {
  const r = label(el("input"), text), out = el("output"), send = eased((v, keep) => put(name, v, !!keep));
  r.type = "range"; r.min = min; r.max = max; r.step = step; r.value = now;
  const paint = () => { out.textContent = show(+r.value); r.style.setProperty("--v", (r.value - min) / (max - min)); };
  r.oninput = () => { paint(); send(+r.value, false); };
  r.onchange = () => send(+r.value, true);
  paint();
  return line(text, hint, el("div", "vol", r, out));
}
const pickOne = (text, hint, options, now, set) => line(text, hint, choice(options, now, set));
/** A round swatch that opens a color picker. */
function swatch(name, now, set) {
  const i = label(el("input", "swatch"), name), send = eased(set);
  i.type = "color"; i.value = now;
  i.oninput = () => send(i.value, false);
  i.onchange = () => send(i.value, true);
  return i;
}
const colorLine = (text, hint, name, now) => line(text, hint, swatch(text, now, (v, keep) => put(name, v, !!keep)));
const later = (...list) => el("div", "later", el("h3", "", "On the way"), el("div", "tags", ...list.map(t => el("span", "", t))));
/** Puts a tab back to how it came. Asks once more first. */
function resetTab(id, text = "Reset this tab") {
  const b = button("chip reset", text, async () => {
    if (!b.classList.contains("sure")) {
      b.classList.add("sure"); b.lastChild.textContent = "Reset it all?";
      return setTimeout(() => { b.classList.remove("sure"); b.lastChild.textContent = text; }, 3000);
    }
    await invoke("reset_options", { tab: id }).catch(e => note("reset: " + e));
    sound("done");
    setTimeout(() => settingsTab(id), 60); // after the new settings have arrived
  }, svg("undo"), el("span", "", text));
  return b;
}
const pct = v => Math.round(v * 100) + "%", px = v => v + " px", secs2 = v => (v / 1000).toFixed(2) + " s";
const fadeOf = c => +(/,\s*([\d.]+)\s*\)\s*$/.exec(c)?.[1] ?? 0);
const hexOf = c => c.startsWith("#") ? c.slice(0, 7) : "#" + (c.match(/[\d.]+/g) || [0, 0, 0]).slice(0, 3).map(n => Math.round(n).toString(16).padStart(2, "0")).join("");
const EDGES = [["top", "Top"], ["bottom", "Bottom"], ["left", "Left"], ["right", "Right"]];

// ---------- tabs ----------
const FONTS = ["Segoe UI Variable Display", "Bahnschrift", "Calibri", "Candara", "Corbel", "Trebuchet MS", "Georgia", "Consolas"];
function fontPart() {
  const now = /^'([^']+)'/.exec(theme.font)?.[1], own = label(el("input", "typed"), "Any other font");
  const list = el("div", "tags fonts");
  const use = async f => { await put("theme.font", f); mark(f); };
  const mark = f => { for (const b of list.children) b.setAttribute("aria-pressed", b.font === f); own.value = FONTS.includes(f) ? "" : f; };
  for (const f of FONTS) {
    const b = button("chip", "Font " + f, () => use(f), f === FONTS[0] ? "Windows" : f);
    b.font = f; b.style.fontFamily = `'${f}'`;
    list.append(b);
  }
  own.type = "text"; own.placeholder = "Or type any font you have"; own.maxLength = 60; own.spellcheck = false;
  own.onchange = () => own.value.trim() && use(own.value.trim());
  mark(now || FONTS[0]);
  return part("Font", list, own);
}
function lookTab() {
  const g = theme.glass, p = theme.panel;
  return [
    part("Accent color", colors(cfg.accent, (c, keep) => put("accent", c, !!keep))),
    part("Text",
      colorLine("Main text", "", "theme.text", hexOf(theme.text)),
      colorLine("Quiet text", "Hints and labels", "theme.text_dim", hexOf(theme.text_dim)),
      colorLine("Warm color", "Warnings and busy numbers", "theme.warm", hexOf(theme.warm))),
    fontPart(),
    part("Glass",
      slide("Glass brightness", "Buttons, bars and pages", "theme.glass", fadeOf(g.tint), [0, .4, .01], pct),
      slide("Edge light", "The glow along the top of bars, menus and tiles", "theme.edge", fadeOf(g.edge), [0, 1, .01], pct),
      slide("Menu frost", "From clear glass to fully frosted", "theme.blur", Math.min(26, g.blur), [0, 26, 1], v => pct(v / 26)),
      slide("Menu color", "How much wallpaper color comes through", "theme.saturation", g.saturation, [0, 300, 5], v => v + "%"),
      slide("Menu darkness", "", "theme.panel_tint", fadeOf(p.tint), [0, .95, .01], pct),
      slide("Page dimming", "Behind Start, Files and this page", "theme.stage_dim", theme.stage_dim, [0, .9, .01], pct)),
    part("Shape",
      slide("Bar corners", "", "theme.radius", g.radius, [0, 20, 1], px),
      slide("Menu corners", "Pages follow along", "theme.panel_radius", p.radius, [0, 44, 1], px),
      slide("Menu shadow", "", "theme.shadow", fadeOf(p.shadow), [0, 1, .01], pct)),
    part("Motion", pickOne("Animation speed", "Everything that moves follows it", [[0, "Off"], [.6, "Calm"], [1, "Normal"], [1.6, "Quick"]], theme.motion, v => put("theme.motion", v))),
    later("Light and dark", "Color from your wallpaper", "Save and share themes"), resetTab("look"),
  ];
}

const PARTS = { menu: "Snowflake", search: "Search", title: "Window title", vitals: "Stats and music", clock: "Clock", tray: "Quick panel" };
/** Drag the bar's pieces between left, middle, right and off. Arrow keys work too. */
function partsEditor() {
  const tall = isSide(cfg.bar.edge), zones = [["left", tall ? "Top" : "Left"], ["center", "Middle"], ["right", tall ? "Bottom" : "Right"], ["off", "Not shown"]], box = el("div", "zones");
  const used = [...cfg.bar.left, ...cfg.bar.center, ...cfg.bar.right];
  const at = { left: cfg.bar.left, center: cfg.bar.center, right: cfg.bar.right, off: Object.keys(PARTS).filter(k => !used.includes(k)) };
  const spots = {};
  const save = () => {
    const read = k => [...spots[k].children].map(c => c.piece);
    return put("bar.parts", { left: read("left"), center: read("center"), right: read("right") });
  };
  const chip = k => {
    const c = button("chip piece", PARTS[k], () => {}, PARTS[k]);
    c.piece = k; c.dataset.quiet = "";
    const home = () => { c.style.transform = ""; c.classList.remove("held"); };
    const place = (zone, before) => {
      if (zone === spots.off && k === "menu") { sound("no"); c.classList.add("nope"); return setTimeout(() => c.classList.remove("nope"), 450); }
      zone.insertBefore(c, before);
      sound("drop");
      save();
    };
    c.onpointerdown = e => {
      if (e.button) return;
      const x = e.clientX, y = e.clientY;
      let moved = false;
      c.setPointerCapture(e.pointerId);
      c.onpointermove = m => {
        if (!moved && Math.hypot(m.clientX - x, m.clientY - y) < 5) return;
        if (!moved) { moved = true; c.classList.add("held"); sound("lift"); }
        c.style.transform = `translate(${m.clientX - x}px, ${m.clientY - y}px) scale(1.05)`;
        const over = zoneAt(m);
        for (const z of Object.values(spots)) z.parentNode.classList.toggle("over", z === over);
      };
      c.onpointerup = c.onpointercancel = u => {
        c.onpointermove = c.onpointerup = c.onpointercancel = null;
        for (const z of Object.values(spots)) z.parentNode.classList.remove("over");
        const zone = moved && u.type === "pointerup" && zoneAt(u);
        home();
        if (!zone) return;
        place(zone, [...zone.children].find(o => { if (o === c) return false; const r = o.getBoundingClientRect(); return u.clientY < r.bottom && (u.clientY < r.top || u.clientX < r.left + r.width / 2); }) || null);
      };
    };
    c.onkeydown = e => {
      const dx = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
      if (!dx) return;
      e.stopPropagation(); e.preventDefault();
      const next = dx < 0 ? c.previousSibling : c.nextSibling, order = Object.values(spots), z = order[order.indexOf(c.parentNode) + dx];
      if (next) place(c.parentNode, dx < 0 ? next : next.nextSibling); else if (z) place(z, dx < 0 ? null : z.firstChild);
      c.focus();
    };
    return c;
  };
  const zoneAt = e => Object.values(spots).find(z => { const r = z.parentNode.getBoundingClientRect(); return e.clientX > r.left && e.clientX < r.right && e.clientY > r.top && e.clientY < r.bottom; });
  for (const [k, name] of zones) {
    spots[k] = el("div", "spot", ...at[k].filter(m => PARTS[m]).map(chip));
    box.append(el("div", "zone2", el("small", "", name), spots[k]));
  }
  return box;
}
function barsTab() {
  const b = cfg.bar, d = cfg.dock;
  return [
    part("What's on the bar", el("p", "hint", "Drag these where you want them."), partsEditor()),
    part("Bar",
      pickOne("Side of the screen", "", EDGES, b.edge, async v => { await put("bar.edge", v); settingsTab(); }),
      sw("Hide until needed", "Off keeps it on screen, above your apps", b.auto_hide, v => put("bar.auto_hide", v)),
      slide("Size", "The bar and everything on it", "bar.height", b.height, [48, 110, 1], px),
      slide("Space between boxes", "", "theme.gap", theme.gap, [0, 30, 1], px),
      slide("Space at the ends", "", "theme.margin", theme.margin, [0, 60, 1], px),
      slide("Appears after", "How long the mouse rests on the edge", "bar.show_ms", b.show_ms, [0, 1000, 10], secs2),
      slide("Leaves after", "", "bar.hide_ms", b.hide_ms, [50, 3000, 50], secs2)),
    part("Dock",
      pickOne("Side of the screen", "", EDGES, d.edge, v => put("dock.edge", v)),
      sw("Hide until needed", "", d.auto_hide, v => put("dock.auto_hide", v)),
      slide("Icon size", "", "dock.icon_size", d.icon_size, [24, 110, 2], px),
      slide("Growth", "How much icons swell under the mouse", "dock.magnify", d.magnify, [1, 2, .05], pct),
      slide("Leaves after", "", "dock.hide_ms", d.hide_ms, [50, 3000, 50], secs2)),
    later("Icon spacing", "Floating motion", "Your own app icons", "A setup for each monitor"), resetTab("bars"),
  ];
}

function deskTab() {
  const d = cfg.desktop;
  return [
    part("Tiles",
      sw("Show tiles", "", d.show, v => put("tiles", v)),
      slide("Icon size", "Medium icons. Small is half of it, Large a bit over double", "icon_size", d.icon_size, ICON_RANGE, px),
      pickOne("Pictures", "How they sit on their button", FITS, d.fit || "fill", v => put("fit", v)),
      line("Match every icon", "Clears sizes and pictures you set on single icons", button("chip", "Match every icon", e => { invoke("tile_match"); sound("done"); }, "Match all")),
      sw("Names", "", d.labels, v => put("labels", v)),
      sw("Open with one click", "Instead of two", d.one_click, v => put("one_click", v)),
      line("Tidy up", "Line everything up again", button("chip", "Tidy up", () => { invoke("tidy"); sound("done"); }, "Tidy up"))),
    part("Widgets", el("p", "hint", "Click one to put it on your main screen. You can also right-click the desktop."),
      el("div", "tags", ...Object.entries(WIDGETS).map(([k, w]) => button("chip", "Add " + w.name, () => { invoke("widget_add", { kind: k }); sound("make"); }, svg(w.icon), w.name)))),
    part("On the desktop", sw("Big clock and date", "In the middle of every screen", cfg.home_clock, v => put("home_clock", v))),
    later("Tile shapes", "More widgets"), resetTab("desk"),
  ];
}

const GLOWS = [["Frosty", ["#4c74c4", "#684a9e", "#3a92a0", "#a85c76"]], ["Aurora", ["#2fae8f", "#3c6fd0", "#7ad08a", "#6b4fc0"]], ["Sunset", ["#d0694a", "#a5427c", "#e0a050", "#5b3f96"]],
  ["Ocean", ["#1f6fb5", "#1c8f9c", "#2a4f9e", "#53b4c9"]], ["Rose", ["#c04f86", "#7f4fb5", "#d98aa8", "#a04060"]], ["Mono", ["#6a7488", "#4c5466", "#7f889a", "#5a6274"]]];
function wallTab() {
  const b = theme.background, glows = el("div", "tags"), dots = el("div", "swatches");
  const send = (list, keep) => put("theme.background.glows", list, keep);
  const drawDots = list => dots.replaceChildren(...list.map((c, i) => swatch("Glow " + (i + 1), c, (v, keep) => { list[i] = v; return send(list, !!keep); })));
  drawDots(b.blobs.slice(0, 4).map(x => hexOf(x.color)));
  for (const [name, list] of GLOWS) {
    const g = el("i", "glow");
    g.style.background = `conic-gradient(${[...list, list[0]].join(", ")})`;
    glows.append(button("chip", name + " colors", () => { send([...list], true); drawDots([...list]); }, g, name));
  }
  const speeds = [1, 2.5, 6], now = !b.animate ? 0 : speeds.reduce((a, v) => Math.abs(v - (b.speed ?? 1)) < Math.abs(a - (b.speed ?? 1)) ? v : a);
  return [
    part("Live wallpaper",
      pickOne("Show the desktop wallpaper", "Auto shows it while Wallpaper Engine is running", [["auto", "Auto"], ["always", "Always"], ["never", "Never"]], cfg.wallpaper, v => put("wallpaper", v)),
      sw("Let it have the mouse", "Clicks and mouse effects on empty desktop", cfg.wallpaper_clicks, v => put("wallpaper_clicks", v))),
    part("Frosty's own background", el("p", "hint", "Seen whenever the desktop wallpaper isn't."), glows,
      line("Glows", "Pick each one yourself", dots),
      colorLine("Backdrop", "", "theme.background.color", hexOf(b.color)),
      pickOne("Movement", "", [[0, "Still"], [1, "Calm"], [2.5, "Flowing"], [6, "Lively"]], now, async v => { await put("theme.background.animate", v > 0); if (v) put("theme.background.speed", v); })),
    later("Dim or blur", "Your own picture for each monitor"), resetTab("wall"),
  ];
}

const ENGINES = [["https://www.google.com/search?q=", "Google"], ["https://duckduckgo.com/?q=", "DuckDuckGo"], ["https://www.bing.com/search?q=", "Bing"], ["https://search.brave.com/search?q=", "Brave"]];
function findTab() {
  const list = el("div", "folders"), own = label(el("input", "typed"), "Another search engine");
  const save = l => put("search_folders", l).then(() => draw(l));
  const draw = l => list.replaceChildren(...l.map(p => el("div", "set", words(p.split("\\").filter(Boolean).pop() || p, p), button("round", "Stop searching " + p, () => save(l.filter(x => x !== p)), svg("x")))),
    button("row", "Add a folder", async () => { const p = await invoke("choose_folder"); if (p && !l.includes(p)) save([...l, p]); }, svg("plus"), el("span", "", "Add a folder")));
  draw(cfg.search_folders);
  const known = ENGINES.some(([u]) => u === cfg.search_url);
  own.type = "text"; own.placeholder = "Or paste a search address that ends where your words go"; own.spellcheck = false; own.maxLength = 299;
  own.value = known ? "" : cfg.search_url;
  const pick = choice(ENGINES, cfg.search_url, v => { own.value = ""; put("search_url", v); });
  own.onchange = () => {
    const v = own.value.trim();
    if (!v) return;
    if (!v.startsWith("https://")) { sound("no"); own.classList.add("nope"); return setTimeout(() => own.classList.remove("nope"), 450); }
    [...pick.children].forEach(x => x.setAttribute("aria-pressed", false));
    put("search_url", v);
  };
  return [part("Search the web with", pick, own), part("Also look in these folders", el("p", "hint", "On top of your own folders and other drives."), list), later("Most-used apps first", "Your own pins")];
}

function generalTab() {
  return [
    part("Clock",
      pickOne("Style", "", [[false, "12 hour"], [true, "24 hour"]], cfg.clock_24h, v => put("clock_24h", v)),
      sw("Seconds", "", cfg.clock_seconds, v => put("clock_seconds", v)),
      sw("Date on the bar", "", cfg.clock_date, v => put("clock_date", v))),
    part("Windows",
      sw("Windows key opens Frosty", "Off gives it back to Windows", cfg.win_key, v => put("win_key", v)),
      sw("App icons in the quick panel", "", cfg.tray_icons, v => put("tray_icons", v))),
    part("Help", button("row set", "Show the intro again", () => showIntro(), words("Show the intro again", "The few gestures Frosty uses"), svg("chev"))),
    later("Start with Windows", "Your own shortcuts", "Hot corners"),
  ];
}
const settingsRow = (text, hint, fn) => button("row set", text, fn, words(text, hint), svg("chev"));
async function gamesTab() {
  const d = await invoke("games_state"), c = cfg.games || {}, again = () => settingsTab("games");
  const user = label(el("input", "typed"), "RetroAchievements name"), key = label(el("input", "typed"), "Web API key"), grid = label(el("input", "typed"), "SteamGridDB key"), say = el("p", "hint");
  for (const [i, t] of [[user, "Your RetroAchievements name"], [key, "Web API key, from your settings page there"], [grid, "Your SteamGridDB API key"]]) { i.type = "text"; i.placeholder = t; i.spellcheck = false; i.autocomplete = "off"; i.maxLength = 200; }
  const link = button("chip go", "Link", async () => {
    say.textContent = "Checking";
    try { await invoke("ra_link", { user: user.value, key: key.value }); sound("done"); again(); } catch (e) { say.textContent = e; sound("no"); }
  }, "Link it");
  const look = cardLook(), tune = async what => { if (await invoke("music_choose", { what })) { MU.lists.clear(); MU.kept.clear(); sound("done"); again(); } };
  const hiddenShelves = d.shelves.filter(s => s.hidden);
  return [
    part("Finding games",
      sw("Look for games on this PC", "Launchers, emulators and their games. Checked again about once a day", d.search === true, v => invoke("games_allow", { what: "search", yes: v })),
      d.search === true && settingsRow("Look again now", `${d.games.length} games so far`, () => { invoke("games_look"); sound("on"); go("games"); }),
      sw("Get artwork and details online", "From Steam, LaunchBox, libretro and Wikipedia", d.art === true, v => invoke("games_allow", { what: "art", yes: v })),
      ...hiddenShelves.map(s => line(s.name, "Hidden", button("chip", "Show " + s.name, async () => { await invoke("shelf_set", { id: s.id, what: "hidden", value: false }); again(); }, "Show it"))),
      d.hidden > 0 && line("Hidden games", `${d.hidden} not shown`, button("chip", "Show hidden games", async () => { await invoke("games_unhide"); again(); }, "Show them all"))),
    part("How the cards look", cardPreview(d),
      slide("Slant", "", "games.slant", look.slant, [0, 18, 1], v => v ? v + "°" : "None"),
      slide("Width", "", "games.width", look.width, [60, 160, 5], v => v + "%"),
      slide("Name size", "", "games.name", look.name, [50, 150, 5], v => v + "%"),
      slide("Space between", "", "games.gap", look.gap, [0, 60, 2]),
      slide("Round corners", "", "games.round", look.round, [0, 70, 2]),
      slide("Chosen card grows", "", "games.grow", look.grow, [0, 30, 1], v => v ? v + "%" : "Off"),
      sw("Cards lean and shine", "Toward the mouse, or the right stick", look.tilt, v => put("games.tilt", v)),
      sw("Pictures drift as you scroll", "", look.drift, v => put("games.drift", v)),
      resetTab("games", "Reset the cards")),
    part("Music",
      sw("Play music in the launcher", "Your own songs. It fades out for games, and while anything else is playing", c.music !== false, v => put("games.music", v)),
      line(d.music ? musicName(d.music) : "No music chosen", d.music ? "For every shelf without its own" : "Pick a song, or a folder to shuffle", el("div", "wbtns", button("chip", "Choose a song", () => tune("song"), "Song"), button("chip", "Choose a folder of music", () => tune("folder"), "Folder"), d.music && button("round", "Stop using it", () => tune("none"), svg("x")))),
      slide("Volume", "", "games.music_volume", c.music_volume ?? 35, [0, 100, 1], v => v + "%"),
      el("p", "hint", "Any shelf can have its own music. It's in the shelf's options.")),
    part("Launcher",
      sw("Come back after a game", "When a game you started there ends", c.come_back !== false, v => put("games.come_back", v))),
    part("RetroAchievements", el("p", "hint", "Achievements for older consoles. Free, and only for games you play in an emulator that supports them."),
      d.ra ? line("Linked as " + d.ra, "Shown on each game and on the Achievements page", button("chip", "Unlink", async () => { await invoke("games_account", { what: "ra_key", value: "" }); await invoke("games_account", { what: "ra_user", value: "" }); again(); }, "Unlink"))
        : el("div", "gform", user, key, el("div", "wbtns", link, button("chip", "Where is my key?", () => invoke("open_link", { url: "https://retroachievements.org/settings" }), svg("link"), "Where's my key?")), say)),
    part("More artwork", el("p", "hint", "SteamGridDB has covers made by fans, and needs your own free key."),
      d.grid ? line("SteamGridDB", "Your key is in use", button("chip", "Remove", async () => { await invoke("games_account", { what: "grid_key", value: "" }); again(); }, "Remove it"))
        : el("div", "gform", grid, el("div", "wbtns", button("chip go", "Use this key", async () => { if (!grid.value.trim()) return sound("no"); try { await invoke("games_account", { what: "grid_key", value: grid.value }); sound("done"); again(); } catch (e) { note("key: " + e); sound("no"); } }, "Use it"), button("chip", "Get a key", () => invoke("open_link", { url: "https://www.steamgriddb.com/profile/preferences/api" }), svg("link"), "Get one")))),
  ].filter(Boolean);
}
/** A small row of your own cards that changes as you drag the sliders. */
let show = null;
function cardPreview(d) {
  takeGames(d);
  let l = shelfList().filter(s => s.kind !== "add").slice(0, 11);
  if (l.length < 3) l = [["steam", "Steam", "#3f8fd2"], ["xbox", "Xbox", "#5fb544"], ["ps", "PlayStation", "#7d8fb3"], ["n64", "Nintendo 64", "#4aa564"], ["own", "Yours", "#fa5c5c"]].map(([id, name, color]) => ({ id: "show-" + id, name, color, kind: "own" }));
  const r = el("div", "rail mini");
  const at = show?.at < l.length ? show.at : Math.floor(Math.min(l.length, 9) / 2);
  show = { r, at, cards: l.map((s, i) => {
    const e = button("slice", s.name, () => { show.at = i; cardShow(); sound("hover"); });
    e.shelf = s; e.dataset.i = i; e.dataset.quiet = ""; e.tabIndex = -1;
    cardFace(e, s);
    return e;
  }) };
  r.append(...show.cards);
  tipCards(r);
  const mine = show;
  setTimeout(() => { if (show === mine) { cardShow(); fanCards(r); } });
  return el("div", "cardshow", r, button("round", "Play the opening again", () => fanCards(r), svg("play")));
}
const cardShow = () => { if (show?.r.isConnected) layCards(show.r, show.cards, show.at); };
async function padTab() {
  const c = { on: true, home: true, touch: true, rumble: true, swap: false, light: "shelf", ...cfg.pad }, p = await invoke("pads"), names = { ps4: "DualShock 4", ps5: "DualSense", xbox: "Xbox controller" };
  const set = name => v => { cfg.pad = { ...c, ...cfg.pad, [name]: v }; return put("pad." + name, v); };
  return [
    part("Connected", ...(p.list.length ? p.list.map(x => line(names[x.kind] || "Controller", [x.kind !== "xbox" && (x.wired ? "USB" : "Bluetooth"), x.battery != null && x.battery + "%" + (x.charging ? ", charging" : "")].filter(Boolean).join(", "), svg("pad"))) : [el("p", "hint", "None right now. Plug one in or connect it with Bluetooth.")])),
    part("Using it",
      sw("Use controllers in Frosty", "Frosty lets go of them whenever a game is in front", c.on, set("on")),
      sw("PS or Xbox button opens the launcher", "From anywhere except inside a game", c.home, set("home")),
      sw("Swap ✕ and ○", "Or A and B on an Xbox controller", c.swap, set("swap")),
      sw("Vibration", "A small tap when a game starts", c.rumble, set("rumble"))),
    part("PlayStation controllers",
      sw("Touchpad moves the mouse", "On the desktop and in Frosty", c.touch, set("touch")),
      pickOne("Light bar", "", [["shelf", "Match the shelf"], ["accent", "Accent"], ["off", "Off"]], c.light, set("light")),
      el("p", "hint", "Over Bluetooth, a few very old games may not notice the controller after Frosty has used it. Turning the controller off and on again fixes that.")),
    part("Xbox button", sw("Windows' Game Bar opens as well", "Turn this off so the button is only Frosty's", p.game_bar, v => { invoke("game_bar", { on: v }); })),
    resetTab("pad"),
  ];
}
const updateTab = async () => [
  part("", ...updates(await invoke("update_state"))),
  part("Automatic", sw("Look for updates", "Every few hours, never during a game. Nothing installs until you say so", cfg.auto_update, v => put("auto_update", v))),
];
const moreTab = () => [part("Settings files",
  button("row set", "Layout file", () => { leave(); act("edit_layout"); }, words("Layout file", "What goes where"), svg("chev")),
  button("row set", "Theme file", () => { leave(); act("edit_theme"); }, words("Theme file", "Every color and size"), svg("chev"))),
  later("Back up and restore", "Profiles", "Send a log")];

/** Each tab: [id, icon, name, line under the title, what goes in it]. */
const TABS = () => [
  ["look", "brush", "Look", "Colors, glass and motion", lookTab],
  ["bars", "bar", "Bar and dock", "What's on them and how they hide", barsTab],
  ["desk", "apps", "Desktop", "Your tiles and folders", deskTab],
  ["games", "pad", "Games", "The launcher, artwork and achievements", gamesTab],
  ["pad", "tap", "Controller", "What each part of it does", padTab],
  ["wall", "image", "Wallpaper", "What's behind everything", wallTab],
  ["mixer", "mixer", "Mixer and EQ", "Every app's volume and sound", mixerTab],
  ["deck", "deck", "Stream Deck", "Games, music and volumes on real keys", deckTab],
  ["sound", "note", "Sounds", "Soft, calm and all yours", () => [...soundTab(), resetTab("sound")]],
  ["find", "search", "Search", "Where Frosty looks", findTab],
  ["general", "gear", "General", "The clock, the Windows key and help", generalTab],
  ["update", "update", "Updates", "Keeping Frosty fresh", updateTab],
  ["more", "pen", "Advanced", "The files behind it all", moreTab],
];
let prefs = null;
function settingsPage() {
  prefs = { tab: "look", asked: 0, tabs: el("aside", "stabs"), title: el("h2"), sub: el("p", "sub2"), body: el("div", "scroll") };
  prefs.tabs.setAttribute("role", "tablist");
  for (const [id, icon, name] of TABS()) {
    const b = button("place", name, () => settingsTab(id), svg(icon), el("span", "", name));
    b.setAttribute("role", "tab"); b.dataset.tab = id;
    prefs.tabs.append(b);
  }
  return el("section", "page settings", el("div", "sheet glass", prefs.tabs, el("div", "sbody", el("header", "", prefs.title, prefs.sub), prefs.body), previewPane()));
}
async function settingsTab(id = prefs.tab) {
  const [, , name, sub, make] = TABS().find(t => t[0] === id), n = ++prefs.asked, same = prefs.tab === id && prefs.body.childElementCount, top = prefs.body.scrollTop;
  prefs.tab = id;
  updateView = null;
  for (const b of prefs.tabs.children) b.setAttribute("aria-selected", b.dataset.tab === id);
  const kids = (await make()).filter(Boolean);
  if (n !== prefs.asked) return;
  prefs.title.textContent = name; prefs.sub.textContent = sub;
  kids.forEach((k, i) => k.style.setProperty("--i", Math.min(i, 8)));
  prefs.body.replaceChildren(...kids);
  prefs.body.scrollTop = same ? top : 0;
  if (!same) pvCalm();
  // Nothing to see for these.
  prefs.body.closest(".sheet").classList.toggle("nopv", ["find", "update", "more", "games", "pad", "mixer", "deck"].includes(id));
  previewSync(id);
}
function soundTab() {
  const s = soundSet(), set = (name, v, keep = true) => { cfg.sound = { ...soundSet(), [name]: v }; return invoke("set_option", { name: "sound." + name, value: v, keep }); };
  const vol = label(el("input"), "Sound volume"), out = el("output"), send = eased((v, keep) => set("volume", v, !!keep));
  vol.type = "range"; vol.min = 0; vol.max = 100; vol.value = s.volume;
  const paint = () => { out.textContent = vol.value; vol.style.setProperty("--v", vol.value / 100); };
  vol.oninput = () => { paint(); send(+vol.value, false); };
  vol.onchange = () => { send(+vol.value, true); sound("tap", true); };
  paint();
  const rest = el("div", "fold",
    el("div", "vol", svg("vol"), vol, out),
    el("h3", "", "Character"),
    choice([["soft", "Soft"], ["glass", "Glass"], ["wood", "Wood"]], s.style, v => { set("style", v); sound("open", true); }),
    el("h3", "", "Play for"),
    flip("tap", "Hovering over things", s.hover, v => set("hover", v)),
    flip("check", "Clicks, switches and sliders", s.clicks, v => set("clicks", v)),
    flip("move", "Menus and pages opening", s.moves, v => set("moves", v)),
    flip("apps", "Desktop tiles", s.tiles, v => set("tiles", v)),
    flip("play", "While a game is running", s.in_games, v => set("in_games", v)),
    el("h3", "", "Have a listen"),
    el("div", "tags", ...HEAR.map(([n, t]) => { const b = button("chip", "Play " + t, () => sound(n, true), t); b.dataset.quiet = ""; return b; })));
  const dim = on => { rest.classList.toggle("off", !on); rest.inert = !on; };
  dim(s.on);
  return [flip("note", "Interface sounds", s.on, v => { set("on", v); dim(v); }), rest];
}

// ---------- the intro ----------
const scene = (cls, ...kids) => el("div", "scene " + cls, el("i", "mtop"), el("i", "mdock", el("b"), el("b"), el("b"), el("b")), ...kids, el("i", "mcur"));
const WHERE = { top: "at the top", bottom: "at the bottom", left: "on the left", right: "on the right" }, EDGE_WORD = { top: "very top", bottom: "very bottom", left: "left", right: "right" };
const STEPS = [
  ["Welcome to Frosty", "Your desktop, but calmer. Four quick things and you're ready.", () => el("div", "scene hello", svg("frost"))],
  [() => `The dock is ${WHERE[cfg.dock.edge]}`, () => `Push the mouse to the ${EDGE_WORD[cfg.dock.edge]} edge of the screen. Your apps float in, and leave again when you move away.`, () => scene("low e-" + cfg.dock.edge)],
  [() => `The bar is ${WHERE[cfg.bar.edge]}`, () => `Rest the mouse on the ${EDGE_WORD[cfg.bar.edge]} edge for the clock, music, Wi-Fi and how hard your PC is working.`, () => scene("high e-" + cfg.bar.edge)],
  ["Tap the Windows key", "It opens your apps. Or just start typing to find any app, file or setting.", () => scene("key", el("i", "mstart"), el("i", "mkey", svg("frost")))],
  ["Right-click the desktop", "Make folders with your own pictures, add notes and other widgets, and drag them anywhere. Right-click one to change it.", () => scene("desk", el("i", "mtile"), el("i", "mtile two"), el("i", "mmenu"))],
  ["The snowflake has the rest", "Settings, updates and closing Frosty are all in there, at the start of the bar. If anything ever gets stuck, press Ctrl+Alt+Shift+F to get your normal desktop back.", () => scene("flake", el("i", "mflake", svg("frost")), el("i", "mmenu"))],
];
/** The launcher, and the two things it always asks first. */
const GAME_STEPS = [
  ["Your games, all together", "Frosty Launcher puts Steam, Xbox, EA, emulators and everything else side by side. It's the Games page, or the PS or Xbox button on your controller.", () => gameScene()],
  ["May Frosty look for your games?", "It checks your launchers and drives for games and emulators, and sorts what it finds. Nothing is moved or changed, and nothing leaves this PC.", () => gameScene(1), "search", ["Not now", "Yes, find them"], { when: () => guide.askSearch }],
  ["And get their artwork?", "Covers, descriptions and specs come from Steam, LaunchBox, libretro and Wikipedia. Only the games' names are looked up. Consoles need one 110 MB download.", () => gameScene(2), "art", ["Not now", "Yes, get artwork"], { when: () => guide.askArt }],
];
function gameScene(n = 0) {
  const s = el("div", "scene slants s" + n, ...["#ffd76a", "#3f8fd2", "#5fb544", "#7d8fb3", "#d8473f"].map((c, i) => { const e = el("i", "", svg(["star", "pad", "pad", "disc", "disc"][i])); e.style.setProperty("--c", c); return e; }));
  if (n) s.append(el("i", "mbadge", svg(n === 1 ? "search" : "image")));
  return s;
}
const sliders = () => el("div", "scene sliders", ...[38, 62, 24, 55, 46, 30].map((h, i) => { const e = el("i"); e.style.setProperty("--h", h + "%"); e.style.setProperty("--n", i); return e; }));
function curveScene() {
  const s = document.createElementNS(NS, "svg"), p = document.createElementNS(NS, "path");
  s.setAttribute("viewBox", "0 0 468 236");
  p.setAttribute("d", "M0 150C50 70 90 60 130 84S200 172 250 160 330 74 380 72 440 96 468 100");
  s.append(p, ...[[92, 71], [222, 156], [356, 79]].map(([x, y]) => { const c = document.createElementNS(NS, "circle"); c.setAttribute("cx", x); c.setAttribute("cy", y); c.setAttribute("r", 10); return c; }));
  return el("div", "scene eqs2", s);
}
const deckScene = () => el("div", "scene deckart", deckFace(5, 3));
const wantDeck = () => cfg.deck?.on;
/** What came with this version. */
const SOUND_STEPS = [
  ["A mixer for every app", "Each app has its own slider, and you can switch headphones and speakers in one click. It's in the quick panel by the clock, or right-click the volume on the bar.", sliders],
  ["And an EQ for each one", "Press EQ next to an app and drag the points, or pick a preset. More bass for music, clearer voices on Discord, louder footsteps in a game, all at once.", curveScene],
];
const DECK_STEPS = [
  ["Do you have a Stream Deck?", "Frosty can fill its keys: your games with their covers, what's playing, each app's volume and how hard your PC is working.", deckScene, "deck", ["No", "Yes, I do"], { when: () => guide.askDeck }],
  ["Which one is it?", "Pick the one that looks like yours.", () => deckPick(cfg.deck?.model || "auto", v => { cfg.deck = { ...cfg.deck, model: v }; put("deck.model", v); }), null, null, { when: () => wantDeck() && guide.askDeck, wide: true }],
  ["Put Frosty on it", "Then open Elgato's app, find FrostyFE in the list on the right, and drag Smart key onto every key. They fill themselves in.", () => deckStatus(), null, null, { when: () => wantDeck() && guide.askDeck, wide: true }],
];
const newRow = (icon, t, h) => el("div", "row", svg(icon), words(t, h));
const NEWS = [
  [() => "Frosty " + guide.version + " is here", "Here's what's new, then a quick refresher. Skip any time.", () => el("div", "newlist",
    newRow("mixer", "Volume mixer", "Every app, every output, your microphone"),
    newRow("curve", "An EQ for each app", "Drag the curve, or start from a preset"),
    newRow("deck", "Stream Deck", "Keys that fill themselves in"),
    newRow("update", "This guide after every update", "So you never miss something new")), null, null, { short: true }],
];
STEPS.splice(-1, 0, ...SOUND_STEPS, ...GAME_STEPS, ...DECK_STEPS);
const AFTER = [...NEWS, ...SOUND_STEPS, ...DECK_STEPS, ...STEPS.slice(1).filter(s => !SOUND_STEPS.includes(s) && !DECK_STEPS.includes(s))];
let introAt = 0, introList = STEPS, guide = { version: "" };
const introShown = () => introList.filter(s => s[5]?.when?.() ?? true);
function introSheet() {
  const box = el("div", "intro sheet glass");
  box.setAttribute("role", "dialog"); label(box, "Welcome to Frosty");
  return box;
}
async function showIntro(news) {
  introAt = 0;
  introList = news ? AFTER : STEPS;
  stage.page = "welcome";
  invoke("stage_page", { page: "welcome" });
  guide = { ...guide, ...await invoke("guide_state").catch(() => ({})) };
  // Only what hasn't been answered yet, and steady for as long as the guide is open.
  Object.assign(guide, { askSearch: guide.search == null, askArt: guide.art == null, askDeck: !guide.asked && !cfg.deck?.on });
  introShown.at = null;
  document.documentElement.classList.add("intro-on");
  introStep(0);
  sound("welcome");
  cfg.welcomed = true;
  invoke("seen_news").catch(e => note("guide: " + e));
}
function introStep(by) {
  // What's shown can depend on the last answer, so this is worked out at every step.
  const list = introShown(), was = introShown.at;
  introAt = Math.max(0, Math.min(list.length - 1, (by && list.includes(was) ? list.indexOf(was) : introAt) + by));
  introShown.at = list[introAt];
  const said = v => typeof v === "function" ? v() : v, [title, text, art, ask, words, more] = list[introAt], last = introAt === list.length - 1;
  if (by) sound("slide");
  const next = button("chip go", last ? "Finish" : "Next", () => (last ? leave() : introStep(1)), last ? "Start using Frosty" : introAt ? "Next" : "Show me");
  // A question only moves on once it has an answer, either way.
  const answer = yes => async () => {
    sound(yes ? "on" : "off");
    if (ask === "deck") {
      cfg.deck = { model: "auto", ...cfg.deck, on: yes };
      put("deck.on", yes); put("deck.asked", true);
    } else { invoke("games_allow", { what: ask, yes }); }
    last ? leave() : introStep(1);
  };
  next.dataset.quiet = "";
  if (ask) { next.replaceChildren(words[1]); label(next, words[1]); next.onclick = answer(true); }
  const back = ask ? button("chip", words[0], answer(false), words[0]) : introAt ? button("chip", "Back", () => introStep(-1), "Back") : button("chip", "Skip", leave, "Skip");
  const skip = introAt > 0 && !last && !ask && button("skiplink", "Skip the rest", leave, "Skip the rest");
  back.dataset.quiet = "";
  const dots = el("div", "steps", ...list.map((_, i) => el("i", i === introAt ? "on" : "")));
  label(dots, `Step ${introAt + 1} of ${list.length}`).setAttribute("role", "img");
  const body = more?.wide || more?.short;
  S.intro.classList.toggle("wide", !!body);
  S.intro.replaceChildren(...(body ? [el("h2", "", said(title)), el("p", "short", said(text)), art()] : [art(), el("h2", "", said(title)), el("p", "", said(text))]), dots, el("div", "foot", back, next), ...(skip ? [skip] : []));
}
