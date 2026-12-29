"use strict";
// Frosty Launcher. Slanted slices for every store and console, then a grid of covers, then a
// page for each game.
const G = { data: null, view: "slices", at: 0, shelf: null, game: null, info: null, sort: "name", q: "", asked: 0, slices: new Map(), cards: new Map(), grab: null, last: {} };
let P = null; // the parts that get updated
const artUrl = f => f ? "http://art.localhost/" + f : "";
const hours = s => s < 60 ? "Not played yet" : s < 3600 ? Math.round(s / 60) + " min" : (s < 36000 ? (s / 3600).toFixed(1) : Math.round(s / 3600)) + " h";
function ago(t) {
  if (!t) return "Never";
  const d = Math.floor(Date.now() / 1000) - t, day = Math.floor((new Date().setHours(0, 0, 0, 0) - new Date(t * 1000).setHours(0, 0, 0, 0)) / 864e5);
  if (d < 90) return "Just now";
  if (d < 3600) return Math.round(d / 60) + " min ago";
  if (day === 0) return "Today";
  if (day === 1) return "Yesterday";
  if (day < 7) return day + " days ago";
  return new Date(t * 1000).toLocaleDateString([], { month: "short", day: "numeric", year: day > 300 ? "numeric" : undefined });
}
function pic(file, cls, alt = "") {
  const i = el("img", cls);
  i.alt = alt; i.draggable = false; i.decoding = "async"; i.loading = "lazy";
  i.onload = () => i.classList.add("up");
  i.onerror = () => i.remove();
  i.src = artUrl(file);
  return i;
}
/** A cover. Without a picture it shows the name instead. */
function gameCard(g, fn) {
  const face = el("span", "gpic", el("b", "", g.name), g.cover && pic(g.cover)), b = button("gcard", g.name, fn, face, el("span", "gname", g.name));
  b.game = g; b.sig = [g.cover, g.name].join();
  b.classList.toggle("fav", !!g.fav);
  return b;
}

// ---------- which shelves there are ----------
const gamesOn = id => {
  const all = G.data?.games || [];
  if (id === "fav") return all.filter(g => g.fav);
  if (id === "recent") return all.filter(g => g.last).sort((a, b) => b.last - a.last).slice(0, 30);
  return id === "all" ? all : all.filter(g => g.shelf === id);
};
function shelfList() {
  const d = G.data;
  if (!d) return [];
  const front = [];
  if (gamesOn("fav").length) front.push({ id: "fav", name: "Favorites", kind: "front", color: "#ffd76a", icon: "star", shape: .667 });
  if (gamesOn("recent").length) front.push({ id: "recent", name: "Recently played", kind: "front", color: "#a9d8ff", icon: "clock", shape: .667 });
  return [...front, ...d.shelves.filter(s => !s.hidden && (s.kind !== "store" || gamesOn(s.id).length)), { id: "+", name: "Add a shelf", kind: "add", color: "#8fa3c8", icon: "plus" }];
}
const shelfOf = id => shelfList().find(s => s.id === id) || G.data?.shelves.find(s => s.id === id) || (id === "all" ? { id: "all", name: "All games", kind: "front", color: "#a9d8ff", icon: "pad", shape: .667 } : null);
/** The picture that says most about a shelf: its own, or the background of a game on it. */
function shelfArt(s) {
  if (!["fav", "recent"].includes(s.id)) return artFor(s, new Set());
  // These two hold games from the other shelves, so they take a picture that isn't up already.
  const taken = new Set(G.data.shelves.filter(x => !x.hidden).map(x => artFor(x, new Set()).hero));
  if (s.id === "fav") taken.add(artFor(shelfOf("recent") || s, taken).hero);
  return artFor(s, taken);
}
function artFor(s, taken) {
  const all = gamesOn(s.id).filter(g => g.hero).sort((a, b) => b.last - a.last || b.secs - a.secs), l = all.filter(g => !taken.has(g.hero));
  if (!l.length) l.push(...all);
  return { machine: s.picture && !s.own ? s.picture : "", own: s.own ? s.picture : "", hero: l[0]?.hero || "" };
}

