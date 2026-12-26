"use strict";
// Start, Files, Search, Tasks and Settings side by side. Changing page slides the whole scene.
const PAGES = ["start", "files", "search", "tasks", "settings"];
const stage = { page: "start", open: false, sel: 0, hits: [], tasks: [], history: [], sort: "cpu", only: true, q: "" };
const leave = () => invoke("close_stage");
let S = null; // the parts that get updated

function buildStage() {
  const nav = el("nav", "glass", el("i", "pill"), ...[["apps", "Apps"], ["folder", "Files"], ["search", "Search"], ["pulse", "Tasks"], ["gear", "Settings"]].map(([i, t], n) =>
    button("", t, () => go(PAGES[n]), svg(i), el("span", "", t))));
  S = {
    nav, back: el("div", "dimmer"), track: el("div", "track"),
    // start
    pinned: el("div", "appgrid"), all: el("div", "appgrid"), power: el("div", "power"),
    // search
    q: label(el("input", ""), "Search apps, files and settings"), out: el("div", "results"),
    // tasks
    cards: el("div", "cards"), list: el("div", "tlist"), tq: label(el("input"), "Filter tasks"),
  };
  S.q.placeholder = "Search apps, files and settings";
  S.tq.placeholder = "Filter";
  for (const i of [S.q, S.tq]) { i.type = "text"; i.spellcheck = false; i.autocomplete = "off"; }

  const start = el("section", "page start", el("div", "sheet glass",
    button("find", "Search", () => go("search"), svg("search"), el("span", "", "Type to search")),
    el("div", "scroll", el("h3", "", "Pinned"), S.pinned, el("h3", "", "All apps"), S.all),
    el("footer", "", el("span", "user", el("b", "", (user[0] || "F").toUpperCase()), user), S.power)));
  const search = el("section", "page search", el("label", "searchbox glass", svg("search"), S.q), S.out);
  const head = el("div", "thead", ...[["name", "Name"], ["cpu", "CPU"], ["mem", "Memory"]].map(([k, t]) => {
    const b = button("", "Sort by " + t, () => { stage.sort = k; drawTasks(); }, t);
    b.dataset.sort = k;
    return b;
  }), el("span"));
  const only = button("chip", "Show background tasks", () => { stage.only = !stage.only; drawTasks(); }, el("span"));
  S.only = only;
  const tasks = el("section", "page tasks", el("div", "sheet glass", S.cards,
    el("div", "tools", el("label", "filter", svg("search"), S.tq), el("span", "tright", only, button("chip go", "Clean up", openClean, svg("broom"), "Clean up"))), head, S.list, cleanSheet()));
  S.track.append(start, filesPage(), search, tasks, settingsPage());
  S.intro = introSheet();
  S.track.childNodes.forEach((p, n) => {
    p.style.setProperty("--n", n); p.onmousedown = e => { if (e.target === p || e.target === S.out) leave(); }; });
  view.replaceChildren(S.back, S.track, nav, S.intro);

  S.q.oninput = () => runSearch(S.q.value);
  S.tq.oninput = drawTasks;
  drawPower();
}

function go(page, from) {
  const i = PAGES.indexOf(page);
  if (i < 0) return;
  stage.page = page;
  document.documentElement.classList.remove("intro-on");
  if (!from) sound("slide");
  S.track.style.setProperty("--at", i);
  S.nav.style.setProperty("--at", i);
  [...S.nav.querySelectorAll("button")].forEach((b, n) => b.setAttribute("aria-current", n === i));
  S.track.childNodes.forEach((p, n) => { p.classList.toggle("here", n === i); p.inert = n !== i; });
  if (page === "search") S.q.focus({ preventScroll: true });
  else document.activeElement?.blur();
  if (page === "start") drawStart();
  if (page === "tasks") drawTasks();
  if (page === "files") goFolder(files.path);
  if (page === "settings") settingsTab();
  if (!from) note("slide to " + page);
  if (!from) invoke("stage_page", { page });
}

