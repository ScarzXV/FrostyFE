"use strict";
// Shared by every window: settings, icons, small helpers.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const me = window.__TAURI__.webviewWindow.getCurrentWebviewWindow();
const kind = me.label.split("-")[0]; // home, bar, dock, panel or stage
document.documentElement.className = kind;

/** Lines for the event log. */
const note = text => { invoke("note", { text }).catch(() => {}); };
addEventListener("error", e => note(`error: ${e.message} at ${(e.filename || "").split("/").pop()}:${e.lineno}`));
addEventListener("unhandledrejection", e => note("error: " + (e.reason?.stack || e.reason)));

const $ = (s, r = document) => r.querySelector(s);
const view = $("#view"), bg = $("#bg");
let hasBlur = false;
let cfg, theme, error = "", geom = null, user = "";
let apps = { items: [], title: "" }, vitals = null, paused = false, wallpaper = false;
/** Each window kind registers draw / apps / vitals handlers here. */
const VIEWS = {};
/** Motion is Frosty's own setting: "motion": 0 in the theme turns it off. Windows' switch is
 *  often off for speed, and following it left everything here standing still. */
const calm = { get matches() { return paused || !theme || !(theme.motion > 0); } };
const setStill = () => document.documentElement.classList.toggle("still", calm.matches);