// ---------- the page ----------
function gamesPage() {
  const back = button("round big", "Back", () => gamesBack(), svg("back2")), find = label(el("input"), "Find a game");
  find.type = "text"; find.placeholder = "Find a game"; find.spellcheck = false;
  find.oninput = () => { G.q = find.value; drawGrid(); };
  find.onkeydown = e => { if (e.key === "ArrowDown") { e.preventDefault(); e.stopPropagation(); $(".gcard", P.grid)?.focus(); } };
  P = {
    back: el("div", "gback", el("i"), el("i")), rail: el("div", "rail"), sub: el("p"), status: el("div", "gstatus"), pads: el("div", "gpads"),
    title: el("h2"), count: el("small"), find, grid: el("div", "ggrid"), none: el("div", "nothing"), sorts: el("div"), tools: el("div", "gtools"),
    page: el("div", "gscroll"), cups: el("div", "gscroll"), hints: el("div", "ghints"), over: el("div", "gover"), start: el("div", "gstart"),
  };
  P.over.hidden = P.start.hidden = true;
  P.over.onmousedown = e => { if (e.target === P.over) gSheet(null); };
  const tops = el("div", "gtop", P.status, P.pads, button("round big", "Surprise me", () => surprise(), svg("dice")), button("round big", "Achievements", () => gamesGo("cups"), svg("cup")), button("round big", "Launcher settings", () => { prefs.tab = "games"; go("settings"); }, svg("gear")));
  P.slices = el("section", "gview gslices", P.rail, el("div", "ginfo", P.sub));
  P.gridView = el("section", "gview ggridview", el("header", "ghead", back, el("div", "names", P.title, P.count), el("label", "filter", svg("search"), find), P.sorts, P.tools), P.none, P.grid);
  P.gameView = el("section", "gview ggame", P.page);
  P.cupView = el("section", "gview gcups", P.cups);
  P.views = { slices: P.slices, grid: P.gridView, game: P.gameView, cups: P.cupView };
  railDrag(P.rail); tipCards(P.rail);
  const page = el("section", "page games", P.back, ...Object.values(P.views), tops, P.hints, P.over, P.start);
  page.oncontextmenu = e => { const c = e.target.closest(".gcard, .slice"); if (c?.game) gameMenu(c.game); else if (c?.shelf && c.shelf.kind !== "add") shelfMenu(c.shelf); };
  return page;
}
async function openGames() {
  const n = ++G.asked, d = await invoke("games_state");
  if (n !== G.asked) return;
  const first = !G.data;
  takeGames(d);
  if (first) { G.at = 0; }
  gamesGo(G.view, { quiet: true, keep: true });
  drawPads();
  if (G.view === "slices") fanCards(P.rail);
}
function takeGames(d) {
  if (!d) return;
  const was = shelfList()[G.at]?.id;
  G.data = d;
  const at = shelfList().findIndex(s => s.id === was);
  if (at >= 0) G.at = at;
  G.at = Math.max(0, Math.min(G.at, shelfList().length - 1));
  drawBusy(d.busy);
  musicSync();
}
function redrawGames() {
  if (!P || stage.page !== "games") return;
  if (G.view === "slices") drawSlices();
  if (G.view === "grid") drawGrid();
  if (G.view === "game") {
    const g = G.data.games.find(g => g.id === G.game);
    if (g && G.info && JSON.stringify(g) !== G.info.card) openGame(g.id, true);
  }
}
/** Moves between slices, a shelf's covers, one game, and achievements. */
function gamesGo(v, { quiet, keep } = {}) {
  const deep = ["slices", "grid", "game"], out = deep.indexOf(v) < deep.indexOf(G.view);
  if (v === "cups" && G.view !== "cups") G.before = G.view;
  G.view = v;
  if (!quiet) sound(out ? "close" : "slide");
  for (const k in P.views) { const on = k === v, e = P.views[k]; e.classList.toggle("on", on); e.classList.toggle("past", !on && deep.indexOf(k) < deep.indexOf(v)); e.inert = !on; }
  gSheet(null, true);
  if (v === "slices") drawSlices();
  if (v === "grid") {
    if (!keep) { G.q = P.find.value = ""; P.grid.scrollTop = 0; }
    drawGrid();
    const c = [...P.grid.children].find(c => c.game?.id === G.game) || P.grid.firstElementChild;
    setTimeout(() => { if (G.view === "grid" && !P.find.matches(":focus")) c?.focus({ preventScroll: false }); }, 30);
  }
  if (v === "game" && keep && G.game) openGame(G.game, true);
  if (v === "cups") drawCups();
  drawHints();
  musicSync();
}
function gamesBack() {
  if (!P.start.hidden) { P.start.hidden = true; return true; }
  if (!P.over.hidden) { gSheet(null); return true; }
  if (G.view === "cups") { gamesGo(G.before || "slices", { keep: true }); return true; }
  if (G.view === "game") { gamesGo("grid", { keep: true }); return true; }
  if (G.view === "grid") { gamesGo("slices"); if (shelfList()[G.at]?.id === G.shelf) bloom(true); return true; }
  return false;
}
/** The soft color behind everything. */
let backTimer = 0;
function gBack(file, color) {
  clearTimeout(backTimer);
  backTimer = setTimeout(() => {
    const key = file + color;
    if (P.back.key === key) return;
    P.back.key = key;
    const [a, b] = P.back.children, next = a.classList.contains("on") ? b : a, show = () => { if (P.back.key !== key) return; next.style.backgroundImage = (file ? `url("${artUrl(file)}"), ` : "") + `radial-gradient(circle at 50% 40%, ${color}66, transparent 75%)`; a.classList.toggle("on", next === a); b.classList.toggle("on", next === b); };
    if (!file) return show();
    const i = new Image(); i.onload = i.onerror = show; i.src = artUrl(file);
  }, 90);
}
const padLight = color => { if (color && color !== G.last.light) invoke("pad_light", { color: G.last.light = color }).catch(() => {}); };

// ---------- slices ----------
function drawSlices() {
  const list = shelfList(), live = new Set(list.map(s => s.id));
  for (const [id, e] of G.slices) if (!live.has(id)) { e.remove(); G.slices.delete(id); }
  list.forEach((s, i) => {
    let e = G.slices.get(s.id);
    if (!e) {
      e = button("slice", s.name, () => { if (G.slid) return; const at = shelfList().findIndex(x => x.id === s.id); at === G.at ? enterShelf() : pickSlice(at); });
      e.dataset.quiet = ""; e.tabIndex = -1;
      G.slices.set(s.id, e);
      P.rail.append(e);
    }
    e.shelf = s; e.dataset.i = i;
    label(e, s.name);
    cardFace(e, s);
  });
  placeSlices();
  tellShelf();
}
const placeSlices = drag => layCards(P.rail, shelfList().map(s => G.slices.get(s.id)), G.at, drag);
function pickSlice(i) {
  const n = shelfList().length;
  i = Math.max(0, Math.min(n - 1, i));
  if (i === G.at) { sound("no"); return false; }
  G.at = i;
  placeSlices();
  sound("hover", false);
  tellShelf();
  return true;
}
function tellShelf() {
  const s = shelfList()[G.at];
  if (!s) return;
  const l = gamesOn(s.id), secs = l.reduce((a, g) => a + g.secs, 0);
  const words = s.kind === "add" ? "A console, an emulator or any other launcher" : [l.length ? (l.length === 1 ? "1 game" : l.length + " games") : "Nothing here yet", secs >= 60 && hours(secs) + " played", s.maker && `${s.maker}, ${s.year}`].filter(Boolean).join("   ·   ");
  P.sub.textContent = words;
  const a = shelfArt(s);
  gBack(a.hero || (a.own && a.own), s.color);
  padLight(s.color);
  musicSync();
}
function enterShelf(id = shelfList()[G.at]?.id) {
  if (!id) return;
  if (id === "+") { sound("open"); return addShelf(); }
  G.shelf = id; G.game = null;
  // The covers wait for the card to finish opening.
  P.grid.style.setProperty("--late", bloom() ? "240ms" : "0ms");
  gamesGo("grid");
}
/** Drag or flick the slices sideways, or roll the wheel. */
function railDrag(r) {
  let rolled = 0;
  r.addEventListener("wheel", e => {
    e.preventDefault();
    const now = performance.now(), by = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
    if (now - rolled < 105 || Math.abs(by) < 4) return;
    rolled = now;
    pickSlice(G.at + Math.sign(by));
  }, { passive: false });
  r.onpointerdown = e => {
    if (e.button) return;
    const x = e.clientX, t0 = performance.now();
    let moved = 0;
    const move = m => {
      if (!moved && Math.abs(m.clientX - x) < 7) return;
      if (!moved) r.classList.add("held");
      moved = m.clientX - x;
      placeSlices(moved);
    };
    const up = () => {
      removeEventListener("pointermove", move); removeEventListener("pointerup", up); removeEventListener("pointercancel", up);
      r.classList.remove("held");
      if (!moved) return;
      G.slid = true; setTimeout(() => { G.slid = false; });
      const step = r.lay.step, quick = Math.abs(moved) > 40 && performance.now() - t0 < 260;
      const by = quick && Math.abs(moved) < step ? -Math.sign(moved) : -Math.round(moved / step);
      G.at = Math.max(0, Math.min(shelfList().length - 1, G.at + by));
      placeSlices(); tellShelf(); sound("drop");
    };
    addEventListener("pointermove", move); addEventListener("pointerup", up); addEventListener("pointercancel", up);
  };
}
if (kind === "stage") addEventListener("resize", () => { if (P && G.view === "slices") placeSlices(); });

