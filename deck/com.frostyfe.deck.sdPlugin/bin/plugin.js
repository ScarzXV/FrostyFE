"use strict";
// Frosty on a Stream Deck. Runs inside Elgato's app: talks to it over its own connection, and
// to Frosty over two local pipes. Nothing here goes online.
const net = require("net"), http = require("http"), crypto = require("crypto"), { spawn } = require("child_process");
const ID = "com.frostyfe.deck.", PIPE = process.env.FROSTY_PIPE || "\\\\.\\pipe\\FrostyFE-";

// ---------- what Frosty says ----------
const S = { look: { accent: "#a9d8ff", warm: "#ffb072", model: "auto" }, vitals: null, media: null, mixer: null, games: null };
const hist = { cpu: [], ram: [], gpu: [], net: [] }, pics = new Map(), asked = new Map();
let press = null, linked = false, exe = "";
function link() {
  let left = "", done = false;
  const show = net.connect(PIPE + "keys"), send = net.connect(PIPE + "press");
  const over = () => {
    if (done) return;
    done = true;
    show.destroy(); send.destroy();
    if (press === send) press = null;
    if (linked) { linked = false; drawAll(); }
    setTimeout(link, 3000);
  };
  for (const s of [show, send]) { s.on("error", over); s.on("close", over); }
  send.on("connect", () => { press = send; tell({ do: "hello", devices: [...devices.values()] }); });
  show.setEncoding("utf8");
  show.on("data", d => {
    left += d;
    const lines = left.split("\n");
    left = lines.pop();
    for (const l of lines) { let m; try { m = JSON.parse(l); } catch { continue; } hear(m); }
  });
}
const tell = m => { if (press?.writable) press.write(JSON.stringify(m) + "\n"); };
function hear(m) {
  const { t, ...rest } = m;
  if (t === "ping") return;
  if (!linked) { linked = true; pics.clear(); asked.clear(); }
  if (t === "pic") { pics.set(m.id, m.data || ""); return drawAll(); }
  if (!(t in S)) return;
  if (t === "media" && S.media?.now?.title !== rest.now?.title) { pics.delete("art"); asked.delete("art"); }
  S[t] = rest;
  if (t === "look" && rest.exe && rest.exe !== exe) { exe = rest.exe; sd({ event: "setGlobalSettings", context: uuid, payload: { exe } }); }
  if (t === "vitals") for (const [k, v] of [["cpu", rest.cpu], ["ram", rest.ram], ["gpu", rest.gpu ?? 0], ["net", rest.down]]) { hist[k].push(v); if (hist[k].length > 24) hist[k].shift(); }
  drawAll();
}
/** A picture from Frosty, or nothing until it's here. */
function pic(id) {
  if (pics.has(id)) return pics.get(id);
  if (linked && Date.now() - (asked.get(id) || 0) > 15000) { asked.set(id, Date.now()); tell({ do: "pic", id }); }
  return "";
}

