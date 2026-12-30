"use strict";
// Pop-outs: Frosty menu, system tray, a dock app's windows, and everything on right-click.
let turn = 0, trayGrid = null, panelVitals = null;
const shut = () => invoke("close_panel");
const row = (icon, text, fn) => button("row", text, () => { shut(); fn(); }, svg(icon), el("span", "", text));
const tile = (icon, text, fn) => button("tile", text, () => { shut(); fn(); }, svg(icon), el("span", "", text));

function trayIcons(list) {
  // Keep each button and only change what's new: apps update their icons all the time,
  // and swapping a button mid-click would lose the click.
  const old = new Map([...trayGrid.children].map(b => [b.tray, b]));
  const kids = list.map(i => {
    const have = old.get(i.id);
    if (have) {
      if (have.firstChild.src !== i.png) have.firstChild.src = i.png;
      if (have.title !== i.tip) have.title = i.tip;
      return have;
    }
    const img = el("img");
    img.src = i.png; img.alt = ""; img.draggable = false;
    const b = label(el("button", "ti", img), i.tip || "Tray icon");
    b.title = i.tip;
    b.tray = i.id;
    const click = button => invoke("tray_click", { id: i.id, button });
    b.onclick = () => click("left");
    b.ondblclick = () => click("double");
    b.oncontextmenu = () => click("right");
    return b;
  });
  if (kids.length !== trayGrid.children.length || kids.some((k, n) => k !== trayGrid.children[n])) trayGrid.replaceChildren(...kids);
  trayGrid.hidden = !list.length;
}
function toggle(icon, name, sub, on, fn, more) {
  const s = el("small", "", sub);
  const b = button("toggle" + (on ? " on" : ""), name, async () => {
    if (on == null) return more();
    const want = !b.classList.contains("on");
    b.classList.toggle("on", want);
    b.setAttribute("aria-pressed", want);
    if (!(await fn(want))) { b.classList.toggle("on", !want); shut(); more(); }
  }, icon, el("span", "", el("em", "", name), s));
  b.setAttribute("aria-pressed", !!on);
  b.oncontextmenu = () => { shut(); more(); };
  b.sub = s;
  return b;
}
/** Sends only the newest value while a slider moves, and says when it's let go. */
function eased(send) {
  let busy = false, next = null;
  return async (value, keep) => {
    next = [value, keep || next?.[1]];
    if (busy) return;
    busy = true;
    while (next) { const n = next; next = null; await send(...n).catch(() => {}); }
    busy = false;
  };
}
const COLORS = ["#a9d8ff", "#7c9cff", "#b08cff", "#ff8fc7", "#ff7d7d", "#ffb072", "#ffd76a", "#86e0a3", "#6fdcd6"];
const hueHex = h => {
  const f = n => { const k = (n + h / 30) % 12; return Math.round(255 * (.72 - .28 * Math.max(-1, Math.min(k - 3, 9 - k, 1)))).toString(16).padStart(2, "0"); };
  return "#" + f(0) + f(8) + f(4);
};
/** Preset dots plus a slider for any other color. Null means back to normal. */
function colors(current, set) {
  const send = eased(set), dots = el("div", "dots"), hue = label(el("input", "hue"), "Any color");
  const mark = c => [...dots.children].forEach(d => d.setAttribute("aria-pressed", (d.color || null) === (c || null)));
  for (const c of [null, ...COLORS]) {
    const d = button("cdot" + (c ? "" : " none"), c ? "Color " + c : "Normal color", () => { mark(c); send(c, true); });
    d.color = c;
    if (c) d.style.background = c;
    dots.append(d);
  }
  hue.type = "range"; hue.min = 0; hue.max = 359; hue.value = 205;
  hue.oninput = () => { const c = hueHex(+hue.value); mark("?"); send(c, false); };
  hue.onchange = () => send(hueHex(+hue.value), true);
  mark(current);
  return el("div", "colors", dots, hue);
}
function choice(options, current, set) {
  const box = el("div", "choice");
  for (const [v, t] of options) {
    const b = button("", t, () => { [...box.children].forEach(x => x.setAttribute("aria-pressed", x === b)); set(v); }, t);
    b.setAttribute("aria-pressed", v === current);
    box.append(b);
  }
  return box;
}
function flip(icon, text, on, set) {
  const b = button("row flip", text, () => { on = !on; b.setAttribute("aria-pressed", on); set(on); }, svg(icon), el("span", "", text), el("i", "knob"));
  b.setAttribute("aria-pressed", on);
  return b;
}
const SIZES = [["s", "Small"], ["m", "Medium"], ["l", "Large"]];
const FITS = [["fill", "Fill"], ["inset", "Inset"], ["bare", "Picture only"]];
/** The one size setting for the desktop. The slider in Settings and this one are the same. */
const ICON_RANGE = [48, 200, 4];
const tint = (t, c) => { c ? t.style.setProperty("--c", c) : t.style.removeProperty("--c"); t.classList.toggle("tinted", !!c); };
const option = (name, value, keep = true) => invoke("set_option", { name, value, keep });

