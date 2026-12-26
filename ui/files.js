"use strict";
// The Files page: the inside of your Frosty folders, and any real folder too.
const files = { path: "", data: null, sel: null, asked: 0, tiles: new Map() };
let F = null;
function filesPage() {
  F = {
    places: el("aside", "places"), crumbs: el("div", "crumbs"), grid: el("div", "fgrid"), say: el("p", "say"),
    up: button("round", "Up a folder", () => upOne(), svg("up")),
    add: button("chip", "Add", () => files.data && invoke("open_panel", { kind: "desk", id: files.data.path, x: 0 }), svg("plus"), el("span", "", "Add")),
  };
  F.grid.onpointerdown = e => { if (e.target === F.grid) choose(null); };
  F.grid.oncontextmenu = e => { if (files.data && e.target === F.grid) invoke("open_panel", { kind: "desk", id: files.data.path, x: 0 }); };
  return el("section", "page files", el("div", "sheet glass", el("header", "fhead", F.up, F.crumbs, F.add), el("div", "fbody", F.places, el("div", "scroll", F.say, F.grid))));
}
function choose(t) {
  files.sel = t;
  for (const o of files.tiles.values()) o.classList.toggle("sel", o === t);
}
function upOne() {
  const c = files.data?.crumbs;
  if (c && c.length > 1) goFolder(c[c.length - 2].path);
}
const enter = t => {
  if (t.item.kind !== "folder") return openItem(t.item, t);
  sound("slide");
  return goFolder(t.item.open || t.item.path);
};
async function goFolder(path) {
  const n = ++files.asked;
  let d;
  try { d = await invoke("browse", { path }); }
  catch (e) {
    if (n !== files.asked) return;
    F.say.textContent = e; F.say.hidden = false;
    return;
  }
  if (n !== files.asked) return;
  const moved = files.data?.path !== d.path;
  files.path = d.path;
  files.data = d;
  F.say.hidden = !!d.items.length && d.total === d.items.length;
  F.say.textContent = !d.items.length ? (d.ours ? "Nothing in here yet. Right-click to add apps, files or folders." : "Nothing in here yet.") : `Showing the first ${d.items.length} of ${d.total}.`;
  F.crumbs.replaceChildren(...d.crumbs.slice(-4).map((c, i, a) => {
    const b = button("crumb", c.name, () => goFolder(c.path), el("span", "", c.name));
    if (i === a.length - 1) b.setAttribute("aria-current", "true");
    return b;
  }));
  F.up.disabled = d.crumbs.length < 2;
  F.places.replaceChildren(...d.places.map(p => {
    const b = button("place", p.name, () => goFolder(p.path), svg(p.ours ? "frost" : p.drive ? "drive" : "folder"), el("span", "", p.name));
    if (p.path.toLowerCase() === d.path.toLowerCase()) b.setAttribute("aria-current", "true");
    return b;
  }));
  if (moved) { files.tiles.clear(); F.grid.replaceChildren(); choose(null); F.grid.parentNode.scrollTop = 0; }
  const live = new Set(d.items.map(i => i.path));
  for (const [p, t] of files.tiles) if (!live.has(p)) { t.remove(); files.tiles.delete(p); }
  d.items.forEach((it, i) => {
    let t = files.tiles.get(it.path);
    if (!t) {
      t = fileTile(it);
      t.style.setProperty("--i", Math.min(i, 20));
      files.tiles.set(it.path, t);
    } else dressTile(t, it);
    if (F.grid.children[i] !== t) F.grid.insertBefore(t, F.grid.children[i] || null);
  });
}
/** Pictures load as tiles scroll into view, so a folder of 1,000 photos opens at once. */
const near = new IntersectionObserver(es => es.forEach(e => {
  if (!e.isIntersecting) return;
  near.unobserve(e.target);
  e.target.sig = "";
  dressTile(e.target, e.target.item);
}), { rootMargin: "300px" });
function fileTile(it) {
  const t = el("div", "tile-fs", el("div", "face", el("b", "ico", (it.name[0] || "?").toUpperCase())), el("div", "name", it.name));
  t.sig = [it.icon, it.kind, it.name].join();
  dressTile(t, it);
  near.observe(t);
  let last = 0;
  sorts(t);
  t.onclick = () => {
    if (t.moved) { t.moved = false; return; }
    const now = performance.now();
    choose(t);
    if (cfg.desktop.one_click || now - last < 420) { last = 0; enter(t); } else last = now;
  };
  t.oncontextmenu = () => { choose(t); itemMenu(t.item); };
  return t;
}
/** Dragging inside a Frosty folder: slide others aside, or drop onto a folder to go in it. */
function sorts(t) {
  let g = null;
  t.onpointerdown = e => {
    t.moved = false;
    if (e.button !== 0 || !isOurs(t.item.path)) return;
    const b = t.getBoundingClientRect();
    g = { x: e.clientX, y: e.clientY, dx: e.clientX - b.left, dy: e.clientY - b.top, w: b.width };
    // On the window, because the tile itself changes place while it's held.
    addEventListener("pointermove", moving);
    addEventListener("pointerup", end);
    addEventListener("pointercancel", end);
  };
  const moving = e => {
    if (!g) return;
    if (!e.buttons) return end(); // let go somewhere else
    if (!g.ghost) {
      if (Math.hypot(e.clientX - g.x, e.clientY - g.y) < 7) return;
      t.moved = true;
      sound("lift");
      g.ghost = t.cloneNode(true);
      g.ghost.classList.add("drag", "carried");
      g.ghost.style.width = g.w + "px";
      F.grid.closest(".sheet").append(g.ghost);
      t.classList.add("hole");
    }
    const box = F.grid.closest(".sheet").getBoundingClientRect();
    g.ghost.style.transform = `translate(${e.clientX - g.dx - box.left}px, ${e.clientY - g.dy - box.top}px)`;
    const over = [...F.grid.children].find(o => {
      if (o === t) return false;
      const b = o.getBoundingClientRect();
      return e.clientX > b.left && e.clientX < b.right && e.clientY > b.top && e.clientY < b.bottom;
    });
    g.into?.classList.remove("take");
    g.into = null;
    if (!over) return;
    const b = over.getBoundingClientRect(), mid = Math.abs(e.clientX - b.left - b.width / 2) < b.width * .24;
    if (mid && over.item.type === "folder") { g.into = over; over.classList.add("take"); return; }
    const spot = e.clientX > b.left + b.width / 2 ? over.nextSibling : over;
    if (spot !== t && spot !== t.nextSibling) glide(() => F.grid.insertBefore(t, spot));
  };
  const end = async () => {
    const h = g;
    g = null;
    removeEventListener("pointermove", moving);
    removeEventListener("pointerup", end);
    removeEventListener("pointercancel", end);
    if (!h?.ghost) return;
    h.ghost.remove();
    sound("drop");
    setTimeout(() => { t.moved = false; }, 50);
    t.classList.remove("hole");
    h.into?.classList.remove("take");
    if (h.into) return invoke("tile_move", { path: t.item.path, parent: h.into.item.path });
    await invoke("tile_order", { parent: files.data.path, ids: [...F.grid.children].map(o => o.item.path) });
  };
}
/** Moves tiles to their new spots smoothly instead of jumping. */
function glide(change) {
  const was = new Map([...F.grid.children].map(o => [o, o.getBoundingClientRect()]));
  change();
  if (calm.matches) return;
  for (const [o, a] of was) {
    const b = o.getBoundingClientRect(), x = a.left - b.left, y = a.top - b.top;
    if (x || y) o.animate([{ transform: `translate(${x}px, ${y}px)` }, { transform: "none" }], { duration: 260, easing: "cubic-bezier(.22, 1, .36, 1)" });
  }
}
/** Arrow keys, Enter and Backspace. */
function filesKey(e) {
  const list = [...files.tiles.values()].filter(t => t.isConnected);
  if (e.key === "Backspace") return upOne();
  if (e.key === "Enter") return files.sel && enter(files.sel);
  if (e.key === "F2") return files.sel && invoke("open_panel", { kind: "item", id: "rename:" + files.sel.item.path, x: 0 });
  const cols = getComputedStyle(F.grid).gridTemplateColumns.split(" ").length;
  const by = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: cols, ArrowUp: -cols }[e.key];
  if (!by || !list.length) return;
  e.preventDefault();
  const order = [...F.grid.children], at = order.indexOf(files.sel), to = at < 0 ? 0 : Math.max(0, Math.min(order.length - 1, at + by));
  choose(order[to]);
  order[to].scrollIntoView({ block: "nearest", behavior: "smooth" });
}
if (kind === "stage") {
  me.listen("goto", e => { files.path = e.payload; if (F && stage.open && stage.page === "files") goFolder(files.path); });
  me.listen("files", () => { if (F && stage.open && stage.page === "files" && files.data) goFolder(files.data.path); });
}