// ---------- covers ----------
const SORTS = [["name", "Name"], ["last", "Recent"], ["secs", "Most played"], ["added", "New"]];
function drawGrid() {
  const s = shelfOf(G.shelf);
  if (!s) return gamesGo("slices", { quiet: true });
  const all = gamesOn(s.id), q = norm(G.q), secs = all.reduce((a, g) => a + g.secs, 0);
  let l = q ? all.filter(g => norm(g.name).includes(q)) : [...all];
  if (s.id !== "recent" || G.sorted) l.sort((a, b) => G.sort === "name" ? a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: "base" }) : b[G.sort] - a[G.sort] || a.name.localeCompare(b.name));
  P.title.textContent = s.name;
  P.count.textContent = [all.length === 1 ? "1 game" : all.length + " games", secs >= 60 && hours(secs) + " played"].filter(Boolean).join("   ·   ");
  P.grid.style.setProperty("--shape", s.shape || .667);
  const pickSort = choice(SORTS, s.id === "recent" && !G.sorted ? "last" : G.sort, v => { G.sort = v; G.sorted = true; drawGrid(); });
  if (P.sorts.firstChild?.outerHTML !== pickSort.outerHTML) P.sorts.replaceChildren(pickSort);
  const real = G.data.shelves.find(x => x.id === s.id);
  if (P.tools.shelf !== s.id + !!real?.player) {
    P.tools.shelf = s.id + !!real?.player;
    P.tools.replaceChildren(...(real ? [
      real.kind === "own" && real.player && button("chip", "Open " + real.name, () => { invoke("shelf_open", { id: s.id }); sound("launch"); }, svg("play"), el("span", "", "Open it")),
      button("chip go", "Add games", () => addGames(real), svg("plus"), el("span", "", "Add")),
      button("round big", "Shelf options", () => shelfMenu(G.data.shelves.find(x => x.id === s.id)), svg("more"))].filter(Boolean) : []));
  }
  const old = new Map([...P.grid.children].map(c => [c.game.id, c]));
  const kids = l.map((g, i) => {
    let c = old.get(g.id);
    if (!c || c.sig !== [g.cover, g.name].join()) {
      c = gameCard(g, () => openGame(g.id));
      c.style.setProperty("--i", Math.min(i, 24));
      c.dataset.quiet = "";
      c.onfocus = c.onpointerenter = () => { const h = G.data.games.find(x => x.id === g.id); gBack(h?.hero || h?.cover, s.color); };
    }
    c.game = g;
    c.classList.toggle("fav", !!g.fav);
    c.classList.toggle("on-air", !!G.data.playing.some(p => p.id === g.id));
    return c;
  });
  const had = document.activeElement?.game?.id;
  if (kids.length !== P.grid.children.length || kids.some((k, i) => k !== P.grid.children[i])) {
    P.grid.replaceChildren(...kids);
    if (had) kids.find(k => k.game.id === had)?.focus({ preventScroll: true });
  }
  P.none.hidden = !!l.length;
  if (!l.length) P.none.replaceChildren(svg(q ? "search" : "pad"), el("h2", "", q ? "No game by that name" : "No games here yet"),
    el("p", "", q ? "Try fewer letters." : real?.system ? `Add a folder of ${real.name} games, or pick them one by one.` : "Add a folder of games, or pick them one by one."),
    !q && real && el("div", "wbtns", button("chip go", "Add a folder", () => addFolder(real), svg("folder"), "Add a folder"), button("chip", "Add one game", () => addOne(real), svg("plus"), "Add one game")));
  padLight(s.color);
}
/** Close enough to how the app compares names. */
const norm = s => s.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f'’™®©]/g, "").replace(/[^\p{L}\p{N}]+/gu, " ").trim();

