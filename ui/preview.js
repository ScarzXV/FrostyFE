"use strict";
// The test desktop on the Settings page: a small working Frosty that wears the real settings.
// Colors, glass, corners and speeds come from the same variables as everything else, so they
// need nothing here. What does is anything about sizes, places and pieces.
const ROOM = 860; // how wide the pretend screen is, in real pixels
const pv = { win: null, k: 1, h: 560, back: null, real: false, mouse: null, over: false, raf: 0, dock: [], was: {}, spots: [[0, 0], [0, 1], [1, 0], [1, 1]], show: 0, barUp: true, dockUp: true };
const SAMPLES = [["Discord", "#7c8cff"], ["Music", "#ff8fc7"], ["Studio", "#ffb072"], ["Browser", "#6fdcd6"], ["Games", "#86e0a3"], ["Notes", "#ffd76a"]];

function previewPane() {
  pv.bg = el("div", "pvbg"); pv.clock = el("div", "pvclock"); pv.desk = el("div", "pvdesk"); pv.page = el("div", "pvpage");
  pv.bar = el("div", "pvbar"); pv.dockBox = el("div", "pvdock"); pv.tip = el("span", "tip pvtip"); pv.menu = el("div", "pvmenu"); pv.cur = el("i", "pvcur"); pv.say = el("span", "pvsay");
  pv.room = el("div", "pvroom", pv.bg, pv.clock, pv.desk, pv.page, pv.dockBox, pv.tip, pv.bar, pv.menu, pv.say, pv.cur);
  pv.win = el("div", "pvwin", pv.room);
  pv.pick = el("div");
  const box = el("aside", "pv", pv.win,
    el("p", "hint", "Try it out: hover, click, drag and right-click. Nothing in here touches your real desktop."),
    pv.pick,
    pv.hide = sw("Hide like the real thing", "Then touch the edges to bring them out", false, v => { pv.real = v; pvEdges(); }));
  new ResizeObserver(() => {
    if (!pv.win.clientWidth) return;
    pv.k = pv.win.clientWidth / ROOM; pv.h = pv.win.clientHeight / pv.k;
    pv.room.style.height = pv.h + "px"; pv.room.style.transform = `scale(${pv.k})`;
    pv.was = {}; previewSync();
  }).observe(pv.win);
  pv.win.onpointermove = e => { const p = pvAt(e); pvStop(); pv.mouse = p; pv.over = true; pvEdges(); pvWake(); };
  pv.win.onpointerleave = () => { pv.mouse = null; pv.over = false; pvEdges(); pvWake(); };
  pv.win.onpointerdown = e => { if (!e.target.closest(".pvmenu, .box")) pvMenu(null); };
  pv.desk.onclick = e => { if (e.target === pv.desk) { pvPick(null); pvSplash(pvAt(e)); } };
  pv.desk.oncontextmenu = e => { if (e.target === pv.desk) { pvPick(null); pvMenu("desk", pvAt(e)); } };
  pv.page.onclick = e => { if (e.target === pv.page) pvPage(false); };
  return box;
}
const pvAt = e => { const r = pv.win.getBoundingClientRect(); return [(e.clientX - r.left) / pv.k, (e.clientY - r.top) / pv.k]; };

/** Brings the preview in step with the settings. Only rebuilds what changed. */
function previewSync(tab = prefs?.tab) {
  if (!pv.win?.clientWidth || !cfg) return;
  const changed = (key, ...v) => { const s = JSON.stringify(v); if (pv.was[key] === s) return false; pv.was[key] = s; return true; };
  const own = pv.back ?? cfg.wallpaper === "never";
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
  if (changed("desk", cfg.desktop, cfg.bar.edge, cfg.bar.height)) pvTiles();
  tick();
  pvEdges();
}

