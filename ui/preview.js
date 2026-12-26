"use strict";
// The test desktop on the Settings page: a small working Frosty that wears the real settings.
// Colors, glass, corners and speeds come from the same variables as everything else, so they
// need nothing here. What does is anything about sizes, places and pieces.
const ROOM = 860; // how wide the pretend screen is, in real pixels
const pv = { win: null, k: 1, h: 560, back: null, real: false, mouse: null, over: false, raf: 0, dock: [], was: {}, spots: [[0, 0], [0, 1], [1, 0]], barUp: true, dockUp: true };
const SAMPLES = [["Discord", "#7c8cff"], ["Music", "#ff8fc7"], ["Studio", "#ffb072"], ["Browser", "#6fdcd6"], ["Games", "#86e0a3"], ["Notes", "#ffd76a"]];

function previewPane() {
  pv.bg = el("div", "pvbg"); pv.clock = el("div", "pvclock"); pv.desk = el("div", "pvdesk"); pv.page = el("div", "pvpage");
  pv.bar = el("div", "pvbar"); pv.dockBox = el("div", "pvdock"); pv.tip = el("span", "tip pvtip"); pv.menu = el("div", "pvmenu");
  pv.room = el("div", "pvroom", pv.bg, pv.clock, pv.desk, pv.page, pv.dockBox, pv.tip, pv.bar, pv.menu);
  pv.win = el("div", "pvwin", pv.room);
  pv.pick = el("div");
  const box = el("aside", "pv", pv.win,
    el("p", "hint", "Try it out: hover, click, drag and right-click. Nothing in here touches your real desktop."),
    pv.pick,
    sw("Hide like the real thing", "Then touch the edges to bring them out", false, v => { pv.real = v; pvEdges(); }));
  new ResizeObserver(() => {
    if (!pv.win.clientWidth) return;
    pv.k = pv.win.clientWidth / ROOM; pv.h = pv.win.clientHeight / pv.k;
    pv.room.style.height = pv.h + "px"; pv.room.style.transform = `scale(${pv.k})`;
    pv.was = {}; previewSync();
  }).observe(pv.win);
  pv.win.onpointermove = e => { const p = pvAt(e); pv.mouse = p; pv.over = true; pvEdges(); pvWake(); };
  pv.win.onpointerleave = () => { pv.mouse = null; pv.over = false; pvEdges(); pvWake(); };
  pv.win.onpointerdown = e => { if (!e.target.closest(".pvmenu, .box")) pvMenu(null); };
  pv.desk.onclick = e => { if (e.target === pv.desk) pvPick(null); };
  pv.desk.oncontextmenu = e => { if (e.target === pv.desk) { pvPick(null); pvMenu("desk", pvAt(e)); } };
  pv.page.onclick = e => { if (e.target === pv.page) pvPage(false); };
  return box;
}
const pvAt = e => { const r = pv.win.getBoundingClientRect(); return [(e.clientX - r.left) / pv.k, (e.clientY - r.top) / pv.k]; };

/** Brings the preview in step with the settings. Only rebuilds what changed. */
function previewSync(tab = prefs?.tab) {
  if (!pv.win?.clientWidth || !cfg) return;
  const changed = (key, ...v) => { const s = JSON.stringify(v); if (pv.was[key] === s) return false; pv.was[key] = s; return true; };
  const own = pv.back ?? (tab === "wall" || cfg.wallpaper === "never");
  if (changed("pick", own)) {
    pv.pick.replaceChildren(choice([[false, "Sample wallpaper"], [true, "Frosty's background"]], own, v => { pv.back = v; previewSync(); }));
    pv.win.classList.toggle("own", own);
  }
  const b = theme.background;
  if (changed("bg", own, own && b, calm.matches)) pvBackground(own ? b : null);
  if (changed("clock", cfg.home_clock, cfg.clock_24h)) {
    pv.clock.replaceChildren(...(cfg.home_clock ? [timeEl("div", "bigclock", "time", "m"), timeEl("div", "bigdate", "date", "long")] : []));
  }
  if (changed("bar", cfg.bar, cfg.clock_24h, cfg.clock_seconds, cfg.clock_date)) pvBar();
  if (changed("dock", cfg.dock, cfg.bar.edge, cfg.bar.height)) pvDock();
  if (changed("desk", cfg.desktop)) pvTiles();
  tick();
  pvEdges();
}