// ---------- one game ----------
async function openGame(id, stay) {
  if (!stay) { G.game = id; sound("open"); }
  const d = await invoke("game_info", { id }).catch(() => null);
  if (G.game !== id) return;
  if (!d) return gamesGo("grid", { keep: true });
  const card = G.data.games.find(g => g.id === id);
  G.info = { ...d, id, card: JSON.stringify(card) };
  const top = P.page.scrollTop, had = stay && G.view === "game" && document.activeElement?.closest(".gscroll") ? document.activeElement.getAttribute("aria-label") : null;
  P.page.replaceChildren(...gameParts(d));
  P.page.scrollTop = stay ? top : 0;
  if (G.view !== "game") gamesGo("game", { quiet: true });
  gBack(d.game.hero || d.game.cover, shelfOf(d.game.shelf)?.color || "#a9d8ff");
  const again = had && P.page.querySelector(`[aria-label="${CSS.escape(had)}"]`);
  setTimeout(() => { if (G.view === "game") (again || $(".gplay", P.page))?.focus({ preventScroll: true }); }, 30);
  invoke("game_facts", { id }).then(f => { if (G.info?.id === id && f) nerdy(d, f); });
  invoke("game_trophies", { id }).then(t => { if (G.info?.id === id) gameCups(t); }).catch(e => { if (G.info?.id === id) gameCups(null, e); });
}
const fact = (k, v) => v ? el("div", "fact", el("small", "", k), el("span", "", String(v))) : null;
const block = (title, ...kids) => { const l = kids.flat().filter(Boolean); return l.length ? el("section", "gblock", title && el("h3", "", title), ...l) : null; };
function niceDate(s) {
  if (!s) return "";
  const m = /^(\d{4})-(\d\d)-(\d\d)/.exec(s);
  return m ? new Date(+m[1], m[2] - 1, +m[3]).toLocaleDateString([], { year: "numeric", month: "long", day: "numeric" }) : s;
}
function gameParts(d) {
  const g = d.game, i = d.info || {}, on = G.data.playing.some(p => p.id === g.id);
  const go = button("chip go gplay", on ? "Playing now" : "Play", () => playGame(g), svg("play"), el("span", "", on ? "Playing now" : "Play"));
  const fav = button("round big gfav", "Favorite", () => toggleFav(g), svg("star"));
  fav.setAttribute("aria-pressed", !!g.fav);
  const stat = (k, v, cls) => el("div", "gstat " + (cls || ""), el("b", "", v), el("small", "", k));
  const about = i.about || i.short, long = about && about.length > 520, words = about && el("p", "gabout" + (long ? " cut" : ""), about);
  const shots = i.shots?.length ? el("div", "gshots", ...i.shots.map((s, n) => button("gshot", "Screenshot " + (n + 1), () => showShot(i.shots, n), pic(s)))) : null;
  const need = (l, title) => l?.length ? block(title, ...l.map(([k, v]) => {
    const key = /graphics|video/i.test(k) ? "Graphics" : /processor|cpu/i.test(k) ? "Processor" : /memory|ram/i.test(k) ? "Memory" : "", mine = key && d.pc[key];
    const gb = key === "Memory" && /(\d+(?:\.\d+)?)\s*(gb|mb)/i.exec(v), enough = gb && d.pc.Memory >= (/mb/i.test(gb[2]) ? gb[1] / 1024 : +gb[1]);
    return el("div", "fact", el("small", "", k), el("span", "", v, mine && el("em", enough ? "good" : "", "Yours: " + (key === "Memory" ? mine + " GB" : mine))));
  })) : null;
  const sys = shelfOf(g.shelf);
  return [
    el("div", "ghero", g.hero && pic(g.hero, "wide"), button("round big gclose", "Back", () => gamesBack(), svg("back2")),
      el("div", "gtitle", g.logo ? (() => { const l = pic(g.logo, "glogo", g.name); l.loading = "eager"; l.onerror = () => l.replaceWith(el("h1", "", g.name)); return l; })() : el("h1", "", g.name),
        el("p", "gline", ...[d.shelf, i.genres, i.developer].filter(Boolean).map(t => el("span", "", t))))),
    el("div", "gbar", go, fav, button("round big", "Options", () => gameMenu(g), svg("more")),
      el("div", "gstats", stat("Played", hours(g.secs)), stat("Last played", ago(g.last)), g.plays > 0 && stat("Times started here", g.plays), el("div", "gcupstat"))),
    el("div", "gcols",
      el("div", "gmain", about && block("About", words, long && button("chip", "Read more", e => { words.classList.toggle("cut"); e.currentTarget.lastChild.textContent = words.classList.contains("cut") ? "Read more" : "Read less"; }, el("span", "", "Read more"))),
        !about && G.data.art !== true && block("About", el("p", "gabout", "Descriptions and artwork come from the internet, which is switched off for games."), button("chip", "Allow it", () => { invoke("games_allow", { what: "art", yes: true }); sound("on"); }, "Allow it")),
        !about && G.data.art === true && block("About", el("p", "gabout", "Nothing was found under this name. Giving it its full, proper name often helps."), button("chip", "Rename", () => renameGame(g), svg("pen"), "Rename")),
        shots && block("Screenshots", shots), el("div", "gcupbox")),
      el("aside", "gside",
        block("Details", fact("Developer", i.developer), i.publisher !== i.developer && fact("Publisher", i.publisher), fact("Released", niceDate(i.released)), fact("Genre", i.genres), fact("Players", i.players && (i.players + (i.coop ? ", with co-op" : ""))), fact("Rated", i.age),
          fact("Critics", i.metacritic && i.metacritic + " out of 100"), fact("Community", i.rating && `${i.rating} out of 5${i.votes ? `, ${i.votes} votes` : ""}`), fact("Controller", i.pad && ({ full: "Full support", partial: "Partly" }[i.pad] || i.pad))),
        el("div", "gnerd"),
        need(i.rec?.length ? i.rec : i.min, i.rec?.length ? "What it likes to run on" : "What it needs"),
        d.machine?.specs?.length ? block(`Inside the ${sys?.name || d.shelf}`, ...d.machine.specs.map(([k, v]) => fact(k, v))) : null,
        i.source && el("p", "gsource", "Details from " + i.source))),
  ].filter(Boolean);
}
function nerdy(d, f) {
  const box = $(".gnerd", P.page);
  if (!box) return;
  const b = block("Nerdy details", fact("Made with", f.engine), f.tech?.length && el("div", "fact", el("small", "", "Has inside"), el("span", "gtags", ...f.tech.map(t => el("i", "", t)))),
    fact("Runs in", d.player), fact("Size", f.size && bytes(f.size) + (f.files ? ` in ${f.files.toLocaleString()} files` : "")), fact("Program", f.exe && f.exe + (f.bits ? `, ${f.bits}` : "")), fact("File", f.file), fact("Format", f.format),
    fact("Disc number", f.serial), f.tags?.length && fact("Version", f.tags.join(", ")), d.game.steam > 0 && fact("Steam number", d.game.steam), d.info?.ra && fact("RetroAchievements number", d.info.ra),
    f.where && button("fact glink", "Show in Explorer", () => { invoke("game_folder", { id: d.game.id }); leave(); }, el("small", "", "Kept in"), el("span", "", f.where)));
  box.replaceChildren(...[b].filter(Boolean));
}
const cupRow = a => {
  const e = el("div", "cup" + (a.earned ? " got" : ""), pic(a.icon), el("div", "names", el("b", "", a.name || "Hidden achievement"), el("small", "", a.about || ""), a.game && el("small", "gdim", a.game)), el("div", "cupside", a.points > 0 && el("b", "", a.points), el("small", "", a.earned ? ago(a.earned) : a.rare > 0 ? a.rare.toFixed(a.rare < 10 ? 1 : 0) + "% have it" : "")));
  e.tabIndex = 0;
  return e;
};
function gameCups(t, error) {
  const box = $(".gcupbox", P.page), st = $(".gcupstat", P.page);
  if (!box) return;
  const sys = !!G.info?.system;
  if (!t) {
    if (error) return box.replaceChildren(block("Achievements", el("p", "gabout", error)));
    if (sys && !G.data.ra) return box.replaceChildren(block("Achievements", el("p", "gabout", "Many older games have achievements on RetroAchievements. Link your free account to see yours here."), button("chip", "Link RetroAchievements", () => { prefs.tab = "games"; go("settings"); }, svg("link"), "Link it")));
    return box.replaceChildren();
  }
  const bar = el("i", "wbar"); bar.style.setProperty("--v", t.earned / t.total);
  st.replaceChildren(el("div", "gstat", el("b", "", `${t.earned} of ${t.total}`), el("small", "", "Achievements")));
  const list = el("div", "cups", ...t.items.slice(0, 8).map(cupRow)), rest = t.items.length > 8 && button("chip", "Show all achievements", e => { e.currentTarget.remove(); list.append(...t.items.slice(8).map(cupRow)); }, `Show all ${t.items.length}`);
  box.replaceChildren(block("Achievements", bar, list, el("div", "wbtns", rest, t.link && button("chip", "Open on RetroAchievements", () => invoke("open_link", { url: t.link }), svg("link"), "Open the page"))));
}
async function playGame(g, disc) {
  sound("launch");
  invoke("pad_buzz", { strong: true }).catch(() => {});
  try { await invoke("game_play", { id: g.id, disc }); }
  catch (e) {
    sound("no");
    return gSheet([el("h2", "", "That didn't start"), el("p", "gabout", e), el("div", "foot", button("chip", "Close", () => gSheet(null), "Close"),
      /emulator|core/i.test(e) ? button("chip go", "Shelf options", () => shelfMenu(G.data.shelves.find(s => s.id === g.shelf)), "Options") : button("chip go", "Game options", () => gameMenu(g), "Options"))]);
  }
  const c = G.data.games.find(x => x.id === g.id) || g;
  P.start.replaceChildren(el("div", "gstartcard", gameCard(c, () => {}), el("h2", "", "Starting " + c.name), el("i", "gdots", el("b"), el("b"), el("b"))));
  P.start.hidden = false;
  musicSync(true);
  clearTimeout(G.starting);
  G.starting = setTimeout(() => { P.start.hidden = true; musicSync(); }, 14000);
}
function toggleFav(g) {
  const on = !(G.data.games.find(x => x.id === g.id)?.fav);
  sound(on ? "on" : "off");
  invoke("game_set", { id: g.id, what: "fav", value: on });
}
function showShot(list, n) {
  const img = pic(list[n], "gbig"), step = by => { n = (n + by + list.length) % list.length; sound("slide"); img.classList.remove("up"); img.src = artUrl(list[n]); };
  img.loading = "eager";
  img.onerror = null;
  gSheet([img, el("div", "gflip", button("round big", "Previous", () => step(-1), svg("back2")), button("round big", "Next", () => step(1), svg("chev")))], "shot");
  P.over.step = step;
}