/** One button: checks, and if there's a newer Frosty, gets it, closes, installs and reopens. */
let updateView = null;
function updates(s) {
  const text = el("span"), side = el("small"), bar = el("i", "fill"), more = el("p", "say");
  const b = button("row update", "Check for updates", () => invoke("update_now"), svg("update"), text, side, bar);
  let was = null;
  updateView = s => {
    const busy = s.step === "busy";
    text.textContent = busy ? s.text : s.step === "ready" ? "Update and restart Frosty" : s.step === "bad" ? "Try updating again" : "Check for updates";
    side.textContent = busy ? (s.pct == null ? "" : s.pct + "%") : s.version;
    bar.style.transform = `scaleX(${busy ? (s.pct ?? 0) / 100 : 0})`;
    b.disabled = busy;
    b.classList.toggle("getting", busy);
    b.setAttribute("aria-label", text.textContent);
    const line = busy || s.step === "idle" ? "" : s.text;
    more.textContent = line; more.hidden = !line;
    more.classList.toggle("fine", s.step !== "bad");
    if (was !== null && line !== was) refit();
    was = line;
  };
  updateView(s);
  return [b, more];
}

const PANELS = {
  // Right-click on a tile, or on a real file in Files.
  async item(p) {
    const renaming = p.id.startsWith("rename:"), path = renaming ? p.id.slice(7) : p.id;
    const it = await invoke("item_info", { path });
    if (!it) return null;
    if (it.type === "widget") return widgetMenu(it, path);
    const box = it.type === "folder", say = el("p", "say");
    say.hidden = true;
    const fail = e => { say.textContent = e; say.hidden = false; refit(); };
    const name = label(el("input", "rename"), "Name");
    name.type = "text"; name.value = it.stem; name.spellcheck = false; name.readOnly = !renaming; name.maxLength = it.ours ? 80 : 200;
    const edit = () => { name.readOnly = false; name.focus(); name.select(); };
    name.ondblclick = edit;
    name.onkeydown = async e => {
      if (e.key === "Escape" && !name.readOnly) { e.stopPropagation(); name.value = it.stem; name.readOnly = true; say.hidden = true; name.blur(); }
      if (e.key !== "Enter" || name.readOnly) return;
      if (name.value.trim() === it.stem) return shut();
      try { await invoke("rename_item", { path, name: name.value }); shut(); } catch (err) { fail(err); }
    };
    const look = (what, value) => invoke("set_look", { path, what, value });
    const face = newTile(it), own = it.size !== "m" || it.fit;
    const what = box ? (it.count === 1 ? "1 item inside" : `${it.count} items inside`) : it.missing ? "Moved or deleted" : it.type === "app" ? "App"
      : it.kind === "folder" ? "Folder" : it.ext ? it.ext.slice(1).toUpperCase() + " file" : "File";
    // Tiles are only links, so taking one off is harmless. Real files get the stronger words.
    const [verb, sure] = !it.ours ? ["Delete", "Move to Recycle Bin?"] : ["Remove", box && it.count ? `Remove it and the ${it.count} inside?` : null];
    const del = button("row", verb, () => {
      if (sure && !del.classList.contains("sure")) { del.classList.add("sure"); $("span", del).textContent = sure; return; }
      shut();
      sound("gone");
      invoke("delete_item", { path });
    }, svg(it.ours ? "x" : "trash"), el("span", "", verb), it.ours && !box && el("small", "", it.type === "app" ? "Stays installed" : "Your file stays"));
    if (renaming) focusNext = edit;
    return [
      el("header", "slim", face, el("div", "names", name, el("small", "", renaming ? "Press Enter to save" : what))),
      say,
      row(it.kind === "folder" ? "folder" : "play", "Open", () => openItem(it)),
      button("row", "Rename", edit, svg("pen"), el("span", "", "Rename")),
      row("image", "Change picture", () => invoke("pick_icon", { path })),
      it.custom && row("undo", "Use the normal picture", () => look("icon", null)),
      el("h3", "", "Color"),
      colors(it.color, c => { tint(face, c); return look("color", c); }),
      el("h3", "", "Size"),
      choice(SIZES, it.size, v => { it.size = v; dressTile(face, it); return look("size", v); }),
      el("h3", "", it.kind === "folder" && !it.custom ? "Button" : "Picture"),
      choice(it.kind === "folder" && !it.custom ? [["fill", "On glass"], ["bare", "Folder only"]] : FITS, it.kind === "folder" && !it.custom && fitOf(it) === "inset" ? "fill" : fitOf(it), v => { it.fit = v; dressTile(face, it); return look("fit", v); }),
      it.ours && own && row("undo", "Match the others", async () => { await look("size", "m"); look("fit", null); }),
      el("div", "gap"),
      it.ours && it.parent !== "frosty:" && row("move", "Move to the desktop", () => invoke("tile_move", { path, parent: "frosty:" })),
      it.type !== "folder" && it.type !== "app" && !it.missing && row("search", "Show in Explorer", () => invoke("show_item", { path })),
      del,
    ];
  },
  // Right-click on empty space: the desktop, a Frosty folder, or a real folder in Files.
  desk(p) {
    const next = kind => invoke("open_panel", { kind, id: p.id, x: 0 });
    if (!isOurs(p.id)) return [
      button("row", "New folder", async () => {
        const path = await invoke("new_folder", { dir: p.id });
        invoke("open_panel", { kind: "item", id: "rename:" + path, x: 0 });
      }, svg("plus"), el("span", "", "New folder")),
      row("search", "Show in Explorer", () => invoke("show_item", { path: p.id })),
    ];
    const sub = el("div", "sub",
      button("row", "Apps", () => next("apps"), svg("apps"), el("span", "", "Apps")),
      row("file", "File", () => invoke("tile_files", { parent: p.id, folders: false })),
      row("folder", "Folder", () => invoke("tile_files", { parent: p.id, folders: true })));
    const add = button("row more", "Add", () => {
      sub.hidden = !sub.hidden;
      add.setAttribute("aria-expanded", !sub.hidden);
      refit();
    }, svg("plus"), el("span", "", "Add"), svg("chev"));
    const inside = p.id !== "frosty:";
    sub.hidden = !inside; // inside a folder, adding is what you came for
    add.setAttribute("aria-expanded", inside);
    const make = button("row", "Create folder", () => next("create"), svg("folder"), el("span", "", "Create folder"));
    if (inside) return [add, sub, make];
    const size = label(el("input"), "Icon size"), out = el("output"), send = eased((v, keep) => option("icon_size", v, !!keep));
    size.type = "range"; [size.min, size.max, size.step] = ICON_RANGE; size.value = cfg.desktop.icon_size;
    const paint = () => { out.textContent = size.value; size.style.setProperty("--v", (size.value - size.min) / (size.max - size.min)); };
    size.oninput = () => { paint(); send(+size.value, false); };
    size.onchange = () => send(+size.value, true);
    paint();
    return [
      make, add, sub,
      button("row", "Add a widget", () => next("widgets"), svg("grid"), el("span", "", "Add a widget")),
      el("h3", "", "Size of every icon"),
      el("div", "vol", size, out),
      el("h3", "", "Theme color"),
      colors(cfg.accent, (c, keep) => option("accent", c, !!keep)),
      el("div", "gap"),
      flip("tag", "Show names", cfg.desktop.labels, v => option("labels", v)),
      flip("tap", "Open with one click", cfg.desktop.one_click, v => option("one_click", v)),
      row("sort", "Tidy up", () => invoke("tidy")),
    ];
  },
  // Small things that work right on the desktop, each shown as it really looks.
  widgets() {
    sheetWide = 616;
    return [
      el("header", "slim", svg("grid"), el("h2", "", "Add a widget")),
      widgetGallery(k => { shut(); invoke("widget_add", { kind: k }); sound("make"); }),
      el("p", "say note", "Drag it anywhere. Right-click it for its size, color and choices."),
    ];
  },
  // A widget you can type in, opened right over it.
  async edit(p) {
    const it = await invoke("item_info", { path: p.id });
    return it && editWidget(it, p.size);
  },
  // Create folder: name, size and color, with the tile changing as you choose.
  create(p) {
    const it = { path: "", name: "New folder", kind: "folder", size: "m", color: null, custom: false, icon: "", fit: null };
    const face = newTile(it), say = el("p", "say"), name = label(el("input", "rename"), "Folder name");
    say.hidden = true;
    name.type = "text"; name.placeholder = "Folder name"; name.maxLength = 80; name.spellcheck = false;
    const make = async () => {
      if (!name.value.trim()) { say.textContent = "Give it a name first."; say.hidden = false; name.focus(); return refit(); }
      try { await invoke("tile_create", { parent: p.id, name: name.value, size: it.size, color: it.color, icon: it.pic, fit: it.fit }); sound("make"); shut(); }
      catch (e) { say.textContent = e; say.hidden = false; refit(); }
    };
    name.onkeydown = e => { if (e.key === "Enter") make(); };
    name.oninput = () => { if (!say.hidden) { say.hidden = true; refit(); } };
    focusNext = () => name.focus();
    // Your own picture instead of the folder, chosen before it's made.
    const off = button("round", "Remove the picture", () => { it.pic = null; it.custom = false; it.icon = ""; dressTile(face, it); pic(); }, svg("x"));
    const text = el("span"), add = button("chip", "Add a picture", async () => {
      let got;
      try { got = await invoke("choose_picture"); }
      catch (e) { say.textContent = e; say.hidden = false; return refit(); }
      if (!got) return;
      say.hidden = true;
      it.pic = got.name; it.custom = true; it.icon = "new:" + got.name;
      iconCache.set(it.icon, Promise.resolve(got.url));
      dressTile(face, it);
      pic();
      refit();
    }, svg("image"), text);
    const how = choice(FITS, fitOf(it), v => { it.fit = v; dressTile(face, it); });
    const pic = () => { text.textContent = it.pic ? "Change picture" : "Add a picture"; add.setAttribute("aria-label", text.textContent); off.hidden = how.hidden = !it.pic; };
    pic();
    return [
      el("div", "preview", face),
      name, say, el("div", "picrow", add, off), how,
      el("h3", "", "Size"),
      choice(SIZES, "m", v => { it.size = v; dressTile(face, it); }),
      el("h3", "", "Color"),
      colors(null, async c => { it.color = c; tint(face, c); }),
      el("div", "foot", button("chip", "Cancel", shut, "Cancel"), button("chip go", "Create folder", make, "Create")),
    ];
  },
  // Add > Apps: tick as many as you like.
  async apps(p) {
    const picked = new Set(), list = el("div", "pick"), find = label(el("input"), "Find an app");
    find.type = "text"; find.placeholder = "Find an app"; find.spellcheck = false;
    const go = button("chip go", "Add apps", async () => { if (!picked.size) return; shut(); invoke("tile_apps", { parent: p.id, ids: [...picked] }); }, "Add");
    const count = () => { go.textContent = picked.size > 1 ? `Add ${picked.size} apps` : "Add"; go.disabled = !picked.size; };
    const io = new IntersectionObserver(es => es.forEach(e => {
      if (!e.isIntersecting) return;
      io.unobserve(e.target);
      e.target.firstChild.replaceWith(appIcon(e.target.app.id, e.target.app.name));
    }), { root: list, rootMargin: "160px" });
    const fill = all => list.replaceChildren(...all.map(a => {
      const b = button("row", a.name, () => {
        picked.has(a.id) ? picked.delete(a.id) : picked.add(a.id);
        b.setAttribute("aria-pressed", picked.has(a.id));
        count();
      }, el("b", "ico", (a.name[0] || "?").toUpperCase()), el("span", "", a.name), el("i", "tick", svg("check")));
      b.app = a;
      b.setAttribute("aria-pressed", false);
      io.observe(b);
      return b;
    }));
    find.oninput = () => {
      const q = find.value.trim().toLowerCase();
      for (const b of list.children) if (b.app) b.hidden = !b.app.name.toLowerCase().includes(q);
    };
    find.onkeydown = e => { // Enter ticks the first match, so you can add without the mouse
      if (e.key !== "Enter") return;
      const first = [...list.children].find(b => b.app && !b.hidden);
      if (find.value.trim() && first) { first.click(); find.value = ""; find.oninput(); } else if (picked.size) go.click();
    };
    const load = async tries => {
      const all = await invoke("all_apps");
      if (all.length) return fill(all);
      list.replaceChildren(el("p", "say", tries ? "Finding your apps..." : "No apps were found."));
      if (tries) setTimeout(() => list.isConnected && load(tries - 1), 800);
    };
    await load(15);
    count();
    focusNext = () => find.focus();
    return [el("label", "filter wide", svg("search"), find), list, el("div", "foot", button("chip", "Cancel", shut, "Cancel"), go)];
  },
  menu: async p => [
    el("div", "tiles three",
      tile("apps", "Apps", () => invoke("open_stage", { page: "start" })),
      tile("search", "Search", () => invoke("open_stage", { page: "search" })),
      tile("pulse", "Tasks", () => invoke("open_stage", { page: "tasks" }))),
    row("pad", "Games", () => invoke("open_stage", { page: "games" })),
    row("folder", "Files", () => invoke("open_files", { path: "" })),
    row("gear", "Windows settings", () => act("settings")),
    el("h3", "", "Make it yours"),
    row("gear", "Settings", () => invoke("open_stage", { page: "settings" })),
    ...updates(await invoke("update_state")),
    el("div", "foot",
      button("chip", "Windows taskbar", () => { shut(); act("taskbar"); }, svg("bar"), el("span", "", p.taskbar ? "Hide taskbar" : "Show taskbar")),
      button("chip", "Close FrostyFE", () => { shut(); act("quit"); }, svg("power"), el("span", "", "Close Frosty"))),
  ],
  async tray() {
    const s = await invoke("tray_state");
    const vol = volume(), song = el("b"), artist = el("small"), play = button("round big", "Play or pause", () => invoke("media", { what: "toggle" }));
    const card = el("div", "card", el("span", "art", svg("note")), el("div", "who", song, artist),
      button("round", "Previous track", () => invoke("media", { what: "prev" }), svg("prev")), play,
      button("round", "Next track", () => invoke("media", { what: "next" }), svg("next")));
    const n0 = vitals?.net;
    const net = toggle(n0 ? netIcon(n0) : wifi(), s.wifi == null ? "Network" : "Wi-Fi", n0 ? netName(n0) : "", s.wifi ?? null,
      on => invoke("set_radio", { wifi: true, on }), () => act("network"));
    if (s.wifi == null) net.classList.toggle("on", n0?.kind !== "none");
    const bt = s.bluetooth != null && toggle(svg("bt"), "Bluetooth", s.bluetooth ? "On" : "Off", s.bluetooth,
      async on => { const ok = await invoke("set_radio", { wifi: false, on }); if (ok) bt.sub.textContent = on ? "On" : "Off"; return ok; }, () => act("bluetooth"));
    trayGrid = el("div", "icons");
    trayIcons(s.icons);
    panelVitals = () => {
      if (!vitals) return;
      vol.sync(vitals.volume);
      const m = vitals.media;
      card.hidden = !m;
      if (m) { song.textContent = m.title || "Playing"; artist.textContent = m.artist; play.replaceChildren(svg(m.playing ? "pause" : "play")); }
      net.sub.textContent = netName(vitals.net);
    };
    panelVitals();
    return [
      el("header", "", timeEl("h1", "", "time", "m"), timeEl("p", "", "date", "long"),
        s.battery && el("p", "", `Battery ${s.battery[0]}%${s.battery[1] ? ", charging" : ""}`)),
      el("div", "tiles", net, bt || button("toggle", "Sound settings", () => { shut(); act("sound"); }, svg("vol"), el("span", "", el("em", "", "Sound"), el("small", "", "Outputs")))),
      vol, button("row mixopen", "Volume mixer", () => invoke("open_panel", { kind: "mixer", id: null, x: 0 }), svg("mixer"), el("span", "", "Mixer and EQ"), svg("chev")), card, trayGrid,
      el("div", "foot",
        button("chip", "Notifications", () => { shut(); act("notifications"); }, svg("bell"), el("span", "", "Notifications")),
        button("chip", "Settings", () => { shut(); act("settings"); }, svg("gear"), el("span", "", "Windows settings"))),
    ];
  },
  app(p) {
    const it = apps.items.find(i => i.id === p.id);
    if (!it) return null;
    return [
      el("header", "slim", appIcon(it.id, it.name), el("h2", "", it.name)),
      ...it.windows.map(w => {
        const x = button("round", "Close window", e => { e.stopPropagation(); shut(); invoke("close_window", { hwnd: w.hwnd }); }, svg("x"));
        const r = el("div", "row", el("span", "", w.title), x);
        r.onclick = () => { shut(); invoke("focus_window", { hwnd: w.hwnd }); };
        return r;
      }),
      row("plus", it.windows.length ? "New window" : "Open", () => invoke("launch_app", { id: it.id })),
    ];
  },
};
let focusNext = null;
/** The menu grew (an error line): ask for more room. */
async function refit() {
  const s = $("#sheet");
  if (!s) return; // on the Settings page, which has all the room it needs
  glassTo(await invoke("measure_panel", { turn, w: s.offsetWidth, h: s.offsetHeight }), true);
}
// Frosted backing. The app sends the colors just outside the panel, several times a second;
// blending them inward gives a soft blur that keeps moving with your wallpaper.
const glass = { now: null, want: null, raf: 0 };
function glassTo(ring, jump) {
  if (!ring?.length) return;
  glass.want = ring;
  if (jump || !glass.now || glass.now.length !== ring.length) glass.now = Float32Array.from(ring);
  if (!glass.raf) glass.raf = requestAnimationFrame(glassStep);
  if (jump) paintGlass();
}
function glassStep() {
  glass.raf = 0;
  let far = 0;
  for (let i = 0; i < glass.want.length; i++) {
    const d = glass.want[i] - glass.now[i];
    glass.now[i] += d * .16;
    far = Math.max(far, Math.abs(d));
  }
  paintGlass();
  if (far > .8) glass.raf = requestAnimationFrame(glassStep);
}
function paintGlass() {
  const c = $(".behind canvas"), S = 18, g = c.getContext("2d");
  if (c.width !== S) c.width = c.height = S;
  const img = g.createImageData(S, S), r = glass.now, n = r.length / 12;
  const at = (side, t, k) => { // side: 0 top, 1 bottom, 2 left, 3 right
    const p = t * (n - 1), i = Math.min(Math.floor(p), n - 2), f = p - i, o = (side * n + i) * 3 + k;
    return r[o] * (1 - f) + r[o + 3] * f;
  };
  for (let y = 0; y < S; y++) for (let x = 0; x < S; x++) {
    const u = x / (S - 1), v = y / (S - 1), o = (y * S + x) * 4;
    for (let k = 0; k < 3; k++)
      img.data[o + k] = (1 - v) * at(0, u, k) + v * at(1, u, k) + (1 - u) * at(2, v, k) + u * at(3, v, k)
        - ((1 - u) * (1 - v) * at(0, 0, k) + u * (1 - v) * at(0, 1, k) + (1 - u) * v * at(1, 0, k) + u * v * at(1, 1, k));
    img.data[o + 3] = 255;
  }
  g.putImageData(img, 0, 0);
}
/** Right-click on a widget. */
function widgetMenu(it, path) {
  const look = (what, value) => { it[what] = value; return invoke("set_look", { path, what, value }); };
  const w = WIDGETS[it.widget] || { icon: "grid", name: it.name };
  let data = { ...(it.data || {}) };
  const set = patch => { data = JSON.parse(JSON.stringify({ ...data, ...patch })); return invoke("widget_save", { id: path, data }).catch(e => note("widget: " + e)); };
  const full = ["notes", "todo"].includes(it.widget) && JSON.stringify(it.data || {}).length > 12;
  const del = button("row", "Remove", () => {
    if (full && !del.classList.contains("sure")) { del.classList.add("sure"); $("span", del).textContent = "Remove it and what's in it?"; return; }
    shut();
    sound("gone");
    invoke("delete_item", { path });
  }, svg("x"), el("span", "", "Remove"));
  const face = el("i", "wdot", svg(w.icon));
  const paint = c => { c ? face.style.setProperty("--c", c) : face.style.removeProperty("--c"); };
  paint(it.color);
  return [
    el("header", "slim", face, el("div", "names", el("h2", "", w.name), el("small", "", w.tip || ""))),
    w.edit && button("row", "Open", () => invoke("open_panel", { kind: "edit", id: path, x: 0 }), svg("pen"), el("span", "", { calc: "Open with the keyboard", clock: "Choose a city", timer: "Set the time" }[it.widget] || "Edit")),
    ...(w.opts?.(data, set) || []),
    el("h3", "", "Size"), choice(SIZES, it.size, v => look("size", v)),
    el("h3", "", "Color"), colors(it.color, c => { paint(c); return look("color", c); }),
    el("div", "gap"), del,
  ];
}
/** How wide, and at least how tall, the next pop-out is. */
let sheetWide = 340, sheetTall = 0;
async function openPanel(p) {
  lastWords?.();
  turn = p.turn;
  focusNext = null;
  panelVitals = trayGrid = updateView = null;
  sheetWide = 340; sheetTall = 0; samples.clear();
  const kids = await PANELS[p.kind](p);
  if (!kids || turn !== p.turn) return;
  let sheet = $("#sheet");
  if (!sheet) {
    sheet = el("div", "", el("div", "behind", el("canvas")), el("div", "inner")); sheet.id = "sheet";
    view.replaceChildren(sheet);
    view.onmousedown = e => { if (e.target === view) shut(); };
  }
  document.documentElement.classList.remove("in", "leave");
  for (const e of ["bottom", "left", "right"]) document.documentElement.classList.toggle("from-" + e, p.from === e);
  const inner = $(".inner");
  sheet.style.width = sheetWide + "px";
  sheet.dataset.kind = p.kind;
  inner.style.maxHeight = p.max + "px";
  inner.style.minHeight = Math.min(p.max, sheetTall) + "px";
  inner.replaceChildren(...kids.filter(Boolean));
  [...inner.children].forEach((c, i) => c.style.setProperty("--i", i));
  tick();
  inner.scrollTop = 0;
  const around = await invoke("measure_panel", { turn: p.turn, w: sheet.offsetWidth, h: sheet.offsetHeight });
  if (turn !== p.turn) return;
  glassTo(around, true);
  await invoke("show_panel", { turn: p.turn });
  let done = false;
  const reveal = () => { if (!done) { done = true; document.documentElement.classList.add("in"); focusNext?.(); focusNext = null; } };
  requestAnimationFrame(reveal);
  setTimeout(reveal, 60);
  sound("open");
}
VIEWS.panel = { draw() {}, vitals() { panelVitals?.(); vitalsWidgets(); } };
if (kind === "panel") {
  me.listen("ring", e => glassTo(e.payload));
  me.listen("panel", e => openPanel(e.payload));
  me.listen("leave", () => { lastWords?.(); sound("close"); document.documentElement.classList.remove("in"); document.documentElement.classList.add("leave"); });
  me.listen("update", e => updateView?.(e.payload));
  me.listen("tray", async () => { if (trayGrid && document.documentElement.classList.contains("in")) { const l = await invoke("tray_icons"); if (trayGrid) trayIcons(l); } });
  addEventListener("keydown", e => { if (e.key === "Escape") shut(); });
}