/** Settings closed: everything in here stops until next time. */
function previewRest() {
  if (!pv.win) return;
  pv.over = false; pv.mouse = null; delete pv.was.bg;
  for (const a of pv.bg.getAnimations({ subtree: true })) a.pause();
}
function pvBackground(b) {
  pv.bg.replaceChildren();
  pv.bg.style.background = b ? b.color : "";
  if (!b) return;
  const long = Math.max(ROOM, pv.h);
  for (const g of b.blobs) {
    const e = el("i"), s = g.size / 100 * long;
    Object.assign(e.style, { width: s + "px", height: s + "px", left: g.x / 100 * ROOM - s / 2 + "px", top: g.y / 100 * pv.h - s / 2 + "px", background: `radial-gradient(closest-side, ${g.color}, transparent)` });
    pv.bg.append(e);
    const r = g.drift / 100 * long;
    if (b.animate && !calm.matches) e.animate([0, 1, 2, 3, 4].map(i => ({ transform: `translate(${Math.cos(i * Math.PI / 2) * r}px, ${Math.sin(i * Math.PI / 2) * r * .7}px)` })), { duration: Math.max(1, g.seconds) * 1000, iterations: Infinity });
  }
}

// ---------- bar ----------
const PIECES = {
  menu: () => pvBox("mark", "Frosty menu", "menu", svg("frost")),
  search: () => pvBox("", "Search", "page", svg("search"), el("span", "dim", "Search")),
  title: () => el("div", "box glass title", "Window title"),
  vitals: () => el("div", "box glass vitals", button("stats", "Stats", () => pvPage(true),
    ...[["cpu", "14%"], ["ram", "42%"], ["gpu", "91%"]].map(([i, n]) => el("span", "meter" + (i === "gpu" ? " hot" : ""), svg(i), el("span", "num", n)))),
    el("i", "dot"), pvPlay()),
  clock: () => pvBox("clock", "Clock", "quick", cfg.clock_date && timeEl("span", "dim", "date", "short"), timeEl("span", "", "time", cfg.clock_seconds ? "s" : "m")),
  tray: () => pvBox("", "Quick panel", "quick", svg("tray")),
};
function pvPlay() {
  let on = true;
  const b = button("round", "Play or pause", () => { on = !on; b.replaceChildren(svg(on ? "pause" : "play")); }, svg("pause"));
  return el("div", "media", b, button("round", "Next", () => {}, svg("next")));
}
function pvBox(cls, name, what, ...kids) {
  return button("box glass " + cls, name, e => {
    if (what === "page") return pvPage(!pv.page.classList.contains("on"));
    const r = e.currentTarget.getBoundingClientRect(), w = pv.win.getBoundingClientRect(), top = cfg.bar.edge === "top";
    pvMenu(what, [(r.left + r.width / 2 - w.left) / pv.k, ((top ? r.bottom : r.top) - w.top) / pv.k + (top ? 6 : -6)], !top, true);
  }, ...kids);
}
function pvBar() {
  const b = cfg.bar, zone = l => el("div", "zone", ...l.filter(m => PIECES[m]).map(m => PIECES[m]()));
  pv.bar.className = "pvbar " + b.edge + (pv.barUp ? " out" : "");
  pv.bar.style.height = b.height + "px";
  pv.bar.replaceChildren(zone(b.left), zone(b.center), zone(b.right));
}