// ---------- achievements page ----------
async function drawCups() {
  const head = el("header", "ghead", button("round big", "Back", () => gamesBack(), svg("back2")), el("div", "names", el("h2", "", "Achievements"), el("small", "", "Everything you've earned")));
  P.cups.replaceChildren(head, el("p", "gabout gwait", "Counting your trophies"));
  gBack("", "#ffd76a"); padLight("#ffd76a");
  const t = await invoke("trophies").catch(e => ({ error: String(e) }));
  if (G.view !== "cups") return;
  const progress = (l, open) => el("div", "gprog", ...l.map(g => {
    const bar = el("i", "wbar"); bar.style.setProperty("--v", g.total ? g.earned / g.total : 0);
    return button("gproggame", g.name, () => open?.(g), pic(g.cover || g.icon), el("div", "names", el("b", "", g.name), el("small", "", `${g.earned} of ${g.total}${g.system ? "   ·   " + g.system : ""}`), bar));
  }));
  const kids = [head];
  if (t.ra) {
    const r = t.ra, stat = (v, k) => v != null && el("div", "gstat", el("b", "", (+v).toLocaleString()), el("small", "", k));
    kids.push(el("section", "gcard2", pic(r.pic, "gface"), el("div", "names", el("h2", "", r.user), el("small", "", r.motto || "On RetroAchievements since " + niceDate(r.since))), el("div", "gstats", stat(r.points, "Points"), stat(r.true, "RetroPoints"), stat(r.rank, `Rank, of ${(+r.of || 0).toLocaleString()}`)),
      button("chip", "Open my page", () => invoke("open_link", { url: "https://retroachievements.org/user/" + encodeURIComponent(r.user) }), svg("link"), "Open my page")));
    kids.push(block("Fresh from RetroAchievements", r.fresh?.length ? el("div", "cups", ...r.fresh.map(cupRow)) : el("p", "gabout", "Nothing new lately. Time to play something.")), r.games?.length && block("Lately on your consoles", progress(r.games.filter(g => g.total > 0))));
  } else kids.push(block("RetroAchievements", el("p", "gabout", t.error || "Achievements for older consoles. Link your free account and they show up here and on each game."), button("chip go", "Link RetroAchievements", () => { prefs.tab = "games"; go("settings"); }, svg("link"), "Link my account")));
  if (t.steam) kids.push(t.steam.fresh?.length && block("Latest on Steam", el("div", "cups", ...t.steam.fresh.slice(0, 12).map(cupRow))), block("Your Steam games", progress(t.steam.games, g => { G.shelf = "steam"; openGame(g.id); })));
  P.cups.replaceChildren(...kids.filter(Boolean));
  setTimeout(() => { if (G.view === "cups") $("button", P.cups)?.focus({ preventScroll: true }); }, 30);
}

