"use strict";
// Controllers, everywhere in Frosty. The app reads PlayStation and Xbox pads itself and sends
// what was pressed; any other pad is read here, by the page.
const PAD = { list: [], used: false, osk: null };
const SHAPES = { a: "M6.500 6.500l11 11M17.500 6.500l-11 11", b: "M12 5a7 7 0 1 0 0 14 7 7 0 0 0 0-14", x: "M6 6h12v12H6z", y: "M12 5.500 19 18H5z" };
/** The button as it looks on the pad in your hands. */
function padKey(b) {
  const sony = PAD.list[0]?.kind?.startsWith("ps"), words = { l1: sony ? "L1" : "LB", r1: sony ? "R1" : "RB", menu: sony ? "Options" : "Menu" };
  if (words[b]) return el("kbd", "", words[b]);
  if (!sony) return el("kbd", "k" + b, b.toUpperCase());
  const s = document.createElementNS(NS, "svg"), p = document.createElementNS(NS, "path");
  s.setAttribute("viewBox", "0 0 24 24"); s.setAttribute("aria-hidden", "true"); p.setAttribute("d", SHAPES[b]); s.append(p);
  return el("kbd", "ks k" + b, s);
}
function drawHints() {
  if (!P) return;
  const over = !P.over.hidden, pad = PAD.list.length > 0 && PAD.used, k = (b, key, t) => el("span", "", pad ? padKey(b) : el("kbd", "", key), t);
  const l = over && P.over.lucky ? [k("a", "Enter", "Choose"), pad && k("y", "", "Another"), k("b", "Esc", "Close")] : over ? [k("a", "Enter", "Choose"), k("b", "Esc", "Close")]
    : G.view === "slices" ? [k("a", "Enter", "Open"), pad && k("y", "", "Surprise me"), pad && k("x", "", "Options"), k("b", "Esc", "Close")]
    : G.view === "grid" ? [k("a", "Enter", "Select"), pad && k("y", "", "Favorite"), pad && k("x", "", "Options"), k("b", "Esc", "Back")]
    : G.view === "game" ? [k("a", "Enter", "Choose"), pad && k("y", "", "Favorite"), pad && k("x", "", "Options"), k("b", "Esc", "Back")] : [k("b", "Esc", "Back")];
  P.hints.replaceChildren(...l.filter(Boolean), pad ? el("span", "", padKey("l1"), padKey("r1"), "Pages") : "");
}
function drawPads() {
  if (!P) return;
  P.pads.replaceChildren(...PAD.list.map(p => {
    const e = el("span", "gpad" + (p.battery != null && p.battery <= 15 && !p.charging ? " low" : ""), svg("pad"), p.battery != null && el("small", "", p.battery + "%" + (p.charging ? " +" : "")));
    e.title = ({ ps4: "DualShock 4", ps5: "DualSense", xbox: "Xbox controller" }[p.kind] || "Controller") + (p.charging ? ", charging" : "");
    return e;
  }));
  drawHints();
}
const usePad = on => { if (PAD.used === on) return; PAD.used = on; document.documentElement.classList.toggle("usepad", on); if (kind === "stage") drawHints(); };