// ---------- dock: the real one's motion, with a handful of icons ----------
function pvDock() {
  const real = apps.items.slice(0, 6), list = real.length > 2 ? real.map(i => [i.name, null, i.id]) : SAMPLES;
  pv.dockBox.replaceChildren();
  pv.dock = list.map(([name, color, id], i) => {
    const pic = el("span", "pic"), b = button("app pvapp" + (i < 2 ? " open" : "") + (i === 0 ? " active" : ""), name, () => { a.vy = -5.5; pvWake(); }, pic, el("i", "pip"));
    const face = id ? appIcon(id, name) : el("b", "ico", name[0]);
    if (color) { face.style.background = `linear-gradient(160deg, ${color}, color-mix(in srgb, ${color} 45%, #223))`; }
    pic.append(face);
    const a = { b, pic, name, s: 1, hop: 0, vy: 0, rise: pv.dockUp ? 1 : 0, tilt: 0 };
    pv.dockBox.append(b);
    return a;
  });
  const top = cfg.dock.edge === "top", under = top && cfg.bar.edge === "top" ? cfg.bar.height : 0;
  pv.dockBox.className = "pvdock " + cfg.dock.edge;
  pv.dockBox.style.setProperty("--icon", cfg.dock.icon_size + "px");
  pv.dockBox.style.cssText += top ? `;top:${under + 10}px;bottom:auto` : ";bottom:10px;top:auto";
  cancelAnimationFrame(pv.raf);
  pvFrame(performance.now());
}
function pvWake() { if (!pv.raf && pv.win?.clientWidth) pv.raf = requestAnimationFrame(pvFrame); }
function pvFrame(now) {
  pv.raf = 0;
  const n = pv.dock.length, size = cfg.dock.icon_size, base = size + 14, mid = ROOM / 2, still = calm.matches, up = cfg.dock.edge === "top" ? -1 : 1;
  const r = pvDockSpan(), near = pv.mouse && pv.dockUp && pv.mouse[1] >= r.top && pv.mouse[1] <= r.bottom;
  let moving = pv.over && !still && stage.open, total = 0;
  pv.dock.forEach((a, i) => {
    const d = near ? (pv.mouse[0] - (mid + (i - (n - 1) / 2) * base)) / (base * 1.25) : 1e9, close = Math.exp(-d * d);
    const to = 1 + (cfg.dock.magnify - 1) * close, rise = pv.dockUp ? 1 : 0;
    a.s += (to - a.s) * (still ? 1 : .2);
    a.rise += (rise - a.rise) * (still ? 1 : .2);
    a.tilt += ((close > .5 && !still ? Math.max(-1, Math.min(1, d * 1.6)) * 9 : 0) - a.tilt) * (still ? 1 : .18);
    a.vy = still ? 0 : (a.vy - a.hop * .16) * .82;
    a.hop = still ? 0 : a.hop + a.vy;
    a.near = close;
    if (Math.abs(to - a.s) > .002 || Math.abs(rise - a.rise) > .004 || Math.abs(a.vy) + Math.abs(a.hop) > .05) moving = true;
    total += size * a.s + 14;
  });
  let x = mid - total / 2, tip = null;
  pv.dock.forEach((a, i) => {
    const w = size * a.s + 14, at = x + w / 2, bob = still ? 0 : Math.sin(now / 620 + i * .8) * (1.6 + a.near * 1.6);
    x += w;
    a.b.style.transform = `translate3d(${at - base / 2}px, 0, 0)`;
    a.b.style.opacity = Math.min(1, a.rise * 1.6);
    a.pic.style.transform = `translate3d(0, ${((1 - a.rise) * (size + 40) - (a.s - 1) * size * .32 + bob + a.hop) * up}px, 0) rotate(${a.tilt}deg) scale(${a.s})`;
    if (a.near > .82) tip = [a.name, at];
  });
  pv.tip.classList.toggle("on", !!tip);
  if (tip) {
    pv.tip.textContent = tip[0];
    pv.tip.style.left = tip[1] + "px";
    const y = size * cfg.dock.magnify + 26;
    pv.tip.style.top = up > 0 ? pv.h - y - 26 + "px" : r.top + y + "px";
  }
  if (moving) pvWake();
}
function pvDockSpan() {
  const tall = cfg.dock.strip ?? cfg.dock.icon_size * cfg.dock.magnify + 40, under = cfg.bar.edge === "top" ? cfg.bar.height : 0;
  return cfg.dock.edge === "top" ? { top: under, bottom: under + tall } : { top: pv.h - tall, bottom: pv.h + 9 };
}