// ---------- menus inside the launcher ----------
let sheetFrom = null;
function gSheet(kids, cls = "") {
  if (!kids) {
    if (P.over.hidden) return;
    P.over.hidden = true; P.over.replaceChildren(); P.over.step = null; P.over.lucky = false; G.spin = (G.spin || 0) + 1;
    sound("close"); drawHints();
    if (sheetFrom?.isConnected) sheetFrom.focus({ preventScroll: true });
    sheetFrom = null;
    return;
  }
  if (P.over.hidden) sheetFrom = document.activeElement;
  const s = el("div", "gsheet " + cls, ...kids.flat().filter(Boolean));
  P.over.replaceChildren(s); P.over.step = null; P.over.lucky = false;
  if (P.over.hidden) sound("open");
  P.over.hidden = false;
  drawHints();
  setTimeout(() => ($("input[type=text]:not([data-late])", s) || $("button", s))?.focus({ preventScroll: true }), 20);
}
const gRow = (icon, text, fn, hint) => button("row", text, fn, svg(icon), el("span", "", text), hint && el("small", "", hint));
/** Runs something that can go wrong, and says so in the sheet if it does. */
async function tryIt(p) {
  try { return await p; } catch (e) {
    sound("no");
    const s = $(".gsheet", P.over);
    if (s) { $(".say", s)?.remove(); s.append(el("p", "say", String(e))); }
    return null;
  }
}
function sure(b, text, fn) { return () => { if (!b().classList.contains("sure")) { b().classList.add("sure"); $("span", b()).textContent = text; return; } fn(); }; }
function askText(title, value, hint, done) {
  const i = label(el("input", "typed"), title);
  i.type = "text"; i.value = value || ""; i.placeholder = hint || ""; i.maxLength = 300; i.spellcheck = false;
  const ok = () => done(i.value);
  i.onkeydown = e => { if (e.key === "Enter") ok(); };
  gSheet([el("h2", "", title), i, el("div", "foot", button("chip", "Cancel", () => gSheet(null), "Cancel"), button("chip go", "Save", ok, "Save"))]);
  setTimeout(() => i.select(), 40);
}
const setGame = (g, what, value) => tryIt(invoke("game_set", { id: g.id, what, value }).then(() => true));
const renameGame = g => askText("Rename", g.name, "Its full, proper name", async v => { if (v.trim() && await setGame(g, "name", v)) { sound("done"); gSheet(null); } });
async function gamePicture(g, what) {
  const p = await invoke("choose_path", { what: "picture" });
  if (p && await setGame(g, what, p)) sound("done");
}
function gameMenu(g) {
  const full = G.info?.id === g.id ? G.info.game : g, args = G.info?.id === g.id ? G.info.args : null, own = full.own || [];
  let del;
  gSheet([
    el("header", "slim", g.cover && pic(g.cover, "gmini"), el("div", "names", el("h2", "", g.name), el("small", "", `${hours(g.secs)}${g.last ? "   ·   " + ago(g.last) : ""}`))),
    gRow("play", "Play", () => { gSheet(null); playGame(g); }),
    ...(full.discs || []).slice(1).map((_, n) => gRow("disc", "Start with disc " + (n + 2), () => { gSheet(null); playGame(g, n + 1); })),
    flip("star", "Favorite", !!G.data.games.find(x => x.id === g.id)?.fav, v => invoke("game_set", { id: g.id, what: "fav", value: v })),
    gRow("pen", "Rename", () => renameGame(g)),
    gRow("image", "Change cover", () => gamePicture(g, "cover")), gRow("image", "Change background", () => gamePicture(g, "hero")), gRow("image", "Change logo", () => gamePicture(g, "logo")),
    own.some(o => o !== "name") && gRow("undo", "Use the found pictures", async () => { for (const w of ["cover", "hero", "logo"]) if (own.includes(w)) await setGame(g, w, ""); sound("done"); gSheet(null); }),
    args != null && gRow("pulse", "Launch options", () => askText("Launch options", args, "Added when the game starts", async v => { if (await setGame(g, "args", v)) { sound("done"); gSheet(null); } })),
    gRow("search", "Show in Explorer", () => { invoke("game_folder", { id: g.id }); leave(); }),
    gRow("eye", "Hide", () => { setGame(g, "hidden", true); gSheet(null); if (G.view === "game") gamesBack(); }, "Settings can bring it back"),
    del = gRow("x", "Remove from Frosty", sure(() => del, "Remove it? The game stays installed", () => { invoke("game_remove", { id: g.id }); sound("gone"); gSheet(null); if (G.view === "game") gamesBack(); })),
  ]);
}
const setShelf = (s, what, value) => tryIt(invoke("shelf_set", { id: s.id, what, value }).then(() => true));
async function addFolder(s) {
  const n = await tryIt(invoke("shelf_folder", { id: s.id }));
  if (n == null) return;
  sound(n ? "done" : "no");
  gSheet([el("h2", "", n ? (n === 1 ? "1 game added" : n + " games added") : "No new games in there"), el("p", "gabout", n ? "Frosty checks this folder again whenever it looks for games." : s.types ? "" : "The folder is remembered, so games you put there later will show up."), el("div", "foot", button("chip go", "Done", () => gSheet(null), "Done"))]);
}
async function addOne(s) {
  const id = await tryIt(invoke("shelf_file", { id: s.id }));
  if (id) { sound("make"); gSheet(null); }
}
const addGames = s => gSheet([el("h2", "", "Add to " + s.name), gRow("folder", "A folder of games", () => addFolder(s), "Checked again later"), gRow("plus", "One game", () => addOne(s))]);
function shelfMenu(s) {
  if (!s || s.kind === "front") return;
  const move = by => { const ids = G.data.shelves.map(x => x.id), i = ids.indexOf(s.id), vis = shelfList().filter(x => ids.includes(x.id)).map(x => x.id), to = vis[vis.indexOf(s.id) + by]; if (!to) return sound("no"); ids.splice(i, 1); ids.splice(ids.indexOf(to) + (by > 0 ? 1 : 0), 0, s.id); sound("slide"); setShelf(s, "order", ids); };
  let del;
  gSheet([
    el("header", "slim", el("i", "wdot", svg(s.system ? "disc" : "pad")), el("div", "names", el("h2", "", s.name), el("small", "", s.maker ? `${s.maker}, ${s.year}` : "Shelf options"))),
    gRow("folder", "Add a folder of games", () => addFolder(s)), gRow("plus", "Add one game", () => addOne(s)),
    ...(s.folders || []).map(f => gRow("x", "Stop checking " + (f.split("\\").filter(Boolean).pop() || f), () => { setShelf(s, "folders", s.folders.filter(x => x !== f)); gSheet(null); })),
    s.kind !== "store" && gRow(s.system ? "disc" : "play", s.system ? "Emulator" : "Its launcher", async () => { const p = await invoke("choose_path", { what: "exe" }); if (p && await setShelf(s, "player", p)) { sound("done"); gSheet(null); } }, s.player ? s.player.split("\\").pop() : "Choose one"),
    s.system && s.player && gRow("pulse", "Emulator options", () => askText("Emulator options", s.args, "{rom} is where the game goes", async v => { if (await setShelf(s, "args", v)) { sound("done"); gSheet(null); } })),
    gRow("pen", "Rename", () => askText("Rename", s.name, "", async v => { if (v.trim() && await setShelf(s, "name", v)) gSheet(null); })),
    gRow("image", "Change picture", async () => { const p = await invoke("choose_path", { what: "picture" }); if (p && await setShelf(s, "picture", p)) { sound("done"); gSheet(null); } }),
    gRow("music", "Music", () => musicMenu(s), s.music ? musicName(s.music) : "Same as the launcher"),
    s.own && gRow("undo", "Use the usual picture", () => { setShelf(s, "picture", ""); gSheet(null); }),
    el("h3", "", "Color"), colors(s.color, (c, keep) => { if (c && keep) return setShelf(s, "color", c); }),
    el("div", "gpair", button("chip", "Move left", () => move(-1), svg("back2"), "Move left"), button("chip", "Move right", () => move(1), "Move right", svg("chev"))),
    gRow("eye", "Hide this shelf", () => { setShelf(s, "hidden", true); gSheet(null); if (G.view !== "slices") gamesGo("slices"); }, "Settings can bring it back"),
    s.kind !== "store" && (del = gRow("trash", "Remove this shelf", sure(() => del, "Remove it? Your files stay", () => { setShelf(s, "remove", true); sound("gone"); gSheet(null); gamesGo("slices"); }))),
  ]);
}
async function addShelf() {
  const all = await invoke("games_systems"), have = new Set(G.data.shelves.filter(s => !s.hidden).map(s => s.id)), list = el("div", "gpick"), find = label(el("input"), "Find a console");
  find.type = "text"; find.placeholder = "Find a console"; find.spellcheck = false; find.dataset.late = "";
  const land = id => { gSheet(null); invoke("games_state").then(d => { takeGames(d); G.at = Math.max(0, shelfList().findIndex(s => s.id === id)); G.shelf = id; gamesGo("grid"); }); };
  const fill = () => list.replaceChildren(...all.filter(s => !have.has(s.id) && norm(s.name + " " + s.maker).includes(norm(find.value))).map(s => {
    const b = button("chip", s.name, async () => { const id = await tryIt(invoke("shelf_new", { system: s.id, name: "", color: s.color, player: "" })); if (id) { sound("make"); land(id); } }, el("i", "gdot"), s.name);
    b.style.setProperty("--c", s.color);
    return b;
  }));
  find.oninput = fill; fill();
  gSheet([el("h2", "", "Add a shelf"), gRow("pad", "Another launcher, or a shelf of your own", ownShelf, "Any program"), el("h3", "", "A console, played with an emulator"), el("label", "filter wide", svg("search"), find), list], "wide");
}
function ownShelf() {
  let color = COLORS[1], player = "";
  const name = label(el("input", "typed"), "Name"), prog = el("span", "", "Choose its program");
  name.type = "text"; name.placeholder = "Such as itch.io or Emulators"; name.maxLength = 40; name.spellcheck = false;
  const ok = async () => {
    const id = await tryIt(invoke("shelf_new", { system: "", name: name.value, color, player }));
    if (!id) return;
    sound("make"); gSheet(null);
    takeGames(await invoke("games_state"));
    G.at = Math.max(0, shelfList().findIndex(s => s.id === id)); G.shelf = id;
    gamesGo("grid");
  };
  name.onkeydown = e => { if (e.key === "Enter") ok(); };
  gSheet([el("h2", "", "A shelf of your own"), name,
    button("row", "Choose its program", async () => { const p = await invoke("choose_path", { what: "exe" }); if (p) { player = p; prog.textContent = p.split("\\").pop(); if (!name.value) name.value = prog.textContent.replace(/\.exe$/i, ""); } }, svg("play"), prog, el("small", "", "If it has one")),
    el("h3", "", "Color"), colors(color, c => { if (c) color = c; }), el("div", "foot", button("chip", "Cancel", () => gSheet(null), "Cancel"), button("chip go", "Create", ok, "Create"))]);
}