// ---------- moving around ----------
const CAN = "button:not(:disabled), input, textarea, .tile-fs, .task, .cup, [role=tab]";
/** Only what's really on offer: the top-most thing that's open. */
function padScope() {
  if (PAD.osk) return PAD.osk;
  if (kind === "panel") return $(".inner");
  if (document.documentElement.classList.contains("intro-on")) return S.intro;
  if (typeof C !== "undefined" && C.box && !C.box.hidden) return C.box;
  if (stage.page === "games") return !P.over.hidden ? P.over : P.views[G.view];
  return $(".page.here");
}
const shows = e => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && !e.closest("[inert], [hidden]") && getComputedStyle(e).visibility !== "hidden"; };
/** Goes to the nearest thing in a direction, whatever the layout. */
function spatial(dir) {
  const scope = padScope(), dx = { left: -1, right: 1 }[dir] || 0, dy = { up: -1, down: 1 }[dir] || 0;
  if (!scope) return false;
  // Among thousands of covers, only the ones around matter.
  const here = document.activeElement?.closest(".ggrid > .gcard"), row = here && [...here.parentNode.children], at = row?.indexOf(here);
  const near = row && scope.contains(here) ? [...row.slice(Math.max(0, at - 40), at + 41), ...(at < 40 ? $(".ghead", scope).querySelectorAll(CAN) : [])] : [...scope.querySelectorAll(CAN)];
  const all = near.filter(shows), cur = scope.contains(document.activeElement) && document.activeElement !== scope ? document.activeElement : $(".sel", scope);
  if (!all.length) return false;
  let best = null;
  if (!cur || !all.includes(cur)) best = $(".gplay, .chip.go", scope) || all.find(e => { const r = e.getBoundingClientRect(); return r.top >= 0 && r.top < innerHeight; }) || all[0];
  else {
    const c = cur.getBoundingClientRect();
    let cost = 1e9;
    for (const e of all) {
      if (e === cur || cur.contains(e) || e.contains(cur)) continue;
      const r = e.getBoundingClientRect();
      // From edge to edge ahead, and how far off to the side it is.
      const along = dx > 0 ? r.left - c.right : dx < 0 ? c.left - r.right : dy > 0 ? r.top - c.bottom : c.top - r.bottom;
      const mid = dx ? (r.left + r.right - c.left - c.right) * dx : (r.top + r.bottom - c.top - c.bottom) * dy;
      if (mid <= 2 || along < -Math.min(dx ? c.width : c.height, dx ? r.width : r.height) * .5) continue;
      const lap = dx ? Math.min(r.bottom, c.bottom) - Math.max(r.top, c.top) : Math.min(r.right, c.right) - Math.max(r.left, c.left);
      const off = lap > 0 ? 0 : -lap, center = dx ? Math.abs(r.top + r.bottom - c.top - c.bottom) / 2 : Math.abs(r.left + r.right - c.left - c.right) / 2;
      const v = Math.max(0, along) + off * 3 + center * .3 + (dx && lap <= 0 ? 400 : 0);
      if (v < cost) { cost = v; best = e; }
    }
  }
  if (!best) return false;
  if (best.classList.contains("tile-fs")) { best.tabIndex = -1; choose(best); }
  best.focus({ preventScroll: true });
  best.scrollIntoView({ block: "nearest", inline: "nearest", behavior: calm.matches ? "auto" : "smooth" });
  sound("hover");
  return true;
}
const midOfScreen = e => { const r = e.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; };
function press(e) {
  if (!e) return;
  if (e.classList.contains("tile-fs")) return enter(e);
  if (e.matches("input[type=text], textarea")) return openOsk(e);
  if (e.matches("input[type=range]")) return;
  e.click();
}
function padPress(b, again) {
  usePad(true);
  const dir = ["up", "down", "left", "right"].includes(b), f = document.activeElement, root = document.documentElement;
  if (PAD.osk) return oskPress(b, dir);
  if (kind === "panel") {
    if (b === "b") return shut();
    if (dir) { if (nudge(f, b)) return; return void (spatial(b) || (again || sound("no"))); }
    if (b === "a") return press(f);
    return;
  }
  if (!stage.open) return;
  if (root.classList.contains("intro-on")) {
    if (b === "a") return (S.intro.contains(f) && f.matches("button") ? f : $(".chip.go", S.intro))?.click();
    if (b === "b") return introAt ? introStep(-1) : leave();
    return void (dir && spatial(b));
  }
  if ((b === "l1" || b === "r1") && !(stage.page === "games" && !P.over.hidden)) return go(PAGES[(PAGES.indexOf(stage.page) + (b === "l1" ? PAGES.length - 1 : 1)) % PAGES.length]);
  if (stage.page === "games") {
    if (!P.start.hidden) { if (b === "b") P.start.hidden = true; return; }
    if (b === "b") return void (gamesBack() || leave());
    if (!P.over.hidden) {
      if (P.over.step && (b === "left" || b === "right")) return P.over.step(b === "left" ? -1 : 1);
      if (dir) return void (nudge(f, b) || spatial(b));
      if (b === "y" && P.over.lucky) return surprise();
      if (b === "a") return press(f);
      return;
    }
    if (b === "view") return gamesGo("cups");
    if (G.view === "slices") {
      const s = shelfList()[G.at], ask = $(".gempty", P.slices);
      if (ask && (b === "up" || ask.contains(f))) { if (b === "a") return press(f); if (b === "b" || b === "down") return f.blur(); if (dir) { const l = [...ask.querySelectorAll("button")]; return l[(l.indexOf(f) + 1) % l.length].focus(); } }
      if (b === "left" || b === "right") { if (!pickSlice(G.at + (b === "left" ? -1 : 1)) && again) return; return; }
      if (b === "l2") return void pickSlice(Math.max(0, G.at - 5));
      if (b === "r2") return void pickSlice(Math.min(shelfList().length - 1, G.at + 5));
      if (b === "y") return surprise();
      if (b === "a" || b === "down") return enterShelf();
      if ((b === "x" || b === "menu") && s && s.kind !== "add") return shelfMenu(s);
      return;
    }
    const g = f?.game || (G.view === "game" && G.info?.game);
    if (b === "y" && g) return toggleFav(g);
    if ((b === "x" || b === "menu") && g) return gameMenu(g);
    if ((b === "x" || b === "menu") && G.view === "grid") return shelfMenu(G.data.shelves.find(s => s.id === G.shelf));
    if (b === "l2" || b === "r2") return void P.views[G.view].querySelector(".gscroll, .ggrid").scrollBy({ top: (b === "r2" ? .8 : -.8) * innerHeight, behavior: "smooth" });
    if (dir) return void (spatial(b) || (again || sound("no")));
    if (b === "a") return press(f);
    return;
  }
  if (b === "b") { if (stage.page === "files" && files.data?.crumbs.length > 1) return upOne(); return leave(); }
  if (dir) return void (nudge(f, b) || spatial(b) || (again || sound("no")));
  if (b === "a") return press(f?.matches(CAN) ? f : files.sel);
  // Right-click menus open where the mouse is, so it goes there first.
  if ((b === "x" || b === "menu") && f?.matches(CAN)) invoke("pad_point", midOfScreen(f)).then(() => f.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true })));
}
/** Left and right move a slider you're on. */
function nudge(e, b) {
  if (!e?.matches?.("input[type=range]") || (b !== "left" && b !== "right")) return false;
  const step = Math.max(+e.step || 1, (e.max - e.min) / 40);
  e.value = +e.value + (b === "left" ? -step : step);
  e.dispatchEvent(new Event("input", { bubbles: true }));
  clearTimeout(e.kept);
  e.kept = setTimeout(() => e.dispatchEvent(new Event("change", { bubbles: true })), 250);
  return true;
}
function padScroll([x, y]) {
  if (kind === "stage" && stage.page === "games" && G.view === "slices" && P.over.hidden) return tipStick(x, y);
  let e = document.activeElement?.closest?.(".gscroll, .ggrid, .scroll, .gsheet, .inner, .tlist, .results") || padScope()?.querySelector(".gscroll, .ggrid, .scroll, .gsheet, .tlist") || padScope();
  e?.scrollBy(x, y);
}