/** Small element builder. Text is always set as text, never as HTML. */
function el(tag, cls, ...kids) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  e.append(...kids.filter(k => k != null && k !== false));
  return e;
}
const PATHS = {
  frost: "M12 2v20M3.3 7l17.4 10M20.7 7 3.3 17M9.5 3.8 12 6.3l2.5-2.5M9.5 20.2l2.5-2.5 2.5 2.5M3.2 10.2l3.4-.9-.9-3.4M18.3 18.1l-.9-3.4 3.4-.9M20.8 10.2l-3.4-.9.9-3.4M5.7 18.1l.9-3.4-3.4-.9",
  search: "M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13M15.5 15.5 21 21",
  tray: "M6 9l6 6 6-6",
  apps: "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z",
  folder: "M3 7a2 2 0 0 1 2-2h4l2 2.5h8a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
  gear: "M4 7h9M17 7h3M15 5v4M4 17h3M11 17h9M9 15v4",
  pulse: "M3 12h4l3-7 4 14 3-7h4",
  brush: "M14 4l6 6-8 8H6v-6zM4 21h16",
  grid: "M4 5h16v5H4zM4 14h7v5H4zM15 14h5v5h-5z",
  bar: "M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2M3 15h18",
  power: "M12 3v9M6.5 7a8 8 0 1 0 11 0",
  pen: "M4 20l1-4L16 5l3 3L8 19zM14 7l3 3",
  image: "M4 5h16v14H4zM4 16l4.5-4.5L13 16l3-3 4 4M15.5 8.5a1 1 0 1 0 0 2 1 1 0 0 0 0-2",
  undo: "M5 9h9a5 5 0 0 1 0 10H8M5 9l4-4M5 9l4 4",
  update: "M12 4v11M7.500 10.500 12 15l4.500-4.500M5 20h14",
  trash: "M5 7h14M9 7V4h6v3M7 7l1 13h8l1-13",
  broom: "M14.500 3.500 11 10M7 10.500l7 3.500M7 10.500c-1 3-2.500 5-4 6.500 3 2.500 6 3.500 9 3.500 1-2 1.800-4 2-6.500M8 19c.8-1 1.500-2 2-3",
  chev: "M9 6l6 6-6 6",
  move: "M4 12V6h6l2 2h8v10H4v-6M4 14h9M10 11l3 3-3 3",
  check: "M5 12.5l4.500 4.500L19 7.500",
  up: "M12 19V5M6 11l6-6 6 6",
  sort: "M4 6h16M4 12h10M4 18h5",
  back: "M9 6h11v12H9l-6-6zM12.500 9.500l5 5M17.500 9.500l-5 5",
  calc: "M6 3h12v18H6zM9 7h6M9 12h.01M12 12h.01M15 12h.01M9 16h.01M12 16h.01M15 16h.01",
  timer: "M12 6a7.500 7.500 0 1 0 0 15 7.500 7.500 0 0 0 0-15M12 10v4l2.500 1.500M10 2.500h4",
  clock: "M12 3.500a8.500 8.500 0 1 0 0 17 8.500 8.500 0 0 0 0-17M12 7.500V12l3 2",
  back2: "M15 6l-6 6 6 6",
  copy: "M9 9h11v11H9zM5 15H4V4h11v1",
  minus: "M5 12h14",
  down: "M6 9l6 6 6-6",
  grip: "M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01",
  pad: "M7 8h10a5 5 0 0 1 4.900 4l.6 3a2.600 2.600 0 0 1-4.600 2.100L16 15H8l-1.900 2.100A2.600 2.600 0 0 1 1.500 15l.6-3A5 5 0 0 1 7 8M7 10.500v3M5.500 12h3M15.500 11h.01M18 13h.01",
  star: "M12 3.500l2.600 5.300 5.900.9-4.200 4.100 1 5.800-5.300-2.800-5.300 2.800 1-5.800-4.200-4.100 5.900-.9z",
  dice: "M6 4h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2M8.300 7.700a.6.6 0 1 0 .01 0M12 11.400a.6.6 0 1 0 .01 0M15.700 15.100a.6.6 0 1 0 .01 0",
  music: "M9 17.500V6l10-2v11.500M9 17.500a2.500 2.500 0 1 1-5 0 2.500 2.500 0 0 1 5 0M19 15.500a2.500 2.500 0 1 1-5 0 2.500 2.500 0 0 1 5 0",
  cup: "M7 4h10v5a5 5 0 0 1-10 0zM7 6H4v1a3.500 3.500 0 0 0 3.500 3.500M17 6h3v1a3.500 3.500 0 0 1-3.500 3.500M12 14v3M8.500 20h7M9.500 20c0-2 1-3 2.500-3s2.500 1 2.500 3",
  disc: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M12 9.500a2.500 2.500 0 1 0 0 5 2.500 2.500 0 0 0 0-5",
  more: "M6 12h.01M12 12h.01M18 12h.01",
  eye: "M2.500 12S6 5.500 12 5.500 21.500 12 21.500 12 18 18.500 12 18.500 2.500 12 2.500 12M12 9.500a2.500 2.500 0 1 0 0 5 2.500 2.500 0 0 0 0-5",
  link: "M10 14a4 4 0 0 0 5.700 0l3-3A4 4 0 0 0 13 5.300l-1 1M14 10a4 4 0 0 0-5.700 0l-3 3A4 4 0 0 0 11 18.700l1-1",
  tap: "M9 11V5.5a1.5 1.5 0 0 1 3 0V11l5 1.5c1 .3 1.6 1.2 1.4 2.3L17.500 20H10l-4-5.500c-.7-1.200.8-2.400 1.800-1.500L9 14",
  tag: "M4 4h8l8 8-8 8-8-8zM8 7.500a.5.5 0 1 0 0 1 .5.5 0 0 0 0-1",
  drive: "M4 13h16v6H4zM4 13l2.500-7h11L20 13M16.500 16h.5",
  bell: "M6 16V11a6 6 0 0 1 12 0v5l1.5 2h-15zM10 21h4",
  bt: "M7 7.5l10 9L12 21V3l5 4.5-10 9",
  vol: "M4 9.5v5h3.5L12 19V5L7.5 9.5zM15.5 9a4 4 0 0 1 0 6M18 6.5a8 8 0 0 1 0 11",
  mute: "M4 9.5v5h3.5L12 19V5L7.5 9.5zM16 9.5l5 5M21 9.5l-5 5",
  plus: "M12 5v14M5 12h14",
  x: "M6 6l12 12M18 6 6 18",
  cpu: "M7 7h10v10H7zM10 3v4M14 3v4M10 17v4M14 17v4M3 10h4M3 14h4M17 10h4M17 14h4",
  ram: "M3 7h18v9H3zM7 10.5v2M12 10.5v2M17 10.5v2M6 16v3M10 16v3M14 16v3M18 16v3",
  gpu: "M3 6h18v11H3zM3 6V3M12 8.7a2.8 2.8 0 1 0 0 5.6 2.8 2.8 0 0 0 0-5.6M7 17v3h7v-3M17.5 10v3",
  wired: "M9 3h6v5H9zM12 8v5M5 13h14M5 13v3M19 13v3M3 16h4v5H3zM17 16h4v5h-4zM12 13v3M10 16h4v5h-4z",
  none: "M3 3l18 18M6.5 13a8 8 0 0 1 4-2.2M10 16.5a3 3 0 0 1 4 0M3 9.5a13 13 0 0 1 4-2.7M12 6.4a13 13 0 0 1 9 3.1",
  play: "M8 5.5v13l10.5-6.5z",
  pause: "M8.5 5.5v13M15.5 5.5v13",
  next: "M6 6v12l9-6zM18 6v12",
  prev: "M18 6v12l-9-6zM6 6v12",
  note: "M9 18V6l10-2v12M9 18a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0M19 16a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0",
  moon: "M20 14.5A8.5 8.5 0 0 1 9.5 4 8.5 8.5 0 1 0 20 14.5",
  lock: "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3",
  restart: "M19.5 12a7.5 7.5 0 1 1-2.4-5.5M17.5 3v4h-4",
  out: "M10 4H5v16h5M14 8l4 4-4 4M18 12H9",
  file: "M6 3h8l4 4v14H6zM14 3v4h4",
  web: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M3 12h18M12 3c5 5 5 13 0 18M12 3c-5 5-5 13 0 18",
};
const NS = "http://www.w3.org/2000/svg";
function svg(name) {
  const s = document.createElementNS(NS, "svg"), p = document.createElementNS(NS, "path");
  s.setAttribute("viewBox", "0 0 24 24");
  s.setAttribute("aria-hidden", "true");
  p.setAttribute("d", PATHS[name]);
  if (name === "play") p.setAttribute("fill", "currentColor");
  s.append(p);
  return s;
}
/** Wi-Fi fan whose arcs dim to show the signal, out of 5 bars. */
function wifi(bars = 5) {
  const s = document.createElementNS(NS, "svg");
  s.setAttribute("viewBox", "0 0 24 24");
  s.setAttribute("aria-hidden", "true");
  [["M10.2 17a2.6 2.6 0 0 1 3.6 0", 1], ["M6.6 13.2a7.8 7.8 0 0 1 10.8 0", 2], ["M3 9.4a13 13 0 0 1 18 0", 4]].forEach(([d, need]) => {
    const p = document.createElementNS(NS, "path");
    p.setAttribute("d", d);
    p.style.opacity = bars >= need ? 1 : 0.28;
    s.append(p);
  });
  return s;
}
const netIcon = n => (n.kind === "wifi" ? wifi(n.bars) : svg(n.kind));
const netName = n => (n.kind === "none" ? "Offline" : n.name || (n.kind === "wifi" ? "Wi-Fi" : "Ethernet"));