// ---------- surprise me ----------
/** Picks a game, mostly ones you haven't got to yet, after a quick shuffle of covers. */
function surprise() {
  const open = new Set(G.data?.shelves.filter(s => !s.hidden).map(s => s.id)), all = (G.view === "grid" ? gamesOn(G.shelf) : gamesOn("all")).filter(g => open.has(g.shelf));
  if (!all.length) return sound("no");
  const now = Date.now() / 1000, seen = G.seen ??= [], odds = all.map(g => (!g.last && g.secs < 60 ? 6 : now - g.last > 60 * 86400 ? 2 : now - g.last < 3 * 86400 ? .3 : 1) * (seen.includes(g.id) ? .02 : 1));
  let r = Math.random() * odds.reduce((a, b) => a + b, 0), n = 0;
  while (n < all.length - 1 && (r -= odds[n]) > 0) n++;
  const g = all[n], drawn = all.filter(x => x.cover), run = G.spin = (G.spin || 0) + 1, s = shelfOf(g.shelf);
  seen.push(g.id); if (seen.length > 12) seen.shift();
  const box = el("div", "gpickbox"), name = el("h2", "", " "), sub = el("p", "gabout", " "), row = el("div", "foot",
    button("chip", "Another", () => surprise(), svg("dice"), "Another"), button("chip", "Details", () => { gSheet(null); G.shelf = g.shelf; openGame(g.id); }, "Details"), button("chip go gplaynow", "Play", () => { gSheet(null); playGame(g); }, svg("play"), "Play"));
  gSheet([box, name, sub, row], "lucky");
  P.over.lucky = true; drawHints();
  const show = (x, last) => {
    const c = el("span", "gpic", el("b", "", x.name), x.cover && pic(x.cover));
    c.querySelector("img")?.setAttribute("loading", "eager");
    c.style.setProperty("--shape", shelfOf(x.shelf)?.shape || .667);
    c.classList.toggle("won", last);
    box.replaceChildren(...[box.lastChild, c].filter(Boolean));
  };
  const land = () => {
    show(g, true);
    name.textContent = g.name;
    sub.textContent = [s?.name, g.secs >= 60 ? hours(g.secs) + " played" : "Not played yet"].filter(Boolean).join("   ·   ");
    row.classList.add("on");
    gBack(g.hero || g.cover, s?.color || "#a9d8ff");
    sound("done");
    $(".gplaynow", row).focus({ preventScroll: true });
  };
  if (calm.matches || drawn.length < 3) return land();
  let i = 0;
  (function next() {
    if (run !== G.spin || P.over.hidden || !box.isConnected) return;
    if (i === 10) return land();
    show(drawn[Math.floor(Math.random() * drawn.length)]);
    sound("tick");
    setTimeout(next, (58 + i * i * 2.6) * pace());
    i++;
  })();
}