// ---------- typing ----------
const KEYS = ["1234567890", "qwertyuiop", "asdfghjkl'", "zxcvbnm-.:"];
function openOsk(input) {
  let big = false;
  const row = l => el("div", "", ...[...l].map(c => button("okey", c, () => put(big ? c.toUpperCase() : c), c)));
  const put = c => { input.setRangeText(c, input.selectionStart, input.selectionEnd, "end"); input.dispatchEvent(new Event("input", { bubbles: true })); show.textContent = input.value; };
  const back = () => { const at = input.selectionStart; if (at === input.selectionEnd && at) input.setSelectionRange(at - 1, at); put(""); };
  const show = el("p", "oshow", input.value), box = PAD.osk = el("div", "osk", el("div", "osheet", show, ...KEYS.map(row),
    el("div", "", button("okey wide", "Shift", () => { big = !big; box.classList.toggle("big", big); }, svg("up")), button("okey space", "Space", () => put(" "), "Space"), button("okey wide", "Delete", back, svg("back")), button("okey wide eq", "Done", () => closeOsk(true), "Done"))));
  box.input = input; box.erase = back; box.space = () => put(" ");
  input.setSelectionRange(input.value.length, input.value.length);
  view.append(box);
  sound("open");
  box.querySelectorAll(".okey")[10].focus();
}
function closeOsk(done) {
  const i = PAD.osk?.input;
  PAD.osk?.remove(); PAD.osk = null;
  sound("close");
  i?.focus({ preventScroll: true });
  if (done && i) { i.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })); i.dispatchEvent(new Event("change", { bubbles: true })); }
}
function oskPress(b, dir) {
  if (dir) return void spatial(b);
  if (b === "b") return closeOsk(false);
  if (b === "x") return PAD.osk.erase();
  if (b === "y") return PAD.osk.space();
  if (b === "menu") return closeOsk(true);
  if (b === "a") document.activeElement?.click();
}

