"use strict";
// Floating icons. Each one is a small set of springs, run only while the dock is out.
const dock = { apps: new Map(), order: [], shown: false, mouse: null, over: null, tipW: 0, raf: 0, size: 50, since: 0 };
const GAP = 14;
function dockFit() {
  const n = Math.max(dock.order.length, 1), room = (geom ? geom.w : 1920) - 80;
  dock.size = Math.max(16, Math.min(cfg.dock.icon_size, Math.floor(room / n - GAP)));
  document.documentElement.style.setProperty("--icon", dock.size + "px");
  const grow = dock.size * (cfg.dock.magnify - 1);
  invoke("dock_size", { w: Math.ceil(n * (dock.size + GAP) + grow * 3 + 48) });
}
function dockItem(it) {
  const pip = el("i", "pip"), pic = el("span", "pic", appIcon(it.id, it.name)), b = label(el("button", "app", pic, pip), it.name);
  const a = { b, pic, pip, it, s: 1, near: 0, mid: 0, tilt: 0, rise: 0, hop: 0, vy: 0 };
  const panel = () => invoke("open_panel", { kind: "app", id: it.id, x: midX(b) });
  b.onclick = () => {
    if (!a.it.windows.length) a.vy = -9; // hops while the app starts
    a.it.windows.length > 1 ? panel() : invoke("click_app", { id: it.id });
  };
  b.onauxclick = e => { if (e.button === 1) invoke("launch_app", { id: it.id }); };
  b.oncontextmenu = panel;
  b.onpointerenter = () => { dock.over = a; };
  b.onpointerleave = () => { if (dock.over === a) dock.over = null; };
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
/** Only moves, turns, scales and fades, which the graphics card does by itself. Nothing in
 *  here changes a size or asks the page to measure anything. */
function frame(now) {
  dock.raf = 0;
  const n = dock.order.length, base = dock.size + GAP, mid = innerWidth / 2, up = cfg.dock.edge === "top" ? -1 : 1;
  const age = now - dock.since, still = calm.matches;
  let moving = false, total = 0;
  dock.order.forEach((a, i) => {
    const home = mid + (i - (n - 1) / 2) * base;
    // Icons near the mouse swell; the ones beside it follow in a smooth curve.
    const d = dock.mouse == null ? 1e9 : (dock.mouse - home) / (base * 1.25);
    a.near = Math.exp(-d * d);
    const out = dock.shown && (still || age > Math.abs(i - (n - 1) / 2) * 16);
    const s = 1 + (cfg.dock.magnify - 1) * a.near, k = still ? 1 : .2;
    a.s += (s - a.s) * k;
    a.rise += ((out ? 1 : 0) - a.rise) * (still ? 1 : dock.shown ? .2 : .3);
    a.tilt += ((a.near > .5 && !still ? Math.max(-1, Math.min(1, d * 1.6)) * 9 : 0) - a.tilt) * (still ? 1 : .18);
    a.vy = still ? 0 : (a.vy - a.hop * .16) * .82;
    a.hop = still ? 0 : a.hop + a.vy;
    if (a.rise > .01 && !still) moving = true;
    total += dock.size * a.s + GAP;
  });
  let x = mid - total / 2, tip = null;
  dock.order.forEach((a, i) => {
    const w = dock.size * a.s + GAP;
    a.mid = x + w / 2;
    x += w;
    const bob = still ? 0 : Math.sin(now / 620 + i * .8) * (1.6 + a.near * 1.6);
    const y = ((1 - a.rise) * (dock.size + 40) - (a.s - 1) * dock.size * .32 + bob + a.hop) * up;
    a.b.style.transform = `translate3d(${(a.mid - base / 2).toFixed(2)}px, 0, 0)`;
    a.b.style.opacity = Math.min(1, a.rise * 1.6).toFixed(2);
    a.pic.style.transform = `translate3d(0, ${y.toFixed(2)}px, 0) rotate(${a.tilt.toFixed(2)}deg) scale(${a.s.toFixed(3)})`;
    if (a.near > .82 && dock.shown && dock.over === a) tip = a;
  });
  const t = $("#tip");
  t.classList.toggle("on", !!tip);
  if (tip) {
    const name = tip.it.windows.length === 1 ? tip.it.windows[0].title : tip.it.name;
    if (t.textContent !== name) { t.textContent = name; dock.tipW = t.offsetWidth / 2 + 6; }
    t.style.transform = `translate3d(${Math.max(dock.tipW, Math.min(innerWidth - dock.tipW, tip.mid)).toFixed(1)}px, 0, 0) translateX(-50%)`;
  }
  // With animations paused there's nothing to do until the mouse moves again.
  if (moving) wake();
}
VIEWS.dock = {
  draw() { document.documentElement.classList.toggle("top", cfg.dock.edge === "top"); dock.fitted = false; drawDock(); },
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
  addEventListener("mousemove", e => { dock.mouse = e.clientX; if (cfg) wake(); });
  document.documentElement.addEventListener("mouseleave", () => { dock.mouse = dock.over = null; if (cfg) wake(); });
}