// ---------- what's going on ----------
function drawBusy(b) {
  if (!P) return;
  const w = b?.look || b?.art;
  P.status.classList.toggle("on", !!w);
  if (!w) return;
  if (!P.status.firstChild) P.status.append(el("i", "gspin"), el("span"), el("small"));
  P.status.children[1].textContent = w.text;
  P.status.children[2].textContent = w.of === 100 ? w.done + "%" : w.of ? `${w.done + 1} of ${w.of}` : w.done ? w.done + " found" : "";
}
function drawEmpty() {
  const e = $(".gempty", P.slices), d = G.data, none = d && !d.games.length;
  e?.remove();
  if (!none) return;
  P.slices.append(el("div", "gempty glass", svg("pad"), el("h2", "", d.search ? "No games found yet" : "Let's find your games"),
    el("p", "", d.search ? "Add a folder or a shelf below, or let Frosty look again." : "Frosty can look through this PC for Steam, Xbox, EA and other launchers, and for emulators and their games. Nothing leaves your PC."),
    el("div", "wbtns", button("chip go", "Look for my games", () => { sound("on"); d.search ? invoke("games_look") : invoke("games_allow", { what: "search", yes: true }); }, svg("search"), d.search ? "Look again" : "Look for my games"), button("chip", "Add a shelf", () => addShelf(), "Add a shelf"))));
}
if (kind === "stage") {
  me.listen("games", e => { takeGames(e.payload); if (P && stage.open) { redrawGames(); drawEmpty(); } });
  me.listen("games-busy", e => drawBusy(e.payload));
  me.listen("game", e => { if (P && e.payload.what !== "starting") { clearTimeout(G.starting); P.start.hidden = true; musicSync(); } });
}
if (kind === "home") me.listen("games", () => { for (const w of homeWidgets()) w.refresh?.(); });

/** Keys while the launcher is showing. True when it was used. */
function gamesKey(e) {
  const typing = document.activeElement?.matches("input, textarea"), k = e.key;
  if (k === "Escape") { if (!gamesBack()) leave(); return true; }
  if (!P.start.hidden) return true;
  if (!P.over.hidden) {
    if (P.over.step && /Arrow(Left|Right)/.test(k)) { P.over.step(k === "ArrowLeft" ? -1 : 1); return true; }
    if (/Arrow(Up|Down)/.test(k) || (/Arrow/.test(k) && !typing && !document.activeElement?.matches("[type=range]"))) { e.preventDefault(); spatial(k.slice(5).toLowerCase()); return true; }
    return false;
  }
  if (typing) return false;
  if (G.view === "slices") {
    if (k === "ArrowLeft") pickSlice(G.at - 1);
    else if (k === "ArrowRight") pickSlice(G.at + 1);
    else if (k === "Home") pickSlice(0);
    else if (k === "End") pickSlice(shelfList().length - 1);
    else if (k === "Enter" || k === "ArrowDown") { if (document.activeElement?.closest(".gempty, .gtop, nav")) return false; e.preventDefault(); enterShelf(); }
    else if (k.length === 1 && k !== " " && !e.ctrlKey && !e.altKey && gamesOn("all").length) { e.preventDefault(); G.shelf = "all"; gamesGo("grid"); P.find.value = G.q = k; P.find.focus(); drawGrid(); }
    else return false;
    return true;
  }
  if (k === "Backspace") return gamesBack();
  if (/^Arrow/.test(k)) { e.preventDefault(); spatial(k.slice(5).toLowerCase()); return true; }
  if (G.view === "grid" && k.length === 1 && k !== " " && !e.ctrlKey && !e.altKey) { P.find.focus(); return false; }
  return false;
}