// ---------- pads the app doesn't read itself ----------
const PLAIN = ["a", "b", "x", "y", "l1", "r1", "l2", "r2", "view", "menu", "l3", "r3", "up", "down", "left", "right"];
const plain = { held: {}, next: 0 };
function plainPads() {
  setTimeout(() => {
    const live = kind === "stage" ? stage.open : document.documentElement.classList.contains("in");
    if (!live || PAD.list.some(p => p.kind !== "plain")) return void setTimeout(plainPads, 1200);
    const g = [...(navigator.getGamepads?.() || [])].find(p => p?.connected);
    if (!g) return void setTimeout(plainPads, 900);
    if (!PAD.list.length) { PAD.list = [{ kind: "plain" }]; if (kind === "stage") drawPads(); }
    const now = performance.now(), on = {};
    PLAIN.forEach((b, i) => { if (g.buttons[i]?.pressed) on[b] = true; });
    const [x = 0, y = 0, rx = 0, ry = 0] = g.axes;
    if (Math.max(Math.abs(x), Math.abs(y)) > .6) on[Math.abs(x) > Math.abs(y) ? (x > 0 ? "right" : "left") : y > 0 ? "down" : "up"] = true;
    if (Math.max(Math.abs(rx), Math.abs(ry)) > .2) padScroll([rx * 24, ry * 24]);
    for (const b in on) {
      const d = PLAIN.indexOf(b) >= 12;
      if (!plain.held[b]) { padPress(b, false); if (d) plain.next = now + 360; } else if (d && now > plain.next) { plain.next = now + 100; padPress(b, true); }
    }
    plain.held = on;
    plainPads();
  }, 16);
}
if (kind === "stage" || kind === "panel") {
  me.listen("pad", e => { try { padPress(e.payload.b, e.payload.again); } catch (x) { note("pad: " + (x.stack || x)); } });
  me.listen("padscroll", e => padScroll(e.payload));
  me.listen("pads", e => { PAD.list = e.payload; if (kind === "stage") drawPads(); });
  invoke("pads").then(p => { if (p?.list) { PAD.list = p.list; if (kind === "stage") drawPads(); } }).catch(() => {});
  let mx = 0, my = 0;
  addEventListener("pointermove", e => { if (Math.hypot(e.screenX - mx, e.screenY - my) > 4) usePad(false); mx = e.screenX; my = e.screenY; });
  addEventListener("keydown", e => { if (PAD.osk && e.key === "Escape") { e.stopImmediatePropagation(); closeOsk(false); } else if (e.isTrusted) usePad(false); }, true);
  plainPads();
}