/** Settings closed: everything in here stops until next time. */
function previewRest() {
  if (!pv.win) return;
  pvStop();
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
  search: () => pvBox("", "Search", "page", svg("search"), el("span", "dim wide", "Search")),
  title: () => el("div", "box glass title", "Window title"),
  vitals: () => el("div", "box glass vitals", button("stats", "Stats", () => pvPage(true),
    ...[["cpu", "14%"], ["ram", "42%"], ["gpu", "91%"]].map(([i, n]) => el("span", "meter" + (i === "gpu" ? " hot" : ""), svg(i), el("span", "num", n)))),
    el("i", "dot"), pvPlay()),
  clock: () => pvBox("clock", "Clock", "quick", ...clockParts()),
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
    pvFrom(e.currentTarget, what);
  }, ...kids);
}
/** Opens a menu at a button on the bar, away from the bar's side. */
function pvFrom(b, what) {
  const r = b.getBoundingClientRect(), w = pv.win.getBoundingClientRect(), edge = cfg.bar.edge;
  const x = v => (v - w.left) / pv.k, y = v => (v - w.top) / pv.k, mid = [x(r.left + r.width / 2), y(r.top + r.height / 2)];
  pvMenu(what, { top: [mid[0], y(r.bottom) + 6], bottom: [mid[0], y(r.top) - 6], left: [x(r.right) + 6, mid[1]], right: [x(r.left) - 6, mid[1]] }[edge], edge);
}
function pvBar() {
  const b = cfg.bar, zone = l => el("div", "zone", ...l.filter(m => PIECES[m]).map(m => PIECES[m]()));
  pv.bar.className = "pvbar" + (pv.barUp ? " out" : "");
  setEdge(pv.bar, b.edge);
  pv.bar.style.height = isSide(b.edge) ? "auto" : b.height + "px";
  pv.bar.style.width = isSide(b.edge) ? b.height + "px" : "auto";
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
  const edge = cfg.dock.edge, inset = 10 + (cfg.bar.edge === edge ? cfg.bar.height : 0);
  pv.dockBox.className = "pvdock";
  setEdge(pv.dockBox, edge);
  pv.dockBox.style.cssText = `--icon: ${cfg.dock.icon_size}px; ${edge}: ${inset}px;`;
  cancelAnimationFrame(pv.raf);
  pvFrame(performance.now());
}
function pvWake() { if (!pv.raf && pv.win?.clientWidth) pv.raf = requestAnimationFrame(pvFrame); }
/** How far the mouse is from one of the pretend screen's sides. */
const pvDeep = (edge, p) => ({ top: p[1], bottom: pv.h - p[1], left: p[0], right: ROOM - p[0] }[edge]);
const pvUnder = () => cfg.bar.edge === cfg.dock.edge ? cfg.bar.height : 0;
const pvReach = () => pvUnder() + cfg.dock.icon_size * cfg.dock.magnify + 40;
function pvFrame(now) {
  pv.raf = 0;
  const edge = cfg.dock.edge, side = isSide(edge), long = side ? pv.h : ROOM;
  const n = pv.dock.length, size = Math.min(cfg.dock.icon_size, (long - 30) / Math.max(n, 1) - 14), base = size + 14, mid = long / 2, still = calm.matches;
  const p = pv.ghost || pv.mouse, near = p && pv.dockUp && pvDeep(edge, p) >= pvUnder() && pvDeep(edge, p) <= pvReach();
  const f = Math.min(3, (now - (pv.last || now - 16)) / 16.7) * Math.max(theme.motion, .05);
  pv.last = now;
  let moving = (pv.over || pv.ghost) && !still && stage.open, total = 0;
  pv.dockBox.style.setProperty("--icon", size + "px");
  pv.dock.forEach((a, i) => {
    const dist = near ? (p[side ? 1 : 0] - (mid + (i - (n - 1) / 2) * base)) / (base * 1.25) : 1e9, was = a.s;
    spring(a, i, { size, grow: cfg.dock.magnify, dist, out: pv.dockUp, f, still });
    if (Math.abs(was - a.s) > .001 || Math.abs((pv.dockUp ? 1 : 0) - a.rise) > .004 || Math.abs(a.vy) + Math.abs(a.hop) > .05) moving = true;
    total += size * a.s + 14;
  });
  let at = mid - total / 2, tip = null;
  pv.dock.forEach((a, i) => {
    const w = size * a.s + 14, here = at + w / 2;
    at += w;
    settle(a, i, here, { size, base, edge, now, still });
    if (a.near > .82) tip = [a.name, here];
  });
  pv.tip.classList.toggle("on", !!tip);
  if (tip) {
    pv.tip.textContent = tip[0];
    const out = pvUnder() + size * cfg.dock.magnify + (side ? 60 : 32), far = { top: out, bottom: pv.h - out, left: out, right: ROOM - out }[edge];
    pv.tip.style.transform = side ? `translate(${far}px, ${tip[1]}px)` : `translate(${tip[1]}px, ${far}px)`;
  }
  if (moving) pvWake(); else pv.last = 0;
}

// ---------- hiding at the edges, with the real timings ----------
function pvEdges() {
  if (!cfg || !pv.win) return;
  const p = pv.ghost || pv.mouse, at = e => !!p && pvDeep(e, p) < 9;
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
  const b = cfg.bar;
  go("bar", b, !!p && pvDeep(b.edge, p) < b.height || pv.menu.classList.contains("frombar"), b.show_ms);
  go("dock", cfg.dock, !!p && pvDeep(cfg.dock.edge, p) < pvReach(), 0);
}