// ---------- start ----------
const launchTile = (id, name, fn) => {
  const b = label(el("button", "tileapp", appIcon(id, name), el("span", "", name)), name);
  b.onclick = fn;
  return b;
};
let allNames = "";
async function drawStart() {
  S.pinned.replaceChildren(...apps.items.filter(i => i.pinned).map(i => launchTile(i.id, i.name, () => { invoke("launch_app", { id: i.id }); leave(); })));
  const list = await invoke("all_apps"), key = list.map(a => a.id).join();
  if (key === allNames) return;
  allNames = key;
  // Icons load as they scroll into view, so hundreds of apps cost nothing up front.
  const io = new IntersectionObserver(es => es.forEach(e => {
    if (!e.isIntersecting) return;
    io.unobserve(e.target);
    e.target.firstChild.replaceWith(appIcon(e.target.app.id, e.target.app.name));
  }), { root: $(".start .scroll"), rootMargin: "240px" });
  S.all.replaceChildren(...list.map(a => {
    const b = label(el("button", "tileapp", el("b", "ico", (a.name[0] || "?").toUpperCase()), el("span", "", a.name)), a.name);
    b.app = a;
    b.onclick = () => invoke("open_result", { id: a.id });
    io.observe(b);
    return b;
  }));
}
function drawPower() {
  // Restart, shut down and sign out close your work, so they take a second click.
  const items = [["lock", "Lock"], ["moon", "Sleep", "sleep"], ["out", "Sign out", "signout"], ["restart", "Restart"], ["power", "Shut down", "shutdown"]];
  S.power.replaceChildren(...items.map(([icon, name, what = icon]) => {
    const b = button("round", name, () => {
      const sure = ["lock", "sleep"].includes(what) || b.classList.contains("sure");
      if (sure) return invoke("power", { what });
      S.power.querySelectorAll(".sure").forEach(x => x.reset());
      b.classList.add("sure");
      b.replaceChildren(svg(icon), el("span", "", name + "?"));
      b.timer = setTimeout(b.reset, 3000);
    }, svg(icon));
    b.title = name;
    b.reset = () => { clearTimeout(b.timer); b.classList.remove("sure"); b.replaceChildren(svg(icon)); };
    return b;
  }));
}

// ---------- search ----------
let asked = 0;
async function runSearch(q) {
  stage.q = q;
  const n = ++asked;
  const r = q.trim() ? await invoke("search_for", { q }) : null;
  if (n !== asked) return; // a newer letter is already being looked up
  stage.sel = 0;
  stage.hits = [];
  let i = 0;
  const add = (e, id, run) => {
    const at = stage.hits.push({ e, run }) - 1;
    e.style.setProperty("--i", Math.min(i++, 14));
    e.onclick = run;
    e.onmousemove = () => { if (stage.sel !== at) { stage.sel = at; mark(false); } };
    return e;
  };
  const open = id => () => invoke("open_result", { id });
  const line = h => {
    const folder = r.folders.includes(h) && (() => { files.path = h.id.slice(5); go("files"); });
    const e = add(label(el("button", "hit", appIcon(h.id, h.name), el("span", "", el("em", "", h.name), el("small", "", h.sub))), h.name), h.id, folder || open(h.id));
    if (h.id.startsWith("file:")) { e.title = "Right-click to show in folder"; e.oncontextmenu = () => invoke("reveal", { id: h.id }); }
    return e;
  };
  const group = (name, cls, kids) => kids.length ? el("div", "group glass " + cls, el("h3", "", name), el("div", "body", ...kids)) : null;
  if (!r) {
    const kids = apps.items.filter(x => x.pinned).slice(0, 12).map(x => add(launchTile(x.id, x.name), x.id, () => { invoke("launch_app", { id: x.id }); leave(); }));
    S.out.replaceChildren(...[group("Quick launch", "wide apps", kids)].filter(Boolean));
  } else {
    const web = add(label(el("button", "hit web", svg("web"), el("span", "", el("em", "", q.trim()), el("small", "", "Search the web"))), "Search the web"), "", open("web:" + q.trim()));
    const parts = [
      group("Apps", "wide apps", r.apps.map(h => add(launchTile(h.id, h.name), h.id, open(h.id)))),
      group("Files", "", r.files.map(line)),
      el("div", "stack", ...[group("Folders", "", r.folders.map(line)), group("Settings", "", r.settings.map(line)), el("div", "group glass", web)].filter(Boolean)),
    ].filter(Boolean);
    // Selection follows what's on screen, and the web is always the last resort.
    S.out.replaceChildren(...parts);
    const seen = [...S.out.querySelectorAll("button")];
    stage.hits.sort((a, b) => seen.indexOf(a.e) - seen.indexOf(b.e));
    stage.hits.forEach((h, at) => { h.e.onmousemove = () => { if (stage.sel !== at) { stage.sel = at; mark(false); } }; });
  }
  S.out.scrollTop = 0;
  mark(false);
}
function mark(scroll) {
  stage.hits.forEach((h, i) => h.e.classList.toggle("sel", i === stage.sel));
  if (scroll) stage.hits[stage.sel]?.e.scrollIntoView({ block: "nearest", behavior: "smooth" });
}
/** Arrow keys move to the nearest result in that direction, whatever the layout. */
function move(dx, dy) {
  const cur = stage.hits[stage.sel]?.e.getBoundingClientRect();
  if (!cur) return;
  const cx = cur.left + cur.width / 2, cy = cur.top + cur.height / 2;
  let best = -1, cost = 1e9;
  stage.hits.forEach((h, i) => {
    const r = h.e.getBoundingClientRect(), x = r.left + r.width / 2 - cx, y = r.top + r.height / 2 - cy;
    const along = dx ? x * dx : y * dy, across = Math.abs(dx ? y : x);
    if (i !== stage.sel && along > 4 && along + across * 2.2 < cost) { cost = along + across * 2.2; best = i; }
  });
  if (best >= 0) { stage.sel = best; mark(true); }
}

