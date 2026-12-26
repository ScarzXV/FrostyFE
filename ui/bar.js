"use strict";
// Top bar: Frosty menu, search, live numbers with media controls, clock, dock menu.
const barParts = [];
let showUpdate = null;
function meter(icon, name, get) {
  const n = el("span", "num", "0%"), e = label(el("span", "meter", svg(icon), n), name);
  let last = -1;
  barParts.push(() => {
    const v = vitals && get(vitals);
    if (v === last) return; // nothing to redraw
    last = v;
    e.hidden = v == null;
    if (v == null) return;
    e.classList.toggle("hot", v >= 85);
    e.title = `${name} ${v}%`;
    n.textContent = v + "%";
  });
  return e;
}
const MODULES = {
  menu() {
    const b = button("box glass mark", "Frosty menu", e => invoke("open_panel", { kind: "menu", id: null, x: midX(e.currentTarget) }), svg("frost"));
    // A dot while an update is waiting.
    showUpdate = s => { b.classList.toggle("news", s?.step === "ready"); b.title = s?.step === "ready" ? "An update is ready" : ""; };
    invoke("update_state").then(showUpdate).catch(() => {});
    return b;
  },
  search: () => button("box glass", "Search", () => invoke("open_stage", { page: "search" }), svg("search"), el("span", "dim wide", "Search")),
  title() {
    const e = el("div", "box glass title");
    barParts.push(() => { e.textContent = apps.title; e.hidden = !apps.title; });
    return e;
  },
  vitals() {
    const net = el("span", "meter net"), song = el("span", "song"), vol = volume("mini");
    const play = button("round", "Play or pause", () => {
      if (vitals.media) { vitals.media.playing = !vitals.media.playing; drawParts(); }
      invoke("media", { what: "toggle" });
    });
    const skip = button("round skip", "Next track", () => invoke("media", { what: "next" }), svg("next"));
    const back = button("round skip", "Previous track", () => invoke("media", { what: "prev" }), svg("prev"));
    let netKey = "", playing = null;
    barParts.push(() => {
      if (!vitals) return;
      const n = vitals.net, k = n.kind + n.bars, m = vitals.media;
      if (k !== netKey) net.replaceChildren(netIcon(n)), netKey = k;
      net.title = netName(n);
      if (playing !== !!m?.playing) play.replaceChildren(svg(m?.playing ? "pause" : "play")), playing = !!m?.playing;
      play.disabled = skip.disabled = back.disabled = !m;
      song.textContent = m?.title ? m.title : "";
      song.title = m ? [m.title, m.artist].filter(Boolean).join(" · ") : "";
      vol.sync(vitals.volume);
    });
    const stats = button("stats", "Open Tasks", () => invoke("open_stage", { page: "tasks" }),
      meter("cpu", "CPU", v => v.cpu), meter("ram", "Memory", v => v.ram), meter("gpu", "Graphics", v => v.gpu), net);
    return el("div", "box glass vitals", stats, el("i", "dot"), el("div", "media", back, play, skip, song), vol);
  },
  clock: () => button("box glass clock", "Clock", e => invoke("open_panel", { kind: "tray", id: null, x: midX(e.currentTarget) }),
    cfg.clock_date && timeEl("span", "dim wide", "date", "short"), timeEl("span", "", "time", cfg.clock_seconds ? "s" : "m")),
  tray: () => button("box glass", "Dock menu", e => invoke("open_panel", { kind: "tray", id: null, x: midX(e.currentTarget) }), svg("tray")),
};
let barOut = false;
/** While the bar is away nobody sees it, so it only catches up when it comes back. */
const drawParts = () => { if (barOut) barParts.forEach(f => f()); };
let boxesWere = "";
function tellBoxes() {
  const b = [...view.querySelectorAll(".box")].map(e => [e.offsetLeft, e.offsetLeft + e.offsetWidth]).filter(x => x[1] > x[0]);
  if (b.join() !== boxesWere) { boxesWere = b.join(); invoke("bar_boxes", { boxes: b }); }
}
function barShow(on) {
  if (on && !barOut) sound("peek");
  barOut = on;
  if (on && cfg) { drawParts(); tick(); }
  document.documentElement.classList.toggle("out", on);
}
VIEWS.bar = {
  draw() {
    barParts.length = 0;
    const zone = names => el("div", "zone", ...names.filter(n => MODULES[n]).map(n => MODULES[n]()));
    view.replaceChildren(zone(cfg.bar.left), zone(cfg.bar.center), zone(cfg.bar.right));
    const was = barOut;
    barOut = true;
    drawParts();
    barOut = was;
    // Boxes change width with the song title and the volume slider.
    const watch = new ResizeObserver(tellBoxes);
    view.querySelectorAll(".box").forEach(b => watch.observe(b));
    tellBoxes();
  },
  apps: drawParts,
  vitals: drawParts,
};
/** The glass boxes stop short of the screen edge, but a mouse thrown to the top lands above
 *  them. So a click anywhere in the strip goes to the button it lines up with. */
function nearest(e) {
  if (e.target.closest("button, input")) return;
  const hit = [...view.querySelectorAll("button:not(:disabled)")].map(b => [b, b.getBoundingClientRect()])
    .filter(([, r]) => r.width && e.clientX >= r.left - 5 && e.clientX <= r.right + 5)
    .sort((a, b) => a[1].width - b[1].width)[0];
  hit?.[0].click();
}
if (kind === "bar") view.addEventListener("click", nearest);
if (kind === "bar") me.listen("bar", e => barShow(e.payload));
if (kind === "bar") me.listen("under", e => document.documentElement.style.setProperty("--under", `url("${e.payload}")`));
if (kind === "bar") listen("update", e => showUpdate?.(e.payload));