// ---------- tiles ----------
/** Two sample pictures: a photo, and a sticker with nothing around it. */
const picture = body => "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128">${body}</svg>`);
const PICS = {
  photo: picture('<defs><linearGradient id="a" x2="0" y2="1"><stop stop-color="#6db8e8"/><stop offset="1" stop-color="#d8eef2"/></linearGradient></defs><rect width="128" height="128" fill="url(#a)"/><circle cx="38" cy="36" r="13" fill="#fff3c9"/><path d="M0 92 40 58 70 84 96 64 128 90V128H0z" fill="#5d9a5a"/><path d="M0 108 60 88 128 112V128H0z" fill="#3f7a4b"/>'),
  sticker: picture('<path d="M64 14c22 10 30 32 26 56l14 16-6 16-20-8H50l-20 8-6-16 14-16c-4-24 4-46 26-56z" fill="#ffd76a"/><circle cx="64" cy="50" r="11" fill="#5a78d6"/><path d="M52 98h24L64 120z" fill="#ff7d5c"/>'),
};
function pvTiles() {
  const d = cfg.desktop, cw = d.icon_size + 34, ch = d.icon_size + (d.labels ? 54 : 26);
  for (const k in PICS) iconCache.set("pv:" + k, Promise.resolve(PICS[k]));
  const list = [{ name: "Music", kind: "folder" }, { name: "Photo", kind: "file", icon: "pv:photo" }, { name: "PNG", kind: "file", icon: "pv:sticker" }, { name: "Small", kind: "folder", color: "#b08cff", size: "s" }];
  Object.assign(pv, { cw, ch });
  for (const [k, v] of [["--tile", d.icon_size + "px"], ["--cw", cw + "px"], ["--ch", ch + "px"]]) pv.desk.style.setProperty(k, v);
  pv.desk.classList.toggle("bare", !d.labels);
  pv.desk.replaceChildren(...(d.show ? list : []).map((it, i) => {
    const t = newTile({ path: "", size: "m", ...it });
    t.onpointerdown = e => pvDrag(e, t, i);
    t.oncontextmenu = e => { pvPick(t); pvMenu("tile", pvAt(e)); };
    t.place = () => { const [x, y] = pvSpot(i); t.style.setProperty("--x", x + "px"); t.style.setProperty("--y", y + "px"); };
    t.open = () => { t.classList.add("opening"); setTimeout(() => t.classList.remove("opening"), 420); sound("launch"); if (it.kind === "folder") pvPage(true); };
    t.place();
    return t;
  }));
}
/** Where tiles may go: the pretend screen without the bar's strip. */
function pvArea() {
  const e = cfg.bar.edge, b = cfg.bar.height, at = x => 14 + (e === x ? b : 0);
  const [l, t, r, d] = [at("left"), at("top"), at("right"), at("bottom")];
  return { l, t, cols: Math.max(1, Math.floor((ROOM - l - r) / pv.cw)), rows: Math.max(1, Math.floor((pv.h - t - d) / pv.ch)) };
}
/** Keeps a tile's cell on the pretend screen, whatever size tiles are now. */
function pvSpot(i) {
  const a = pvArea();
  let [c, r] = pv.spots[i];
  if (r >= a.rows) { c += 2 * Math.floor(r / a.rows); r %= a.rows; } // big tiles: carry on beside the others
  return [a.l + Math.min(c, a.cols - 1) * pv.cw, a.t + r * pv.ch];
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
      const [x, y] = pvAt(u), a = pvArea(), to = (v, start, size, n) => Math.max(0, Math.min(n - 1, Math.round((v - start) / size)));
      const spot = [to(tx + x - x0, a.l, pv.cw, a.cols), to(ty + y - y0, a.t, pv.ch, a.rows)];
      const taken = pv.spots.findIndex((s, n) => n !== i && s[0] === spot[0] && s[1] === spot[1]);
      if (taken >= 0) pv.spots[taken] = pv.spots[i]; // swap
      pv.spots[i] = spot;
      for (const o of pv.desk.children) o.place();
      return sound("drop");
    }
    const now = performance.now(), twice = now - (t.last || 0) < 420;
    t.last = twice ? 0 : now;
    if (!cfg.desktop.one_click && !twice) return;
    t.open();
  };
}

// ---------- menus and pages ----------
function pvMenu(what, at, edge) {
  const m = pv.menu, was = m.what;
  if (m.classList.contains("on")) sound("close");
  m.classList.remove("on", "frombar");
  m.what = null;
  if (!what || (edge && was === what)) return pvEdges(); // the same button again puts it away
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
  const w = 250, h = m.offsetHeight, [x, y] = { top: [at[0] - w / 2, at[1]], bottom: [at[0] - w / 2, at[1] - h], left: [at[0], at[1] - h / 2], right: [at[0] - w, at[1] - h / 2] }[edge] || at;
  m.style.left = Math.max(10, Math.min(ROOM - w - 10, x)) + "px";
  m.style.top = Math.max(10, Math.min(pv.h - h - 10, y)) + "px";
  m.classList.toggle("frombar", !!edge);
  void m.offsetWidth;
  m.classList.add("on");
  sound("open");
}
function pvPage(on) {
  if (on === pv.page.classList.contains("on")) return;
  pvMenu(null);
  if (on) pv.page.replaceChildren(el("div", "sheet glass",
    el("h3", "", "Apps"),
    el("div", "appgrid", ...pv.dock.map(a => button("tileapp", a.name, () => pvPage(false), a.pic.firstChild.cloneNode(true), el("span", "", a.name))))));
  pv.page.classList.toggle("on", on);
  sound(on ? "open" : "close");
}

// ---------- showing what a setting does ----------
/** Clicks on live wallpaper reach it, if that's switched on. */
function pvSplash([x, y]) {
  if (pv.win.classList.contains("own") || !cfg.wallpaper_clicks || calm.matches) return;
  const s = el("i", "pvsplash");
  s.style.left = x + "px"; s.style.top = y + "px";
  pv.bg.append(s);
  s.animate([{ transform: "scale(1)", opacity: 1 }, { transform: "scale(11)", opacity: 0 }], { duration: 900, easing: "ease-out" }).onfinish = () => s.remove();
}
const pvWait = ms => new Promise(r => setTimeout(r, ms));
/** Moves in close on something small, so a small change is easy to see. */
function pvZoom(target, by = 2) {
  const st = pv.room.style;
  clearTimeout(pv.wide);
  if (!target) { st.transform = `scale(${pv.k})`; pv.zoomed = false; return; }
  let x = target.offsetWidth / 2, y = target.offsetHeight / 2;
  for (let e = target; e && e !== pv.room; e = e.offsetParent) { x += e.offsetLeft; y += e.offsetTop; }
  const lim = (v, size) => Math.max(0, Math.min(size - size / by, v - size / by / 2));
  st.transform = `scale(${pv.k * by}) translate(${-lim(x, ROOM)}px, ${-lim(y, pv.h)}px)`;
  pv.zoomed = true;
  pv.wide = setTimeout(() => pvZoom(null), 6000);
}
function pvStop() {
  pv.show++;
  if (pv.zoomed) pvZoom(null);
  clearTimeout(pv.soon);
  if (!pv.ghost && !pv.cur.classList.contains("on")) return;
  pv.ghost = null;
  pv.cur.classList.remove("on");
  pv.say.classList.remove("on");
}
/** Back to a plain desktop with everything out. */
function pvCalm() {
  pvStop();
  pv.back = null;
  pvReal(false);
  if (pv.menu?.what) pvMenu(null);
  if (pv.page?.classList.contains("on")) pvPage(false);
}
function pvReal(on) { pv.real = on; pv.hide?.setAttribute("aria-pressed", on); pvEdges(); }
/** A pretend mouse, for settings you can only see in use. */
async function pvAct(run) {
  pvStop();
  const mine = pv.show, live = () => mine === pv.show && stage.open;
  const go = async (x, y, ms = 480) => {
    if (!live()) return false;
    pv.cur.style.transform = `translate(${x}px, ${y}px)`;
    await pvWait(ms);
    if (!live()) return false;
    pv.ghost = [x, y];
    pvEdges(); pvWake();
    return true;
  };
  const say = t => { pv.say.textContent = t; pv.say.classList.toggle("on", !!t); };
  pv.cur.style.transform = `translate(${ROOM * .5}px, ${pv.h * .5}px)`;
  pv.cur.classList.add("on");
  await run({ go, say, live });
  if (live()) { pvStop(); pvEdges(); pvWake(); }
}
const pvMid = (edge, deep) => ({ top: [ROOM / 2, deep], bottom: [ROOM / 2, pv.h - deep], left: [deep, pv.h / 2], right: [ROOM - deep, pv.h / 2] }[edge]);
const SHOWS = {
  /** To the edge and back, with the real waits. */
  hide: what => pvAct(async ({ go, live }) => {
    pvReal(true);
    const c = cfg[what];
    if (!await go(ROOM * .5, pv.h * .5, 60)) return;
    await pvWait(c.hide_ms + 350);
    if (!await go(...pvMid(c.edge, 2))) return;
    await pvWait((c.show_ms || 0) + 900);
    if (!live() || !await go(ROOM * .5, pv.h * .5)) return;
    await pvWait(c.hide_ms + 500);
  }),
  dock: () => pvAct(async ({ go }) => {
    const [x, y] = pvMid(cfg.dock.edge, pvUnder() + 30), side = isSide(cfg.dock.edge);
    for (const by of [-70, 0, 70, 0]) if (!await go(x + (side ? 0 : by), y + (side ? by : 0), 420)) return;
    await pvWait(700);
  }),
  open: () => pvAct(async ({ go, say, live }) => {
    const t = pv.desk.children[0];
    if (!t) return;
    pvPage(false);
    const [x, y] = pvSpot(0);
    if (!await go(x + pv.cw / 2, y + pv.ch / 2 - 10)) return;
    pvPick(t);
    say(cfg.desktop.one_click ? "One click" : "Two clicks");
    await pvWait(cfg.desktop.one_click ? 150 : 420);
    if (!live()) return;
    t.open();
    await pvWait(1300);
    if (live()) pvPage(false);
  }),
  splash: () => pvAct(async ({ go, say }) => {
    if (!await go(ROOM * .62, pv.h * .5)) return;
    say(cfg.wallpaper_clicks ? "The wallpaper feels your clicks" : "The wallpaper ignores your clicks");
    for (let i = 0; i < 2; i++) { pvSplash([ROOM * .62, pv.h * .5]); await pvWait(650); }
  }),
  speed: () => pvAct(async ({ live }) => {
    for (const on of [false, true, false, true]) {
      if (!live()) return;
      if (!!pv.menu.what !== on) pvFrom(pv.bar.querySelector(".mark"), "menu");
      for (const a of pv.dock) a.vy = -5.5;
      pvWake();
      await pvWait(650);
    }
  }),
};
/** Settings for something small on the bar: which piece to look at. */
const CLOSE = { "theme.warm": ".vitals", "theme.radius": ".mark", clock_24h: ".clock", clock_seconds: ".clock", clock_date: ".clock" };
const MENUS = ["theme.text", "theme.text_dim", "theme.blur", "theme.saturation", "theme.panel_tint", "theme.panel_radius", "theme.shadow", "theme.edge"];
/** A setting changed: put whatever it changes in view. */
function pvFocus(name) {
  if (!pv.win?.clientWidth || !stage.open || stage.page !== "settings") return;
  const soon = f => { pvStop(); pv.soon = setTimeout(f, 320); }; // once the slider rests
  if (pv.real && !/_ms$|auto_hide$/.test(name)) pvReal(false);
  if (MENUS.includes(name)) {
    pvPage(false);
    const quick = name.startsWith("theme.text"), want = quick ? "quick" : "menu", b = pv.bar.querySelector(quick ? ".clock" : ".mark") || pv.bar.querySelector(".mark");
    clearTimeout(pv.soon);
    if (pv.menu.what !== want) pvFrom(b, want);
    return pvZoom(pv.menu, 1.5);
  }
  if (name === "theme.stage_dim") return pvPage(true);
  if (pv.menu.what) pvMenu(null);
  pvPage(false);
  pvZoom(pv.bar.querySelector(CLOSE[name] || "none")?.closest(".box"));
  // Everything that can turn warm: busy numbers, and the dot for an update.
  const warm = name === "theme.warm";
  pv.bar.querySelector(".mark")?.classList.toggle("news", warm);
  for (const m of pv.bar.querySelectorAll(".meter")) m.classList.toggle("hot", warm || m === pv.bar.querySelectorAll(".meter")[2]);
  if (name.startsWith("theme.background.")) pv.back = true;
  if (name === "wallpaper") pv.back = null;
  if (name === "wallpaper_clicks") pv.back = false;
  previewSync();
  const show = { "bar.auto_hide": () => SHOWS.hide("bar"), "bar.show_ms": () => SHOWS.hide("bar"), "bar.hide_ms": () => SHOWS.hide("bar"),
    "dock.auto_hide": () => SHOWS.hide("dock"), "dock.hide_ms": () => SHOWS.hide("dock"), "dock.magnify": SHOWS.dock, "dock.icon_size": SHOWS.dock,
    one_click: SHOWS.open, wallpaper_clicks: SHOWS.splash, "theme.motion": SHOWS.speed }[name];
  if (show) soon(show);
}