const act = name => invoke("action", { name });
const midX = e => { const r = e.getBoundingClientRect(); return r.left + r.width / 2; };
const isSide = edge => edge === "left" || edge === "right";
/** The middle of a button along its bar or dock, whichever way that runs. */
const midOf = (e, edge) => { const r = e.getBoundingClientRect(); return isSide(edge) ? r.top + r.height / 2 : r.left + r.width / 2; };
/** Tells the styles which side of the screen something is on. */
function setEdge(e, edge) {
  for (const x of ["top", "bottom", "left", "right"]) e.classList.toggle("at-" + x, x === edge);
  e.classList.toggle("side", isSide(edge));
}
const label = (e, text) => { e.setAttribute("aria-label", text); return e; };
function button(cls, name, fn, ...kids) {
  const b = label(el("button", cls, ...kids), name);
  b.onclick = fn;
  return b;
}
function bytes(n) {
  const u = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (n >= 1000 && i < 4) { n /= 1024; i++; }
  return `${n >= 100 || i < 2 ? Math.round(n) : n.toFixed(1)} ${u[i]}`;
}

/** App icon that fades in when ready; the first letter holds its place until then. */
const iconCache = new Map();
function appIcon(id, name, trimmed) {
  if (!iconCache.has(id)) {
    if (iconCache.size > 1500) iconCache.clear();
    iconCache.set(id, invoke("icon", { id }));
  }
  const slot = el("b", "ico", (name.trim()[0] || "?").toUpperCase());
  iconCache.get(id).then(src => {
    if (!src) return;
    const i = el("img", "ico");
    i.src = src; i.alt = ""; i.draggable = false;
    if (trimmed) trim(i, id);
    slot.replaceWith(i);
  });
  return slot;
}