// ---------- keys ----------
const PATHS = {
  frost: "M12 2v20M3.3 7l17.4 10M20.7 7 3.3 17M9.5 3.8 12 6.3l2.5-2.5M9.5 20.2l2.5-2.5 2.5 2.5M3.2 10.2l3.4-.9-.9-3.4M18.3 18.1l-.9-3.4 3.4-.9M20.8 10.2l-3.4-.9.9-3.4M5.7 18.1l.9-3.4-3.4-.9",
  search: "M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13M15.500 15.500 21 21", start: "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z", files: "M3 7a2 2 0 0 1 2-2h4l2 2.500h8a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
  settings: "M4 7h9M17 7h3M15 5v4M4 17h3M11 17h9M9 15v4", tasks: "M3 12h4l3-7 4 14 3-7h4", games: "M7 8h10a5 5 0 0 1 4.900 4l.6 3a2.600 2.600 0 0 1-4.600 2.100L16 15H8l-1.900 2.100A2.600 2.600 0 0 1 1.500 15l.6-3A5 5 0 0 1 7 8M7 10.500v3M5.500 12h3M15.500 11h.01M18 13h.01",
  mixer: "M6 4v7M6 15v5M12 4v3M12 11v9M18 4v9M18 17v3M4 13h4M10 9h4M16 15h4", cleanup: "M14.500 3.500 11 10M7 10.500l7 3.500M7 10.500c-1 3-2.500 5-4 6.500 3 2.500 6 3.500 9 3.500 1-2 1.800-4 2-6.500M8 19c.8-1 1.500-2 2-3",
  surprise: "M6 4h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2M8.300 7.700h.01M12 12h.01M15.700 16.300h.01", play: "M8 5.500v13l10.500-6.500z", pause: "M8.500 5.500v13M15.500 5.500v13", next: "M6 6v12l9-6zM18 6v12", prev: "M18 6v12l-9-6zM6 6v12",
  note: "M9 18V6l10-2v12M9 18a2.500 2.500 0 1 1-5 0 2.500 2.500 0 0 1 5 0M19 16a2.500 2.500 0 1 1-5 0 2.500 2.500 0 0 1 5 0", vol: "M4 9.500v5h3.500L12 19V5L7.500 9.500zM15.500 9a4 4 0 0 1 0 6M18 6.500a8 8 0 0 1 0 11", mute: "M4 9.500v5h3.500L12 19V5L7.500 9.500zM16 9.500l5 5M21 9.500l-5 5",
  mic: "M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3M6 11a6 6 0 0 0 12 0M12 17v4M9 21h6", output: "M5 13v-1a7 7 0 0 1 14 0v1M5 13h2.500v6H6a1 1 0 0 1-1-1zM19 13h-2.500v6H18a1 1 0 0 0 1-1z", lock: "M6 11h12v9H6zM8.500 11V8a3.500 3.500 0 0 1 7 0v3", sleep: "M20 14.500A8.500 8.500 0 0 1 9.500 4 8.500 8.500 0 1 0 20 14.500",
  cpu: "M7 7h10v10H7zM10 3v4M14 3v4M10 17v4M14 17v4M3 10h4M3 14h4M17 10h4M17 14h4", ram: "M3 7h18v9H3zM7 10.500v2M12 10.500v2M17 10.500v2M6 16v3M10 16v3M14 16v3M18 16v3", gpu: "M3 6h18v11H3zM3 6V3M12 8.700a2.800 2.800 0 1 0 0 5.600 2.800 2.800 0 0 0 0-5.600M7 17v3h7v-3M17.500 10v3", net: "M12 4v11M7.500 10.500 12 15l4.500-4.500M5 20h14",
};
const esc = s => String(s).replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`).replace(/[\u0000-\u001f]/g, "");
const cut = (s, n) => ([...s].length > n ? [...s].slice(0, n - 1).join("").trimEnd() + "…" : s);
const icon = (name, x, y, size, color, w = 1.7) => `<g transform="translate(${x - size / 2} ${y - size / 2}) scale(${size / 24})"><path d="${PATHS[name]}" fill="none" stroke="${color}" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round"/></g>`;
const text = (s, y, size, color = "#eef3ff", x = 72, weight = 600, anchor = "middle") => `<text x="${x}" y="${y}" font-family="Segoe UI, Arial, sans-serif" font-size="${size}" font-weight="${weight}" fill="${color}" text-anchor="${anchor}">${esc(s)}</text>`;
/** Dark glass with a soft glow behind it, the same as Frosty's own buttons. */
const glass = (inside, glow = S.look.accent, k = .3) => `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="144" height="144" viewBox="0 0 144 144"><defs><linearGradient id="b" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#232a3d"/><stop offset="1" stop-color="#10141f"/></linearGradient><radialGradient id="g" cx="0.5" cy="0.1" r="0.9"><stop offset="0" stop-color="${glow}" stop-opacity="${k}"/><stop offset="1" stop-color="${glow}" stop-opacity="0"/></radialGradient><linearGradient id="d" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#080b13" stop-opacity="0"/><stop offset="0.45" stop-color="#080b13" stop-opacity="0.72"/><stop offset="1" stop-color="#080b13" stop-opacity="0.94"/></linearGradient></defs><rect width="144" height="144" fill="url(#b)"/><rect width="144" height="144" fill="url(#g)"/>${inside}</svg>`;
const bar = (v, y, color) => `<rect x="22" y="${y}" width="100" height="8" rx="4" fill="#ffffff" fill-opacity="0.14"/>` + (v > 0 ? `<rect x="22" y="${y}" width="${Math.max(8, v)}" height="8" rx="4" fill="${color}"/>` : "");
const simple = (ico, name, color = S.look.accent) => glass(icon(ico, 72, 60, 62, color) + text(name, 124, 21));
const PAGES = { games: "Games", start: "Apps", search: "Search", files: "Files", tasks: "Tasks", settings: "Settings", mixer: "Mixer" };
const DOES = { cleanup: "Clean up", surprise: "Surprise", output: "Output", lock: "Lock", sleep: "Sleep" };
const STATS = { cpu: "CPU", ram: "Memory", gpu: "Graphics", net: "Down" };
const hours = s => (s >= 3600 ? (s / 3600 >= 10 ? Math.round(s / 3600) : (s / 3600).toFixed(1)) + " h" : s >= 60 ? Math.round(s / 60) + " min" : "New");
const speed = n => (n >= 1e9 ? (n / 1e9).toFixed(1) + " GB" : n >= 1e6 ? (n / 1e6).toFixed(n >= 1e7 ? 0 : 1) + " MB" : Math.round(n / 1e3) + " KB");
function graph(l, max, color) {
  if (l.length < 2) return "";
  const p = l.map((v, i) => `${(144 - (l.length - 1 - i) * 144 / 23).toFixed(1)} ${(140 - Math.min(1, v / max) * 58).toFixed(1)}`);
  return `<path d="M${144 - (l.length - 1) * 144 / 23} 144L${p.join("L")}L144 144Z" fill="${color}" fill-opacity="0.2"/><path d="M${p.join("L")}" fill="none" stroke="${color}" stroke-width="3" stroke-linejoin="round"/>`;
}
/** The app, or whatever's playing, that a volume key stands for. */
function source(key) {
  const m = S.mixer;
  if (!m) return null;
  if (key === "master" || !key) return m.master && { key: "master", name: "Volume", ...m.master };
  if (key === "mic") return m.mic && { key: "mic", name: "Mic", ...m.mic };
  if (key.startsWith("playing:")) return m.apps.filter(a => a.can).sort((a, b) => b.playing - a.playing)[+key.slice(8)] || null;
  return m.apps.find(a => a.key === key) || null;
}
const game = s => (s.pick === "id" ? [...(S.games?.recent || []), ...(S.games?.favs || [])].find(g => g.id === s.id) || (s.id && { id: s.id, name: s.name || "Game", secs: 0, cover: true }) : (s.pick === "fav" ? S.games?.favs : S.games?.recent)?.[+s.n || 0]) || null;
const volIcon = a => (a.key === "mic" ? "mic" : a.muted ? "mute" : "vol");

