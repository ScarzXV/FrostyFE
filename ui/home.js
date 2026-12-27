"use strict";
// The desktop itself: a drifting background (or your wallpaper), and your files as tiles.
let blobs = [], bgTimer = 0;
function buildBg() {
  clearInterval(bgTimer);
  // With a live wallpaper, home is clear and the wallpaper does the work.
  document.documentElement.classList.toggle("clear", wallpaper);
  if (!geom || wallpaper) return bg.replaceChildren();
  const long = Math.max(geom.w, geom.h);
  blobs = theme.background.blobs.map((b, i) => {
    const size = b.size / 100 * long, e = el("i");
    Object.assign(e.style, {
      width: size + "px", height: size + "px",
      left: b.x / 100 * geom.w - size / 2 + "px", top: b.y / 100 * geom.h - size / 2 + "px",
      background: `radial-gradient(closest-side, ${b.color}, transparent)`,
    });
    return { e, i, r: b.drift / 100 * long, t: Math.max(b.seconds, 1) * 1000 };
  });
  bg.replaceChildren(...blobs.map(b => b.e));
  drawBg();
  if (theme.background.animate && !paused && !calm.matches)
    bgTimer = setInterval(drawBg, 1000 / Math.min(Math.max(theme.background.fps * ((theme.background.speed || 1) > 2 ? 2 : 1), 1), 60));
}
function drawBg() {
  const now = Date.now();
  for (const b of blobs) {
    const a = (now % b.t) / b.t * Math.PI * 2 + b.i * 1.7;
    b.e.style.transform = `translate(${(Math.cos(a) * b.r).toFixed(1)}px, ${(Math.sin(a) * b.r * .7).toFixed(1)}px)`;
  }
}

// ---------- tiles ----------
const desk = { tiles: new Map(), data: null, drag: null, ghost: null };
const spot = (c, r) => [desk.data.grid.left + c * desk.data.grid.cell_w, desk.data.grid.top + r * desk.data.grid.cell_h];
/** How much of the grid something takes up. */
const spread = (t, it) => { t.style.setProperty("--w", it.w * desk.data.grid.cell_w + "px"); t.style.setProperty("--h", it.h * desk.data.grid.cell_h + "px"); };
const moveTo = (t, x, y) => { t.style.setProperty("--x", x + "px"); t.style.setProperty("--y", y + "px"); };