// ---------- tasks ----------
function spark(values, max = 100) {
  const s = document.createElementNS(NS, "svg"), n = 40;
  s.setAttribute("viewBox", `0 0 ${n - 1} 32`);
  s.setAttribute("preserveAspectRatio", "none");
  const v = [...Array(Math.max(0, n - values.length)).fill(0), ...values.slice(-n)];
  const pts = v.map((y, x) => `${x} ${(31 - Math.min(y / max, 1) * 29).toFixed(1)}`).join("L");
  for (const [d, c] of [[`M0 32L${pts}L${n - 1} 32Z`, "area"], [`M${pts}`, "line"]]) {
    const p = document.createElementNS(NS, "path");
    p.setAttribute("d", d); p.setAttribute("class", c);
    s.append(p);
  }
  return s;
}
const netHist = [];
function drawCards() {
  const v = vitals;
  if (!v || !S) return;
  const h = stage.history, col = i => h.map(x => x[i]);
  const card = (icon, name, big, sub, line) => el("div", "stat", el("div", "", icon, el("span", "", name)), el("strong", "", big), el("small", "", sub), line);
  S.cards.replaceChildren(...[
    card(svg("cpu"), "CPU", v.cpu + "%", "All cores", spark(col(0))),
    card(svg("ram"), "Memory", v.ram + "%", `${bytes(v.ram_used)} of ${bytes(v.ram_total)}`, spark(col(1))),
    v.gpu != null && card(svg("gpu"), "Graphics", v.gpu + "%", "Busiest engine", spark(col(2))),
    card(netIcon(v.net), netName(v.net), bytes(v.down) + "/s", `${bytes(v.up)}/s up`, spark(netHist, Math.max(...netHist, 1e5))),
  ].filter(Boolean));
}
const rows = new Map();
function drawTasks() {
  if (!S) return;
  const f = S.tq.value.trim().toLowerCase(), k = stage.sort;
  S.only.lastChild.textContent = stage.only ? "Show background tasks" : "Show only apps";
  S.only.setAttribute("aria-label", S.only.lastChild.textContent);
  document.querySelectorAll("[data-sort]").forEach(b => b.classList.toggle("on", b.dataset.sort === k));
  const list = stage.tasks.filter(t => (f ? t.name.toLowerCase().includes(f) : !stage.only || t.app))
    .sort((a, b) => (k === "name" ? a.name.localeCompare(b.name) : b[k] - a[k] || b.mem - a.mem));
  const live = new Set(list.map(t => t.id));
  for (const [id, r] of rows) if (!live.has(id)) { r.remove(); rows.delete(id); }
  list.forEach((t, i) => {
    let r = rows.get(t.id);
    if (!r) {
      const end = t.locked ? el("span", "lockd", "Windows") : button("chip end", "End " + t.name, () => {
        if (!end.classList.contains("sure")) {
          end.classList.add("sure"); end.textContent = "Sure?";
          setTimeout(() => { end.classList.remove("sure"); end.textContent = "End"; }, 2500);
          return;
        }
        invoke("end_task", { id: t.id });
        r.classList.add("going");
      }, "End");
      r = el("div", "task", el("div", "who", appIcon(t.id, t.name), el("em"), el("small")), el("span", "cpu"), el("span", "mem"), end);
      rows.set(t.id, r);
    }
    $("em", r).textContent = t.name;
    $("small", r).textContent = t.count > 1 ? t.count : "";
    $(".cpu", r).textContent = t.cpu.toFixed(1) + "%";
    $(".cpu", r).style.setProperty("--load", Math.min(t.cpu / 40, 1));
    $(".mem", r).textContent = bytes(t.mem);
    // Leave the row under the mouse alone, so End never slides onto something else.
    if (S.list.children[i] !== r && !S.list.matches(":hover")) S.list.insertBefore(r, S.list.children[i] || null);
    else if (!r.isConnected) S.list.append(r);
  });
}