const DRAW = {
  open: s => simple(s.page === "files" ? "files" : s.page || "games", PAGES[s.page] || "Games"),
  do: s => (s.what === "output" ? glass(icon("output", 72, 56, 58, S.look.accent) + text(cut((S.mixer?.outs?.find(o => o.on)?.name || "Output").replace(/\s*\(.*/, ""), 12), 122, 19)) : simple(s.what || "cleanup", DOES[s.what] || "Clean up")),
  stat(s) {
    const k = s.what || "cpu", v = S.vitals?.[k === "net" ? "down" : k], hot = k !== "net" && v >= 85, c = hot ? S.look.warm : S.look.accent;
    return glass(graph(hist[k], k === "net" ? Math.max(...hist.net, 1e5) : 100, c) + text(STATS[k], 34, 20, "#aeb9d2") + text(v == null ? "–" : k === "net" ? speed(v) : v + "%", 74, k === "net" ? 31 : 40, hot ? S.look.warm : "#eef3ff"), c, .16);
  },
  media(s) {
    const w = s.what || "now", m = S.media?.now;
    if (w === "next" || w === "prev") return simple(w, w === "next" ? "Next" : "Back", m ? S.look.accent : "#5d6880");
    const art = m && pic("art"), ico = m?.playing ? "pause" : "play";
    if (w === "toggle" || !m) return simple(m ? ico : "note", m ? (m.playing ? "Pause" : "Play") : "Nothing on", m ? S.look.accent : "#5d6880");
    return glass((art ? `<image x="0" y="0" width="144" height="144" preserveAspectRatio="xMidYMid slice" xlink:href="${art}"/><rect y="56" width="144" height="88" fill="url(#d)"/>` : icon("note", 72, 54, 58, S.look.accent)) + `<circle cx="25" cy="25" r="17" fill="#080b13" fill-opacity="0.6"/>` + icon(ico, 25, 25, 22, "#ffffff", 2.4) + text(cut(m.title || "Playing", 14), 116, 17) + text(cut(m.artist || "", 16), 134, 14, "#c3cde2", 72, 400));
  },
  volume(s) {
    const a = source(s.key), key = s.key || "master";
    if (!a) return simple("vol", key.startsWith("playing:") ? "Quiet" : cut(s.name || "Not playing", 12), "#5d6880");
    const art = a.key.startsWith("app:") && pic(a.key), c = a.muted ? "#5d6880" : S.look.accent;
    if (s.press === "up" || s.press === "down") return glass((art ? `<image x="46" y="18" width="52" height="52" xlink:href="${art}"/>` : icon(volIcon(a), 72, 44, 50, c)) + text(s.press === "up" ? "+" : "−", 104, 44, S.look.accent) + text(a.vol + "%", 130, 18, "#aeb9d2"));
    return glass((art ? `<image x="44" y="14" width="56" height="56" xlink:href="${art}"${a.muted ? ' opacity="0.35"' : ""}/>` : icon(volIcon(a), 72, 42, 52, c)) + text(cut(a.name, 12), 92, 18) + bar(a.muted ? 0 : a.vol, 104, c) + text(a.muted ? "Muted" : a.vol + "%" + (a.eq === "on" ? "  EQ" : ""), 132, 16, "#aeb9d2"));
  },
  game(s) {
    const g = game(s);
    if (!g) return simple("games", "Play one", "#5d6880");
    const art = g.cover && pic("game:" + g.id), on = S.games?.playing?.some(p => p.id === g.id);
    return glass((art ? `<image x="0" y="0" width="144" height="144" preserveAspectRatio="xMidYMid slice" xlink:href="${art}"/><rect y="56" width="144" height="88" fill="url(#d)"/>` : icon("games", 72, 50, 58, S.look.accent)) + text(cut(g.name, 13), 114, 17) + text(on ? "Playing" : hours(g.secs), 133, 15, on ? S.look.accent : "#c3cde2", 72, 400));
  },
};

// ---------- the key that fills itself in ----------
const o = page => ["open", { page }], v = (key, press = "mute") => ["volume", { key, press }], G = n => ["game", { pick: "recent", n }], M = what => ["media", { what }], T = what => ["stat", { what }], D = what => ["do", { what }];
const TOP = [o("games"), o("start"), o("mixer"), D("cleanup"), o("search"), o("files"), o("tasks"), o("settings"), D("surprise")], END = [M("prev"), M("now"), M("next"), v("master"), T("cpu"), T("gpu"), T("ram"), D("output"), v("mic")];
/** What each key becomes on a Stream Deck this size. */
function plan(cols, rows) {
  if (rows === 1) return [cols <= 3 ? [M("prev"), M("toggle"), M("next")] : TOP.slice(0, cols)];
  if (cols === 3) return [[o("games"), o("mixer"), M("now")], [G(0), v("master"), D("cleanup")]];
  if (cols === 4) return [TOP.slice(0, 4), [G(0), G(1), M("now"), v("master")]];
  if (cols > 9) return [[...TOP.slice(0, 8), ...Array.from({ length: cols - 8 }, (_, i) => G(i))], [...END, ...Array.from({ length: Math.max(0, cols - END.length) }, (_, i) => v("playing:" + i))]];
  const games = Array.from({ length: cols }, (_, i) => G(i)), apps = Array.from({ length: cols }, (_, i) => v("playing:" + i));
  return [TOP.slice(0, cols), games, ...(rows > 3 ? [apps] : []), END.slice(0, cols)].slice(0, rows);
}
const SIZES = { classic: [5, 3], mini: [3, 2], xl: [8, 4], plus: [4, 2], plusxl: [9, 4], neo: [4, 2], pedal: [3, 1], studio: [16, 2] };
function become(k) {
  if (k.action !== "smart") return [k.action, k.settings];
  if (k.dial) return v(["master", "playing:0", "playing:1", "mic", "playing:2", "playing:3"][k.at.column] || "master");
  const d = devices.get(k.device), [cols, rows] = SIZES[S.look.model] || (d ? [d.columns, d.rows] : [5, 3]);
  return plan(cols, rows)[k.at.row]?.[k.at.column] || o("games");
}

// ---------- drawing and pressing ----------
const keys = new Map(), devices = new Map();
function strip(action, s) {
  if (action === "stat") { const k = s.what || "cpu", v = S.vitals?.[k === "net" ? "down" : k] ?? 0; return { title: STATS[k], value: k === "net" ? speed(v) : v + "%", indicator: k === "net" ? Math.min(100, v / Math.max(...hist.net, 1e5) * 100) : v, icon: k }; }
  const m = S.media?.now, a = source(action === "volume" ? s.key : "master");
  if (action === "media") return { title: m ? cut(m.title || "Playing", 20) : "Nothing playing", value: (a?.vol ?? 0) + "%", indicator: a?.vol ?? 0, icon: m?.playing ? "pause" : "play" };
  return { title: a ? cut(a.name, 20) : "Not playing", value: a ? (a.muted ? "Muted" : a.vol + "%") : "", indicator: a && !a.muted ? a.vol : 0, icon: a ? volIcon(a) : "vol" };
}
const uri = svg => "data:image/svg+xml;charset=utf8," + encodeURIComponent(svg);
function draw(ctx) {
  const k = keys.get(ctx);
  if (!k) return;
  const [action, s] = become(k);
  if (k.dial) {
    const f = linked ? strip(action, s) : { title: "Frosty is closed", value: "", indicator: 0, icon: "frost" }, was = JSON.stringify(f);
    if (was === k.was) return;
    k.was = was;
    return sd({ event: "setFeedback", context: ctx, payload: { title: f.title, value: f.value, indicator: { value: Math.round(f.indicator) }, icon: uri(`<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 48 48">${icon(f.icon, 24, 24, 40, S.look.accent)}</svg>`) } });
  }
  const svg = linked ? DRAW[action]?.(s) : glass(icon("frost", 72, 58, 56, "#5d6880") + text(exe ? "Open Frosty" : "Frosty is off", 122, 18, "#8b96ad"), "#5d6880", .1);
  if (!svg || svg === k.was) return;
  k.was = svg;
  sd({ event: "setImage", context: ctx, payload: { image: uri(svg), target: 0 } });
}
let queued = null;
/** A burst of news is one drawing. */
function drawAll() { queued ??= setTimeout(() => { queued = null; for (const c of keys.keys()) draw(c); }, 40); }

function push(ctx, k) {
  const [action, s] = become(k);
  if (!linked) {
    if (exe) { try { spawn(exe, [], { detached: true, stdio: "ignore" }).on("error", () => sd({ event: "showAlert", context: ctx })).unref(); return; } catch { /* moved */ } }
    return sd({ event: "showAlert", context: ctx });
  }
  const no = () => sd({ event: "showAlert", context: ctx });
  if (action === "open") return tell({ do: "open", page: s.page || "games" });
  if (action === "do") return tell(s.what === "output" ? { do: "output" } : ["lock", "sleep"].includes(s.what) ? { do: "power", what: s.what } : { do: s.what || "cleanup" });
  if (action === "stat") return tell({ do: "open", page: "tasks" });
  if (action === "media") return S.media?.now ? tell({ do: "media", what: ["next", "prev"].includes(s.what) ? s.what : "toggle" }) : no();
  if (action === "game") { const g = game(s); return g ? tell({ do: "game", id: g.id }) : no(); }
  if (action === "volume") {
    const a = source(s.key);
    if (!a) return no();
    const step = +s.step || 5;
    if (s.press === "up" || s.press === "down") return tell({ do: "vol", key: a.key, by: s.press === "up" ? step : -step });
    if (s.press === "eq") return a.can ? tell({ do: "eq", key: a.key }) : no();
    if (s.press === "mixer") return tell({ do: "open", page: "mixer" });
    tell({ do: "mute", key: a.key });
  }
}
const EV = {
  willAppear(m) {
    const action = m.action.slice(ID.length);
    keys.set(m.context, { action, settings: m.payload.settings || {}, at: m.payload.coordinates || { column: 0, row: 0 }, device: m.device, dial: m.payload.controller === "Encoder", was: null });
    draw(m.context);
  },
  willDisappear: m => keys.delete(m.context),
  didReceiveSettings(m) { const k = keys.get(m.context); if (k) { k.settings = m.payload.settings || {}; k.was = null; draw(m.context); } },
  keyDown(m) {
    const k = keys.get(m.context);
    if (!k) return;
    push(m.context, k);
    // Holding + or − keeps going.
    const [a, s] = become(k);
    clearInterval(k.hold);
    if (linked && a === "volume" && (s.press === "up" || s.press === "down")) k.wait = setTimeout(() => { k.hold = setInterval(() => push(m.context, k), 120); }, 420);
  },
  keyUp(m) { const k = keys.get(m.context); if (k) { clearTimeout(k.wait); clearInterval(k.hold); } },
  dialRotate(m) {
    const k = keys.get(m.context), [action, s] = k ? become(k) : [];
    if (!k || !linked || action === "stat") return;
    const a = source(action === "volume" ? s.key : "master");
    if (a) tell({ do: "vol", key: a.key, by: m.payload.ticks * (m.payload.pressed ? 1 : +s.step || 2) });
  },
  dialDown(m) {
    const k = keys.get(m.context), [action, s] = k ? become(k) : [];
    if (!k) return;
    if (action === "volume" && linked) { const a = source(s.key); return a && tell({ do: "mute", key: a.key }); }
    push(m.context, k);
  },
  touchTap: () => tell({ do: "open", page: "mixer" }),
  deviceDidConnect(m) { addDevice(m.device, m.deviceInfo); tell({ do: "hello", devices: [...devices.values()] }); drawAll(); },
  deviceDidDisconnect(m) { devices.delete(m.device); tell({ do: "hello", devices: [...devices.values()] }); },
  didReceiveGlobalSettings(m) { exe ||= m.payload.settings?.exe || ""; drawAll(); },
  sendToPlugin(m) {
    if (m.payload?.ask !== "lists") return;
    const k = keys.get(m.context), g = l => (l || []).map(({ id, name }) => ({ id, name }));
    sd({ event: "sendToPropertyInspector", action: m.action, context: m.context, payload: { linked, accent: S.look.accent, recent: g(S.games?.recent), favs: g(S.games?.favs), apps: (S.mixer?.apps || []).map(({ key, name, can }) => ({ key, name, can })), now: k ? become(k) : null } });
  },
};
const KINDS = ["Stream Deck", "Stream Deck Mini", "Stream Deck XL", "Stream Deck Mobile", "Corsair keyboard", "Stream Deck Pedal", "Corsair Voyager", "Stream Deck +", "SCUF controller", "Stream Deck Neo", "Stream Deck Studio", "Virtual Stream Deck", "Galleon keyboard", "Stream Deck + XL"];
const addDevice = (id, d) => devices.set(id, { id, name: d.name || KINDS[d.type] || "Stream Deck", kind: KINDS[d.type] || "Stream Deck", type: d.type, columns: d.size?.columns || 5, rows: d.size?.rows || 3 });

// ---------- Elgato's connection ----------
// A small WebSocket client, so the plugin needs nothing installed.
let sock = null, uuid = "";
function sd(m) {
  if (!sock) return;
  const b = Buffer.from(JSON.stringify(m)), mask = crypto.randomBytes(4);
  const head = b.length < 126 ? Buffer.from([0x81, 0x80 | b.length]) : b.length < 65536 ? Buffer.from([0x81, 0xfe, b.length >> 8, b.length & 255]) : Buffer.concat([Buffer.from([0x81, 0xff, 0, 0, 0, 0]), (() => { const n = Buffer.alloc(4); n.writeUInt32BE(b.length); return n; })()]);
  for (let i = 0; i < b.length; i++) b[i] ^= mask[i & 3];
  sock.write(Buffer.concat([head, mask, b]));
}
function frames(s, first, onText) {
  let buf = first, parts = [];
  const read = () => {
    while (buf.length >= 2) {
      const op = buf[0] & 15, fin = buf[0] & 128;
      let n = buf[1] & 127, at = 2;
      if (n === 126) { if (buf.length < 4) return; n = buf.readUInt16BE(2); at = 4; }
      else if (n === 127) { if (buf.length < 10) return; n = Number(buf.readBigUInt64BE(2)); at = 10; }
      if (buf.length < at + n) return;
      const d = buf.subarray(at, at + n);
      buf = buf.subarray(at + n);
      if (op === 8) return process.exit(0);
      if (op === 9) { const mask = Buffer.alloc(4), h = Buffer.from([0x8a, 0x80 | d.length]); s.write(Buffer.concat([h, mask, d])); continue; }
      if (op === 10) continue;
      parts.push(d);
      if (fin) { const t = Buffer.concat(parts).toString("utf8"); parts = []; onText(t); }
    }
  };
  s.on("data", d => { buf = Buffer.concat([buf, d]); read(); });
  read();
}
function main() {
  const a = {};
  for (let i = 2; i < process.argv.length; i += 2) a[process.argv[i].replace(/^-+/, "")] = process.argv[i + 1];
  uuid = a.pluginUUID;
  try { for (const d of JSON.parse(a.info || "{}").devices || []) addDevice(d.id, d); } catch { /* they say hello later too */ }
  const r = http.request({ host: "127.0.0.1", port: +a.port, headers: { Connection: "Upgrade", Upgrade: "websocket", "Sec-WebSocket-Version": 13, "Sec-WebSocket-Key": crypto.randomBytes(16).toString("base64") } });
  r.on("error", () => process.exit(1));
  r.on("upgrade", (_, s, head) => {
    sock = s;
    s.on("close", () => process.exit(0));
    s.on("error", () => process.exit(0));
    sd({ event: a.registerEvent, uuid });
    sd({ event: "getGlobalSettings", context: uuid });
    frames(s, head, t => { let m; try { m = JSON.parse(t); } catch { return; } EV[m.event]?.(m); });
    link();
  });
  r.end();
}
if (require.main === module) main();
else module.exports = { plan, become, DRAW, S, hist, pics, SIZES, glass, hear, keys, devices };
