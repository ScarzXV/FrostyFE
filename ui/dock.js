"use strict";
// Floating icons. Each one is a small set of springs, run only while the dock is out.
const dock = { apps: new Map(), order: [], shown: false, mouse: null, on: false, tipW: 0, raf: 0, size: 50, since: 0 };
const GAP = 14;
function dockFit() {
  const n = Math.max(dock.order.length, 1), room = (geom ? (isSide(cfg.dock.edge) ? geom.h : geom.w) : 1000) - 80;
  dock.size = Math.max(16, Math.min(cfg.dock.icon_size, Math.floor(room / n - GAP)));
  document.documentElement.style.setProperty("--icon", dock.size + "px");
  const grow = dock.size * (cfg.dock.magnify - 1);
  invoke("dock_size", { w: Math.ceil(n * (dock.size + GAP) + grow * 3 + 48) });
}
function dockItem(it) {
  const pip = el("i", "pip"), pic = el("span", "pic", appIcon(it.id, it.name)), b = label(el("button", "app", pic, pip), it.name);
  const a = { b, pic, pip, it, s: 1, near: 0, mid: 0, tilt: 0, rise: 0, hop: 0, vy: 0 };
  const panel = () => invoke("open_panel", { kind: "app", id: it.id, x: midOf(b, cfg.dock.edge) });
  b.onclick = () => {
    if (!a.it.windows.length) a.vy = -9; // hops while the app starts
    a.it.windows.length > 1 ? panel() : invoke("click_app", { id: it.id });
  };
  b.onauxclick = e => { if (e.button === 1) invoke("launch_app", { id: it.id }); };
  b.oncontextmenu = panel;
  return a;
}
function drawDock() {
  let row = $("#dock");
  if (!row) {
    row = el("div"); row.id = "dock";
    const tip = el("div", "tip"); tip.id = "tip";
    view.replaceChildren(row, tip);
  }
  const before = dock.order.length;
  dock.order = apps.items.map(it => {
    const a = dock.apps.get(it.id) || dockItem(it);
    dock.apps.set(it.id, a);
    a.it = it;
    label(a.b, it.name);
    const n = it.windows.length;
    a.b.className = "app" + (n ? " open" : "") + (n > 1 ? " many" : "") + (it.active ? " active" : "");
    return a;
  });
  for (const [id] of dock.apps) if (!apps.items.some(i => i.id === id)) dock.apps.delete(id);
  const kids = dock.order.map(a => a.b);
  if (kids.length !== row.children.length || kids.some((k, i) => k !== row.children[i])) row.replaceChildren(...kids);
  if (before !== dock.order.length || !dock.fitted) { dock.fitted = true; dockFit(); }
  wake();
}
function wake() { if (!dock.raf) dock.raf = requestAnimationFrame(frame); }
/** Which way is out of the screen for each side, and how far a step gets in this much time. */
const OUT = { top: [0, -1], bottom: [0, 1], left: [-1, 0], right: [1, 0] };
const easing = (k, f) => 1 - Math.pow(1 - k, f);
/** Moves one dock icon's springs along. Shared with the test desktop in Settings. */
function spring(a, i, { size, grow, dist, out, f, still, hopping = true }) {
  a.near = Math.exp(-dist * dist);
  const s = 1 + (grow - 1) * a.near;
  a.s += (s - a.s) * (still ? 1 : easing(.2, f));
  a.rise += ((out ? 1 : 0) - a.rise) * (still ? 1 : easing(out ? .2 : .3, f));
  a.tilt += ((a.near > .5 && !still ? Math.max(-1, Math.min(1, dist * 1.6)) * 9 : 0) - a.tilt) * (still ? 1 : easing(.18, f));
  if (still || !hopping) a.vy = a.hop = 0;
  else { a.vy = (a.vy - a.hop * .16 * f) * Math.pow(.82, f); a.hop += a.vy * f; }
}
/** Puts an icon where its springs say, along whichever side the dock is on. */
function settle(a, i, at, { size, base, edge, now, still }) {
  const [ox, oy] = OUT[edge], bob = still ? 0 : Math.sin(now / 620 + i * .8) * (1.6 + a.near * 1.6);
  const v = (1 - a.rise) * (size + 40) - (a.s - 1) * size * .32 + bob + a.hop, along = (at - base / 2).toFixed(2);
  a.b.style.transform = ox ? `translate3d(0, ${along}px, 0)` : `translate3d(${along}px, 0, 0)`;
  a.b.style.opacity = Math.min(1, a.rise * 1.6).toFixed(2);
  a.pic.style.transform = `translate3d(${(ox * v).toFixed(2)}px, ${(oy * v).toFixed(2)}px, 0) rotate(${a.tilt.toFixed(2)}deg) scale(${a.s.toFixed(3)})`;
}
/** Only moves, turns, scales and fades, which the graphics card does by itself. Nothing in
 *  here changes a size or asks the page to measure anything. */