/** Logs whether the page truly became visible, and how smoothly. */
function checkUp(page) {
  let frames = 0;
  const count = () => { frames++; if (stage.open && frames < 400) requestAnimationFrame(count); };
  requestAnimationFrame(count);
  setTimeout(() => {
    if (!stage.open) return;
    const p = $(".page.here"), c = p.firstElementChild.getBoundingClientRect(), s = getComputedStyle(p);
    note(`${page} after 800ms: ${frames} frames, opacity ${s.opacity}/${getComputedStyle(S.track).opacity}, content ${Math.round(c.left)},${Math.round(c.top)} ${Math.round(c.width)}x${Math.round(c.height)} in ${innerWidth}x${innerHeight}, ${document.visibilityState}, focus ${document.hasFocus()}`);
  }, 800);
}

VIEWS.stage = {
  draw() { if (!S) buildStage(); if (stage.open && stage.page === "settings") previewSync(); },
  apps() { if (stage.open && stage.page === "start") drawStart(); },
  vitals() {
    netHist.push(vitals.down); if (netHist.length > 40) netHist.shift();
    if (stage.open && stage.page === "tasks") drawCards();
  },
};
if (kind === "stage") {
  me.listen("open", async e => {
    const { page, turn } = e.payload, root = document.documentElement;
    root.classList.remove("in");
    root.classList.add("cut"); // jump into position without animating
    S.q.value = ""; S.tq.value = "";
    runSearch("");
    drawCards();
    shutClean();
    root.classList.remove("intro-on");
    if (page === "welcome") showIntro(); else { go(page, true); sound("open"); }
    drawPower();
    void root.offsetWidth;
    await invoke("stage_ready", { turn });
    stage.open = true;
    const reveal = () => { root.classList.remove("cut"); root.classList.add("in"); if (page === "search") S.q.focus(); };
    // Frames can be held back while a window is just appearing, so don't depend on one.
    let done = false;
    const once = () => { if (!done) { done = true; reveal(); } };
    requestAnimationFrame(once);
    setTimeout(once, 60);
    if (page !== "welcome") checkUp(page);
  });
  me.listen("update", e => updateView?.(e.payload));
  me.listen("page", e => { go(e.payload, true); sound("slide"); });
  me.listen("close", () => { sound("close"); stage.open = false; previewRest(); document.documentElement.classList.remove("in"); });
  me.listen("tasks", e => { stage.tasks = e.payload.tasks; stage.history = e.payload.history; drawTasks(); drawCards(); });
  addEventListener("keydown", e => {
    const at = PAGES.indexOf(stage.page);
    if (stage.page === "welcome") {
      if (e.key === "Escape") leave();
      if (e.key === "ArrowLeft") introStep(-1);
      if (e.key === "ArrowRight" && introAt < STEPS.length - 1) introStep(1);
      return;
    }
    if (e.key === "Escape" && !C.box.hidden) return shutClean();
    if (e.key === "Escape") { S.q.value && stage.page === "search" ? (S.q.value = "", runSearch("")) : leave(); return; }
    if (e.key === "Tab" && e.ctrlKey) { e.preventDefault(); return go(PAGES[(at + (e.shiftKey ? PAGES.length - 1 : 1)) % PAGES.length]); }
    if (stage.page === "files") return filesKey(e);
    if (stage.page === "settings") return;
    if (stage.page === "search") {
      const row = S.q.value ? S.q.selectionStart === S.q.value.length : true;
      if (e.key === "ArrowDown") { e.preventDefault(); move(0, 1); }
      else if (e.key === "ArrowUp") { e.preventDefault(); move(0, -1); }
      else if (e.key === "ArrowRight" && row) { e.preventDefault(); move(1, 0); }
      else if (e.key === "ArrowLeft" && stage.sel > 0 && row) { e.preventDefault(); move(-1, 0); }
      else if (e.key === "Enter") { e.preventDefault(); stage.hits[stage.sel]?.run(); }
    } else if (stage.page === "start" && e.key.length === 1 && !e.ctrlKey && !e.altKey && e.key !== " ") {
      // Just start typing and the desktop glides over to the results.
      e.preventDefault();
      go("search");
      S.q.value = e.key;
      runSearch(e.key);
    }
  });
}