// ---------- hiding at the edges, with the real timings ----------
function pvEdges() {
  if (!cfg || !pv.win) return;
  const y = pv.mouse?.[1], at = e => y != null && (e === "top" ? y < 9 : y > pv.h - 9);
  const go = (key, c, inside, wait) => {
    const flag = key + "Up", timer = key + "Timer", want = !pv.real || !c.auto_hide || at(c.edge) || (pv[flag] && inside);
    if (want === pv[flag]) { clearTimeout(pv[timer]); pv[timer] = 0; return; }
    if (pv[timer]) return;
    pv[timer] = setTimeout(() => {
      pv[timer] = 0; pv[flag] = want;
      if (want && pv.real) sound("peek");
      if (key === "bar") pv.bar.classList.toggle("out", want); else pvWake();
    }, !pv.real ? 0 : want ? wait : c.hide_ms);
  };
  const b = cfg.bar, r = pvDockSpan();
  go("bar", b, y != null && (b.edge === "top" ? y < b.height : y > pv.h - b.height) || pv.menu.classList.contains("frombar"), b.show_ms);
  go("dock", cfg.dock, y != null && y > r.top && y < r.bottom, 0);
}

// ---------- tiles ----------
function pvTiles() {
  const d = cfg.desktop, cw = Math.max(d.icon_size + 34, 96), ch = d.icon_size + (d.labels ? 54 : 24);
  const list = [{ name: "Music", kind: "folder" }, { name: "Games", kind: "folder", color: "#b08cff" }, { name: "Photo", kind: "file", thumb: true }];
  Object.assign(pv, { cw, ch });
  for (const [k, v] of [["--tile", d.icon_size + "px"], ["--cw", cw + "px"], ["--ch", ch + "px"]]) pv.desk.style.setProperty(k, v);
  pv.desk.classList.toggle("bare", !d.labels);
  pv.desk.replaceChildren(...(d.show ? list : []).map((it, i) => {
    const t = el("div", "tile-fs" + (it.color ? " tinted" : "") + (it.thumb ? " thumb" : ""), el("div", "face", it.kind === "folder" ? folderArt() : el("i", "ico photo")), el("div", "name", it.name));
    if (it.color) t.style.setProperty("--c", it.color);
    t.onpointerdown = e => pvDrag(e, t, i);
    t.oncontextmenu = e => { pvPick(t); pvMenu("tile", pvAt(e)); };
    t.place = () => { const [x, y] = pvSpot(i); t.style.setProperty("--x", x + "px"); t.style.setProperty("--y", y + "px"); };
    t.place();
    return t;
  }));
}
const pvEdge = () => 14 + (cfg.bar.edge === "top" ? cfg.bar.height : 0);
/** Keeps a tile's cell on the pretend screen, whatever size tiles are now. */
function pvSpot(i) {
  const cols = Math.max(1, Math.floor((ROOM - 20) / pv.cw)), rows = Math.max(1, Math.floor((pv.h - pvEdge()) / pv.ch));
  return [14 + Math.min(pv.spots[i][0], cols - 1) * pv.cw, pvEdge() + Math.min(pv.spots[i][1], rows - 1) * pv.ch];
}
function pvPick(t) { for (const o of pv.desk.children) o.classList.toggle("sel", o === t); }
function pvDrag(e, t, i) {
  if (e.button) return;
  const [x0, y0] = pvAt(e), [tx, ty] = pvSpot(i);
  let moved = false;
  pvPick(t);
  t.setPointerCapture(e.pointerId);
  t.onpointermove = m => {
    const [x, y] = pvAt(m);
    if (!moved && Math.hypot(x - x0, y - y0) < 7) return;
    if (!moved) { moved = true; t.classList.add("drag"); sound("lift"); }
    t.style.setProperty("--x", tx + x - x0 + "px"); t.style.setProperty("--y", ty + y - y0 + "px");
  };
  t.onpointerup = t.onpointercancel = u => {
    t.onpointermove = t.onpointerup = t.onpointercancel = null;
    t.classList.remove("drag");
    if (moved) {
      const [x, y] = pvAt(u), to = [Math.max(0, Math.round((tx + x - x0 - 14) / pv.cw)), Math.max(0, Math.round((ty + y - y0 - pvEdge()) / pv.ch))];
      const cols = Math.floor((ROOM - 20) / pv.cw), rows = Math.floor((pv.h - pvEdge()) / pv.ch), spot = [Math.min(to[0], Math.max(0, cols - 1)), Math.min(to[1], Math.max(0, rows - 1))];
      const taken = pv.spots.findIndex((s, n) => n !== i && s[0] === spot[0] && s[1] === spot[1]);
      if (taken >= 0) pv.spots[taken] = pv.spots[i]; // swap
      pv.spots[i] = spot;
      for (const o of pv.desk.children) o.place();
      return sound("drop");
    }
    const now = performance.now(), twice = now - (t.last || 0) < 420;
    t.last = twice ? 0 : now;
    if (!cfg.desktop.one_click && !twice) return;
    t.classList.add("opening");
    setTimeout(() => t.classList.remove("opening"), 420);
    sound("launch");
    if (i < 2) pvPage(true);
  };
}