function frame(now) {
  dock.raf = 0;
  const edge = cfg.dock.edge, long = isSide(edge) ? innerHeight : innerWidth;
  const n = dock.order.length, base = dock.size + GAP, mid = long / 2, still = calm.matches, pace = Math.max(theme.motion, .05);
  const age = now - dock.since, f = Math.min(3, (now - (dock.last || now - 16)) / 16.7) * pace;
  dock.last = now;
  let moving = false, total = 0;
  dock.order.forEach((a, i) => {
    const home = mid + (i - (n - 1) / 2) * base;
    // Icons near the mouse swell; the ones beside it follow in a smooth curve.
    const dist = dock.mouse == null ? 1e9 : (dock.mouse - home) / (base * 1.25);
    spring(a, i, { size: dock.size, grow: cfg.dock.magnify, dist, out: dock.shown && (still || age > Math.abs(i - (n - 1) / 2) * 16 / pace), f, still });
    if (a.rise > .01 && !still) moving = true;
    total += dock.size * a.s + GAP;
  });
  let x = mid - total / 2, tip = null;
  dock.order.forEach((a, i) => {
    const w = dock.size * a.s + GAP;
    a.mid = x + w / 2;
    x += w;
    settle(a, i, a.mid, { size: dock.size, base, edge, now, still });
    if (a.near > .82 && dock.shown && dock.on) tip = a;
  });
  const t = $("#tip");
  t.classList.toggle("on", !!tip);
  if (tip) {
    const name = tip.it.windows.length === 1 ? tip.it.windows[0].title : tip.it.name;
    if (t.textContent !== name) { t.textContent = name; dock.tipW = t.offsetWidth / 2 + 6; }
    t.style.transform = isSide(edge) ? `translate3d(0, ${tip.mid.toFixed(1)}px, 0) translateY(-50%)`
      : `translate3d(${Math.max(dock.tipW, Math.min(innerWidth - dock.tipW, tip.mid)).toFixed(1)}px, 0, 0) translateX(-50%)`;
  }
  // With animations paused there's nothing to do until the mouse moves again.
  if (moving) wake(); else dock.last = 0;
}
VIEWS.dock = {
  draw() { document.documentElement.style.setProperty("--reach", cfg.dock.icon_size * cfg.dock.magnify + 24 + "px"); dock.fitted = false; drawDock(); },
  apps: drawDock,
  geom() { dockFit(); },
};
if (kind === "dock") {
  me.listen("dock", e => {
    if (e.payload && !dock.shown) dock.since = performance.now();
    if (e.payload && !dock.shown) sound("peek");
    dock.shown = e.payload;
    if (!e.payload) dock.mouse = null;
    if (cfg) wake();
  });
  /** On the icons, or out where their names show? */
  const onIcons = e => { const d = { top: e.clientY, bottom: innerHeight - e.clientY, left: e.clientX, right: innerWidth - e.clientX }[cfg.dock.edge]; return d <= dock.size * cfg.dock.magnify + 24; };
  addEventListener("mousemove", e => {
    if (!cfg) return;
    dock.on = onIcons(e);
    dock.mouse = dock.on ? (isSide(cfg.dock.edge) ? e.clientY : e.clientX) : null;
    wake();
  });
  document.documentElement.addEventListener("mouseleave", () => { dock.mouse = null; dock.on = false; if (cfg) wake(); });
  // Swelling icons drift apart. Whatever is clicked between two goes to the nearer one.
  for (const what of ["click", "auxclick", "contextmenu"]) addEventListener(what, e => {
    if (!cfg || e.target.closest?.(".app") || !onIcons(e)) return;
    const at = isSide(cfg.dock.edge) ? e.clientY : e.clientX;
    const a = dock.order.reduce((m, x) => !m || Math.abs(x.mid - at) < Math.abs(m.mid - at) ? x : m, null);
    if (a && Math.abs(a.mid - at) < (dock.size * a.s + GAP) / 2 + 3) a.b["on" + what]?.(e);
  });
}