function drawDesk() {
  const d = desk.data, root = document.documentElement.style;
  if (!d) return;
  root.setProperty("--tile", cfg.desktop.icon_size + "px");
  // A medium tile is two squares of the grid each way.
  root.setProperty("--cw", d.grid.cell_w * 2 + "px");
  root.setProperty("--ch", d.grid.cell_h * 2 + "px");
  document.documentElement.classList.toggle("nolabels", !cfg.desktop.labels);
  const live = new Set(d.items.map(i => i.path));
  for (const [p, t] of desk.tiles) if (!live.has(p)) {
    desk.tiles.delete(p);
    t.classList.add("gone");
    setTimeout(() => t.remove(), 220);
  }
  d.items.forEach((it, i) => {
    let t = desk.tiles.get(it.path);
    if (!t) {
      t = it.kind === "widget" ? newWidget(it) : newTile(it);
      t.style.setProperty("--i", Math.min(i, 24));
      desk.tiles.set(it.path, t);
      $("#desk").append(t);
      hold(t);
    } else it.kind === "widget" ? dressWidget(t, it) : dressTile(t, it);
    spread(t, it);
    if (desk.drag?.t === t && desk.drag.moving) return;
    t.classList.remove("drag", "sink");
    moveTo(t, ...spot(it.col, it.row));
  });
  $("#more").hidden = !d.extra;
  $("#more").textContent = `${d.extra} more tiles`;
  tellTiles();
}
/** Tells the app where the clickable things are. The space between belongs to the wallpaper. */
let tilesWere = "";
function tellTiles() {
  const out = desk.data.items.map(i => {
    const t = desk.tiles.get(i.path), [x, y] = spot(i.col, i.row);
    return [x, y, t.offsetWidth, t.offsetHeight];
  });
  for (const e of [$("#more"), $(".error")]) if (e && !e.hidden) {
    const r = e.getBoundingClientRect();
    out.push([r.left, r.top, r.width, r.height]);
  }
  if (out.join() !== tilesWere) { tilesWere = out.join(); invoke("home_boxes", { boxes: out }); }
}
/** Click, double-click, right-click and drag for one tile. */
function hold(t) {
  let last = 0;
  t.onpointerdown = e => {
    if (e.button !== 0 || (t.widget && e.target.closest("button, input"))) return;
    const [x, y] = spot(t.item.col, t.item.row);
    desk.drag = { t, id: e.pointerId, sx: e.clientX, sy: e.clientY, dx: e.clientX - x, dy: e.clientY - y, moving: false, busy: false, vx: 0, lx: e.clientX };
    t.setPointerCapture(e.pointerId);
    pick(t);
  };
  t.onpointermove = e => {
    const g = desk.drag;
    if (!g || g.t !== t) return;
    if (!g.moving) {
      if (Math.hypot(e.clientX - g.sx, e.clientY - g.sy) < 7) return;
      g.moving = true;
      sound("lift");
      t.classList.add("drag");
    }
    g.vx += (e.clientX - g.lx - g.vx) * .35;
    g.lx = e.clientX;
    moveTo(t, e.clientX - g.dx, e.clientY - g.dy);
    const most = t.widget ? 1.5 : 10; // something big barely needs to tip
    t.style.setProperty("--lean", Math.max(-most, Math.min(most, g.vx * (t.widget ? .1 : .6))).toFixed(1) + "deg");
    // The app works out the landing spot, since the mouse may be over another monitor.
    if (g.busy) return;
    g.busy = true;
    invoke("desk_drag", { path: t.item.path, dx: g.dx, dy: g.dy, done: false }).finally(() => { g.busy = false; });
  };
  const end = async (e, cancelled) => {
    const g = desk.drag;
    if (!g || g.t !== t) return;
    desk.drag = null;
    t.style.removeProperty("--lean");
    if (!g.moving) {
      if (cancelled) return;
      if (t.widget) return t.widget.click?.();
      const now = performance.now(), twice = now - last < 420;
      last = twice ? 0 : now;
      if (cfg.desktop.one_click || twice) { t.classList.add("opening"); setTimeout(() => t.classList.remove("opening"), 420); openItem(t.item, t); }
      return;
    }
    last = 0;
    if (cancelled) { ghost(null); return drawDesk(); }
    sound("drop");
    if (desk.ghost?.into) t.classList.add("sink");
    await invoke("desk_drag", { path: t.item.path, dx: g.dx, dy: g.dy, done: true }).catch(() => {});
    drawDesk(); // settles even if nothing changed
  };
  t.onpointerup = e => end(e, false);
  t.onpointercancel = e => end(e, true);
  t.oncontextmenu = e => { e.stopPropagation(); e.preventDefault(); pick(t); itemMenu(t.item); };
}
function pick(t) {
  for (const o of desk.tiles.values()) o.classList.toggle("sel", o === t);
}
/** Shows where a dragged tile will land, including one coming from another monitor. */
function ghost(g) {
  desk.ghost = g;
  const slot = $("#slot"), own = desk.drag?.moving;
  let f = $("#ghost");
  for (const [p, t] of desk.tiles) t.classList.toggle("take", !!g?.into && g.into === p);
  slot.classList.toggle("on", !!g && !g.into);
  if (g) {
    moveTo(slot, ...spot(g.col, g.row));
    spread(slot, g.item);
    for (const [k, c] of [["l", "large"], ["s", "small"]]) slot.classList.toggle(c, g.item.kind !== "widget" && g.item.size === k);
    slot.classList.toggle("widget", g.item.kind === "widget");
  }
  if (!g || own) return f?.remove();
  const w = g.item.kind === "widget";
  if (!f) { f = w ? newWidget(g.item) : newTile(g.item); f.id = "ghost"; f.classList.add("drag"); $("#desk").append(f); }
  else if (!w) dressTile(f, g.item);
  spread(f, g.item);
  moveTo(f, g.x, g.y);
}

VIEWS.home = {
  draw() {
    buildBg();
    if (!$("#desk")) {
      const d = el("div"); d.id = "desk";
      const slot = el("div"); slot.id = "slot";
      const more = button("chip", "More tiles", () => invoke("open_files", { path: "" })); more.id = "more"; more.hidden = true;
      d.append(slot);
      view.replaceChildren(el("div", "middle"), d, more);
      d.onpointerdown = e => { if (e.target === d) pick(null); };
      d.oncontextmenu = () => { pick(null); invoke("open_panel", { kind: "desk", id: "frosty:", x: 0 }); };
      invoke("desk_state").then(s => { if (s && !desk.data) { desk.data = s; drawDesk(); } });
    }
    $(".middle").replaceChildren(...[
      cfg.home_clock && timeEl("div", "bigclock", "time", "m"),
      cfg.home_clock && timeEl("div", "bigdate", "date", "long"),
      error && el("div", "glass error", el("strong", "", "That settings file has a mistake, so your last good settings are still on."), el("p", "", error)),
    ].filter(Boolean));
    drawDesk();
  },
  back: buildBg,
  vitals: vitalsWidgets,
};
if (kind === "home") {
  me.listen("glide", e => document.documentElement.classList.toggle("away", e.payload));
  me.listen("desk", e => { if (e.payload) { desk.data = e.payload; if (cfg && $("#desk")) drawDesk(); } });
  me.listen("unpick", () => pick(null));
  me.listen("ghost", e => { if (desk.data && $("#desk")) ghost(e.payload); });
}