// ---------- menus and pages ----------
function pvMenu(what, at, above, bar) {
  const m = pv.menu, was = m.what;
  if (m.classList.contains("on")) sound("close");
  m.classList.remove("on", "frombar");
  m.what = null;
  if (!what || (bar && was === what)) return pvEdges(); // the same button again puts it away
  const row = (icon, text) => button("row", text, () => pvMenu(null), svg(icon), el("span", "", text));
  const range = label(el("input"), "A slider"), out = el("output", "", "60");
  range.type = "range"; range.value = 60; range.style.setProperty("--v", .6);
  range.oninput = () => { range.style.setProperty("--v", range.value / 100); out.textContent = range.value; };
  const kids = {
    menu: () => [row("folder", "Files"), row("pulse", "Tasks"), row("gear", "Settings"), el("div", "foot", button("chip", "Cancel", () => pvMenu(null), "Cancel"), button("chip go", "Accent button", () => pvMenu(null), "Accent"))],
    quick: () => [el("header", "", timeEl("h1", "", "time", "m"), timeEl("p", "", "date", "long")), el("div", "vol", svg("vol"), range, out), flip("bt", "Bluetooth", true, () => {}), flip("moon", "Quiet mode", false, () => {})],
    desk: () => [row("folder", "Create folder"), row("plus", "Add"), flip("tag", "Show names", cfg.desktop.labels, () => {})],
    tile: () => [row("play", "Open"), row("pen", "Rename"), row("image", "Change picture"), el("h3", "", "Size"), choice(SIZES, "m", () => {})],
  }[what]();
  m.replaceChildren(...kids);
  m.what = what;
  tick();
  const w = 250, h = m.offsetHeight, x = bar ? at[0] - w / 2 : at[0];
  m.style.left = Math.max(10, Math.min(ROOM - w - 10, x)) + "px";
  m.style.top = Math.max(10, Math.min(pv.h - h - 10, above ? at[1] - h : at[1])) + "px";
  m.classList.toggle("frombar", !!bar);
  void m.offsetWidth;
  m.classList.add("on");
  sound("open");
}
function pvPage(on) {
  if (on === pv.page.classList.contains("on")) return;
  pvMenu(null);
  if (on) pv.page.replaceChildren(el("div", "sheet glass",
    el("div", "find", svg("search"), el("span", "", "Type to search")), el("h3", "", "Pinned"),
    el("div", "appgrid", ...pv.dock.map(a => button("tileapp", a.name, () => pvPage(false), a.pic.firstChild.cloneNode(true), el("span", "", a.name))))));
  pv.page.classList.toggle("on", on);
  sound(on ? "open" : "close");
}