/** Many pictures come with an empty see-through margin. Leaving it out lets the picture itself
 *  reach the edges, which is the point of filling the button. */
const margins = new Map();
async function trim(img, id) {
  if (!margins.has(id)) margins.set(id, img.decode().then(() => {
    const n = 64, c = el("canvas"), g = c.getContext("2d", { willReadFrequently: true });
    c.width = c.height = n;
    g.drawImage(img, 0, 0, n, n);
    const d = g.getImageData(0, 0, n, n).data;
    let l = n, t = n, r = -1, b = -1;
    for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) if (d[(y * n + x) * 4 + 3] > 20) { l = Math.min(l, x); r = Math.max(r, x); t = Math.min(t, y); b = Math.max(b, y); }
    if (r - l < 4 || b - t < 4) return ""; // next to nothing in it
    const cut = [t, n - 1 - r, n - 1 - b, l];
    return cut.some(v => v > 1) ? `inset(${cut.map(v => (v / n * 100).toFixed(1) + "%").join(" ")})` : "";
  }).catch(() => ""));
  img.style.objectViewBox = await margins.get(id);
}

// ---------- theme ----------
function applyLook() {
  const g = theme.glass, p = theme.panel, m = Math.max(theme.motion, 0.05), vars = {
    font: theme.font, text: theme.text, dim: theme.text_dim, accent: theme.accent, warm: theme.warm,
    tint: g.tint, "tint-hover": g.tint_hover, edge: g.edge,
    blur: g.blur + "px", saturation: g.saturation + "%", radius: g.radius + "px",
    "panel-tint": p.tint, "panel-radius": p.radius + "px", "panel-shadow": p.shadow,
    gap: theme.gap + "px", margin: theme.margin + "px", "stage-dim": theme.stage_dim,
    bg: theme.background.color, fast: 160 / m + "ms", slow: 760 / m + "ms",
    k: (1 / m).toFixed(3), // every other animation's length is multiplied by this
    haze: Math.min(1, g.blur / 26), // under 26, menus turn from frosted to clear glass
    sheen: `inset 0 1px 1px -.5px ${g.edge}, inset 0 18px 22px -19px ${g.edge}`,
    bar: cfg.bar.height + "px", bk: (cfg.bar.height / 56).toFixed(3),
  };
  setStill();
  document.documentElement.classList.toggle("noblur", !hasBlur);
  setEdge(document.documentElement, kind === "dock" ? cfg.dock.edge : cfg.bar.edge);
  // Only the bar and dock turn on their side; the rest just keep clear of the bar.
  if (kind !== "dock" && kind !== "bar") document.documentElement.classList.remove("side");
  for (const k in vars) document.documentElement.style.setProperty("--" + k, vars[k]);
}

// ---------- clock ----------
const time = secs => new Date().toLocaleTimeString([], {
  hour: "numeric", minute: "2-digit", second: secs ? "2-digit" : undefined, hour12: !cfg.clock_24h,
});
function tick() {
  for (const e of document.querySelectorAll("[data-time]")) {
    const how = e.dataset.time, t = time(how === "s" || how === "tall-s");
    // On a bar down the side: one short piece per line.
    e.textContent = how.startsWith("tall") ? t.replace(/^(\d+:\d+):(\d+)/, "$1\n$2").replace(/\s+(?=\D)/, how === "tall" ? "\n" : " ") : t;
  }
  for (const e of document.querySelectorAll("[data-date]"))
    e.textContent = new Date().toLocaleDateString([], e.dataset.date === "long"
      ? { weekday: "long", month: "long", day: "numeric" } : { weekday: "short", month: "short", day: "numeric" }).replace(/, /, e.dataset.date === "tall" ? "\n" : ", ");
  if (kind === "home" || kind === "panel") tickWidgets();
}
(function loop() {
  setTimeout(() => { if (cfg) tick(); loop(); }, 1000 - Date.now() % 1000);
})();
function timeEl(tag, cls, key, val) { const e = el(tag, cls); e.dataset[key] = val; return e; }

// ---------- volume ----------
/** Mute button, slider and number, kept in step with the system volume. */
function volume(cls) {
  const b = button("round", "Mute", () => { muted = !muted; paint(); invoke("set_mute", { mute: muted }); });
  const r = label(el("input"), "Volume"), o = el("output");
  r.type = "range"; r.min = 0; r.max = 100;
  let muted = false, held = 0, busy = false, next = null;
  const paint = () => {
    b.replaceChildren(svg(muted ? "mute" : "vol"));
    o.textContent = r.value;
    r.style.setProperty("--v", r.value / 100);
  };
  // One change at a time, always ending on the newest value.
  const push = async v => {
    held = Date.now();
    next = v;
    if (busy) return;
    busy = true;
    while (next !== null) { const n = next; next = null; await invoke("set_volume", { pct: n }); }
    busy = false;
  };
  r.oninput = () => { muted = +r.value === 0; paint(); push(+r.value); };
  const box = el("div", "vol " + (cls || ""), b, r, o);
  box.addEventListener("wheel", e => {
    e.preventDefault();
    r.value = +r.value + (e.deltaY < 0 ? 4 : -4);
    r.oninput();
  }, { passive: false });
  box.sync = v => {
    box.hidden = !v;
    // Don't fight the hand that's moving it.
    if (!v || Date.now() - held < 2000) return;
    [r.value, muted] = v;
    paint();
  };
  paint();
  return box;
}

// ---------- files as tiles ----------
/** Glass folder in the tile's own color. */
function folderArt() {
  const s = document.createElementNS(NS, "svg");
  s.setAttribute("viewBox", "0 0 64 52");
  s.setAttribute("aria-hidden", "true");
  s.setAttribute("class", "folder");
  for (const [d, c] of [["M4 10a6 6 0 0 1 6-6h12.500a6 6 0 0 1 4.600 2.200L30 10h24a6 6 0 0 1 6 6v26H4z", "fback"], ["M4 21a6 6 0 0 1 6-6h44a6 6 0 0 1 6 6v21a6 6 0 0 1-6 6H10a6 6 0 0 1-6-6z", "ffront"], ["M10 16.200h44", "fshine"]]) {
    const p = document.createElementNS(NS, "path");
    p.setAttribute("d", d); p.setAttribute("class", c);
    s.append(p);
  }
  return s;
}
/** How a tile's picture sits: its own choice, or the one in Settings. Real files on the Files
 *  page keep Windows' look unless you change them. */
function fitOf(it) {
  if (it.fit) return it.fit;
  return !it.path || isOurs(it.path) || it.custom ? cfg.desktop.fit || "fill" : it.thumb ? "fill" : "inset";
}
/** Fills in or updates a tile: a face with its picture, and its name. */
function dressTile(t, it) {
  const face = t.firstChild, sig = [it.icon, it.kind, it.name].join();
  if (t.sig !== sig) {
    t.sig = sig;
    face.replaceChildren(it.kind === "folder" && !it.custom ? folderArt() : appIcon(it.icon, it.name, true));
    t.lastChild.textContent = it.name;
    t.setAttribute("aria-label", it.name);
  }
  t.item = it;
  t.dataset.fit = fitOf(it);
  t.classList.toggle("tinted", !!it.color);
  t.classList.toggle("large", it.size === "l");
  t.classList.toggle("small", it.size === "s");
  t.classList.toggle("missing", !!it.missing);
  t.dataset.kind = it.kind;
  it.color ? t.style.setProperty("--c", it.color) : t.style.removeProperty("--c");
  return t;
}
const newTile = it => dressTile(el("div", "tile-fs", el("div", "face"), el("div", "name")), it);
const isOurs = p => p.startsWith("frosty:");
/** Opens a tile. One whose file has gone shakes its head instead. */
async function openItem(it, t) {
  if (it.kind === "folder") return invoke("open_files", { path: it.open || it.path });
  try { await invoke("open_item", { path: it.path }); sound("launch"); }
  catch (e) {
    note("open: " + e);
    sound("no");
    if (!t) return;
    t.classList.add("nope", "missing");
    setTimeout(() => t.classList.remove("nope"), 500);
  }
}
const itemMenu = it => invoke("open_panel", { kind: "item", id: it.path, x: 0 });
