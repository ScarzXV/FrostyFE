"use strict";
// Widgets: small things that work right on the desktop. The desktop never takes the keyboard,
// so anything you type opens in a pop-out right over the widget.
// Each has an icon, a name, a size for its preview, an example to show in the gallery, make()
// for the desktop, maybe edit() for the pop-out, and maybe opts() for its own choices.
const WIDGETS = {
  notes: {
    icon: "pen", name: "Notes", px: [330, 290], wide: 480, tip: "Jot something down",
    sample: { title: "Ideas", text: "New intro for the stream\nCall about the car\nFinish the pink synth pad" },
    make(w) {
      const title = el("b", "wtitle"), text = el("div", "wtext");
      w.box.append(title, text);
      w.draw = d => {
        title.textContent = d.title || ""; title.hidden = !d.title;
        text.textContent = d.text || "Click to write something";
        text.classList.toggle("dim", !d.text);
        w.box.dataset.text = d.type || "m";
      };
      w.click = w.edit;
    },
    edit(d, save) {
      const t = label(el("textarea", "wedit"), "Note"), count = el("small"), saved = el("small", "wsaved", "Saved");
      t.value = d.text || ""; t.placeholder = "Write something"; t.spellcheck = false; t.maxLength = 50000;
      const tell = () => { const n = t.value.trim() ? t.value.trim().split(/\s+/).length : 0; count.textContent = n === 1 ? "1 word" : n + " words"; };
      t.oninput = () => { tell(); saved.classList.remove("on"); save({ text: t.value }).then(ok => saved.classList.toggle("on", !!ok)); };
      t.dataset.type = d.type || "m";
      tell();
      focusNext = () => { t.focus(); t.setSelectionRange(t.value.length, t.value.length); };
      return [
        editHead("pen", d.title, "Title", v => save({ title: v })), t,
        el("div", "wfoot", count, saved, el("span", "wgrow"),
          textSizes(d, v => { t.dataset.type = v; save({ type: v }); }),
          button("round", "Copy it all", e => copyText(t.value, e.currentTarget), svg("copy")),
          button("chip go", "Done", shut, "Done")),
      ];
    },
    opts: (d, set) => [el("h3", "", "Text"), textSizes(d, v => set({ type: v }))],
  },
  todo: {
    icon: "check", name: "To-do list", px: [310, 330], wide: 400, tip: "Tick things off",
    sample: { title: "Today", items: [{ t: "Export the beat", done: true }, { t: "Fix the server backup" }, { t: "Post the clip" }, { t: "Wash the car" }] },
    make(w) {
      const list = el("div", "wlist"), name = el("b"), left = el("small", "dim"), bar = el("i", "wbar");
      w.box.append(el("div", "whead", name, left, button("round", "Add to the list", w.edit, svg("plus"))), bar, list);
      let was = null;
      w.draw = d => {
        const items = todoOrder(d), all = d.items || [], open = all.filter(i => !i.done).length;
        name.textContent = d.title || "To do";
        left.textContent = all.length ? (open ? `${open} left` : "All done") : "";
        bar.style.setProperty("--v", all.length ? 1 - open / all.length : 0); bar.hidden = !all.length;
        // The same list with a tick changed keeps its rows, so the tick can move and the list stays put.
        const now = JSON.stringify(items.map(i => i.t));
        if (now === was) return items.forEach((it, n) => tickSet(list.children[n], it, () => flipItem(it)));
        was = now;
        const top = list.scrollTop, flipItem = it => { it.done = !it.done; w.save({ ...w.data, items: all }); w.draw(w.data); };
        w.flipItem = flipItem;
        list.replaceChildren(...items.map(it => tickSet(tickRow(), it, () => flipItem(it))));
        if (!all.length) list.append(el("p", "dim", "Click to add something"));
        list.scrollTop = top;
      };
      const flipItem = it => w.flipItem(it);
      w.click = w.edit;
    },
    edit(d, save) {
      const items = (d.items || []).map(i => ({ ...i })), list = el("div", "wlist"), add = label(el("input", "typed"), "Something to do"), left = el("small");
      add.type = "text"; add.placeholder = "Add something, then Enter"; add.maxLength = 200; add.spellcheck = false;
      const clear = button("chip", "Clear finished", () => { const n = items.filter(i => !i.done); items.splice(0, items.length, ...n); sound("gone"); change(); }, "Clear finished");
      const keep = () => { save({ items: items.map(({ t, done }) => ({ t, done: !!done })) }); foot(); };
      const foot = () => { const open = items.filter(i => !i.done).length; left.textContent = items.length ? `${open} of ${items.length} left` : "Nothing yet"; clear.hidden = open === items.length; };
      const change = () => { draw(); keep(); refit(); };
      const rowFor = it => {
        const text = label(el("input", "wtype"), it.t), tick = button("wtick lone", "Done", () => { it.done = !it.done; paint(); keep(); }, el("i", "tick", svg("check")));
        const grip = button("round grip", "Drag to move " + it.t, () => {}, svg("grip")), r = el("div", "wline", grip, tick, text, button("round", "Remove " + it.t, () => { items.splice(items.indexOf(it), 1); sound("gone"); change(); }, svg("x")));
        const paint = () => { r.classList.toggle("done", !!it.done); tick.setAttribute("aria-pressed", !!it.done); };
        text.type = "text"; text.value = it.t; text.maxLength = 200; text.spellcheck = false;
        text.onchange = () => { if (text.value.trim()) { it.t = text.value.trim(); keep(); } else text.value = it.t; };
        text.onkeydown = e => { if (e.key === "Enter") { text.blur(); add.focus(); } };
        r.it = it; grip.dataset.quiet = "";
        grip.onpointerdown = e => {
          grip.setPointerCapture(e.pointerId);
          r.classList.add("held"); sound("lift");
          let from = e.clientY;
          grip.onpointermove = m => {
            const next = m.clientY > from ? r.nextSibling : r.previousSibling, dy = m.clientY - from;
            if (next && Math.abs(dy) > next.offsetHeight * .6) {
              if (dy > 0) next.after(r); else next.before(r);
              from += dy > 0 ? next.offsetHeight : -next.offsetHeight;
            }
            r.style.transform = `translateY(${m.clientY - from}px)`;
          };
          grip.onpointerup = grip.onpointercancel = () => {
            grip.onpointermove = grip.onpointerup = grip.onpointercancel = null;
            r.style.transform = ""; r.classList.remove("held"); sound("drop");
            items.splice(0, items.length, ...[...list.children].map(x => x.it));
            keep();
          };
        };
        paint();
        return r;
      };
      const draw = () => list.replaceChildren(...items.map(rowFor));
      add.onkeydown = e => {
        if (e.key !== "Enter" || !add.value.trim()) return;
        items.push({ t: add.value.trim(), done: false });
        add.value = "";
        sound("make");
        change();
        list.scrollTop = 1e6;
      };
      draw(); foot();
      focusNext = () => add.focus();
      return [editHead("check", d.title, "To do", v => save({ title: v })), add, list, el("div", "wfoot", left, el("span", "wgrow"), clear, button("chip go", "Done", shut, "Done"))];
    },
    opts: (d, set) => [el("h3", "", "List"), flip("sort", "Finished things go last", !!d.sink, v => set({ sink: v })), flip("check", "Hide finished things", !!d.hide, v => set({ hide: v }))],
  },
  calc: {
    icon: "calc", name: "Calculator", px: [270, 360], wide: 520, tip: "Quick sums",
    sample: { text: "128×4" },
    make(w) {
      const c = calculator({ on: st => { w.now = st; if (st.past) w.save({ ...w.data, ...st }); } });
      w.box.append(c);
      w.draw = d => c.load(d);
      w.edit = (e => () => { if (w.now) w.save({ ...w.data, ...w.now }); e(); })(w.edit);
      w.click = w.edit;
    },
    edit(d, save) {
      const past = el("div", "wpast"), none = el("p", "dim", "Finished sums show up here. Click one to use it again.");
      const c = calculator({ on: st => { save(st); if (st.past) list(st.past); } });
      const list = l => past.replaceChildren(...(l.length ? l.map(([sum, v]) => button("wsum", `${sum} = ${v}`, () => c.put(v), el("small", "", sum), el("b", "", v))) : [none]));
      c.load(d); c.tabIndex = -1;
      list(d.past || []);
      focusNext = () => c.focus();
      return [
        el("header", "slim", svg("calc"), el("h2", "", "Calculator"), el("span", "wgrow"),
          button("round", "Copy the answer", e => copyText(c.value(), e.currentTarget), svg("copy")),
          button("round", "Clear the history", () => { c.forget(); save({ past: [] }); list([]); }, svg("trash"))),
        el("div", "wsplit", c, past),
      ];
    },
  },
  timer: {
    icon: "timer", name: "Timer", px: [280, 230], wide: 360, tip: "Counts down, then chimes",
    sample: { len: 1500000, left: 1080000, name: "Focus" },
    make(w) {
      // { len } while waiting, { len, end } while running, { len, left } while paused.
      let d = {}, rang = 0, icon = "";
      const name = el("small", "dim"), out = el("strong", "wnum"), ring = ringEl(), go = button("round big", "Start", () => {
        if (rang) return set({ end: undefined, left: undefined });
        if (d.end) return set({ end: undefined, left: Math.max(0, d.end - Date.now()) });
        set({ end: Date.now() + (d.left ?? len()), left: undefined });
      });
      const len = () => d.len || 300000;
      const set = n => { rang = 0; const all = JSON.parse(JSON.stringify({ ...d, ...n })); w.save(all); w.draw(all); };
      const more = by => { const l = Math.max(60000, Math.min(35940000, len() + by * 60000)); set({ len: l, left: undefined, end: d.end ? d.end + l - len() : undefined }); };
      w.box.append(el("div", "wring", ring, el("div", "wmid", name, out)),
        el("div", "wbtns", button("round", "One minute less", () => more(-1), svg("minus")), go, button("round", "One minute more", () => more(1), svg("plus"))),
        button("round wreset", "Start over", () => set({ end: undefined, left: undefined }), svg("undo")));
      w.tick = () => {
        const left = d.end ? d.end - Date.now() : d.left ?? len();
        if (d.end && left <= 0 && !rang) rang = left > -60000 ? 1 : 99; // long over, say after a restart: no fuss
        if (rang && rang < 9) { rang++; if (!d.quiet) sound("done"); }
        out.textContent = clockOf(left);
        ring.style.setProperty("--p", Math.max(0, Math.min(1, left / len())));
        w.box.classList.toggle("ringing", !!rang);
        const want = rang ? "check" : d.end ? "pause" : "play";
        if (want !== icon) { go.replaceChildren(svg(icon = want)); label(go, { check: "Stop", pause: "Pause", play: "Start" }[want]); }
      };
      w.draw = n => { d = n || {}; name.textContent = d.name || ""; name.hidden = !d.name; w.tick(); };
      w.click = w.edit;
    },
    edit(d, save) {
      const parts = [["h", "hours", 9], ["m", "minutes", 59], ["s", "seconds", 59]], total = Math.round((d.len || 300000) / 1000), box = {};
      const read = () => Math.max(1, Math.min(35999, (+box.h.value || 0) * 3600 + (+box.m.value || 0) * 60 + (+box.s.value || 0)));
      const fill = s => { box.h.value = Math.floor(s / 3600); box.m.value = String(Math.floor(s / 60) % 60).padStart(2, "0"); box.s.value = String(s % 60).padStart(2, "0"); mark(); };
      const set = more => save({ len: read() * 1000, left: undefined, end: undefined, ...more });
      const face = el("div", "wset", ...parts.map(([k, name, top]) => {
        const i = box[k] = label(el("input"), name);
        i.type = "text"; i.inputMode = "numeric"; i.maxLength = 2;
        const step = by => { i.value = (+i.value || 0) + by > top ? 0 : (+i.value || 0) + by < 0 ? top : (+i.value || 0) + by; fill(read()); set(); };
        i.onfocus = () => i.select();
        i.oninput = () => { i.value = i.value.replace(/\D/g, ""); if (+i.value > top) i.value = top; mark(); };
        i.onchange = () => { fill(read()); set(); };
        i.onkeydown = e => { if (e.key === "ArrowUp") step(1); if (e.key === "ArrowDown") step(-1); if (e.key === "Enter") start(); };
        i.onwheel = e => { e.preventDefault(); step(e.deltaY < 0 ? 1 : -1); };
        return el("label", "", button("round", "More " + name, () => step(1), svg("up")), i, button("round", "Fewer " + name, () => step(-1), svg("down")), el("small", "", name));
      }));
      const quick = el("div", "wquick", ...[1, 3, 5, 10, 15, 25, 45, 60].map(m => { const b = button("chip", m + " minutes", () => { fill(m * 60); set(); }, m + " min"); b.min = m; return b; }));
      const mark = () => { for (const b of quick.children) b.setAttribute("aria-pressed", b.min * 60 === read()); };
      const start = async () => { fill(read()); await set({ end: Date.now() + read() * 1000 }); sound("on"); shut(); };
      fill(total);
      focusNext = () => box.m.focus();
      return [editHead("timer", d.name, "Timer", v => save({ name: v })), face, quick,
        flip("bell", "Chime when it's done", !d.quiet, v => save({ quiet: !v })),
        el("div", "foot", button("chip", "Cancel", shut, "Close"), button("chip go", "Start", start, "Start"))];
    },
    opts: (d, set) => [el("h3", "", "Timer"), flip("bell", "Chime when it's done", !d.quiet, v => set({ quiet: !v }))],
  },
  clock: {
    icon: "clock", name: "Clock", px: [310, 160], wide: 380, tip: "Here or anywhere else",
    sample: { date: true },
    make(w) {
      const face = clockFace(), out = el("strong", "wnum"), day = el("span", "dim"), where = el("b", "wwhere");
      w.box.append(face, el("div", "wclock", where, out, day));
      let d = {};
      w.tick = () => {
        const opt = d.zone ? { timeZone: d.zone } : {}, now = new Date();
        out.textContent = now.toLocaleTimeString([], { hour: "numeric", minute: "2-digit", second: d.secs ? "2-digit" : undefined, hour12: !cfg.clock_24h, ...opt });
        day.textContent = now.toLocaleDateString([], { weekday: "long", month: "long", day: "numeric", ...opt });
        if (d.style === "hands") {
          const [h, m, s] = now.toLocaleTimeString("en-GB", opt).split(":").map(Number);
          face.set(h, m, s, d.secs);
        }
      };
      w.draw = n => {
        d = n || {};
        w.box.dataset.face = d.style || "digits";
        day.hidden = d.date === false; where.hidden = !d.zone; where.textContent = d.zone ? cityOf(d.zone) : "";
        w.box.classList.toggle("secs", !!d.secs);
        w.tick();
      };
      w.click = w.edit;
    },
    edit(d, save) {
      const list = el("div", "pick short"), find = label(el("input"), "Find a city"), here = "Where you are";
      const all = [["", here], ...zones().map(z => [z, cityOf(z)])];
      const fill = () => {
        const q = find.value.trim().toLowerCase();
        list.replaceChildren(...all.filter(([z, n]) => (q ? (n + " " + z).toLowerCase().includes(q) : !z || CITIES.includes(z) || z === d.zone)).slice(0, 60).map(([z, n]) => {
          const b = button("row", n, () => { d.zone = z || undefined; save({ zone: d.zone }); fill(); }, svg(z ? "web" : "clock"), el("span", "", n),
            el("small", "", new Date().toLocaleTimeString([], { hour: "numeric", minute: "2-digit", hour12: !cfg.clock_24h, ...(z ? { timeZone: z } : {}) })));
          b.setAttribute("aria-pressed", (d.zone || "") === z);
          return b;
        }));
      };
      find.type = "text"; find.placeholder = "Find a city"; find.spellcheck = false; find.oninput = fill;
      fill();
      return [el("header", "slim", svg("clock"), el("h2", "", "Clock")), ...clockOpts(d, save), el("h3", "", "Time in"), el("label", "filter wide", svg("search"), find), list];
    },
    opts: (d, set) => clockOpts(d, set),
  },
  stats: {
    icon: "pulse", name: "PC stats", px: [310, 170], tip: "How hard it's working",
    sample: {},
    make(w) {
      const rows = el("div", "wstats"), parts = {};
      for (const [k, icon, name, get, show = v => v + "%"] of STATS) {
        const n = el("b"), bar = el("i", "wbar"), ring = ringEl(), e = el("div", "wstat", ring, svg(icon), el("span", "", name), n, bar);
        parts[k] = { e, set: v => { const x = v && get(v); e.classList.toggle("none", x == null); if (x == null) return; n.textContent = show(x); const p = k === "net" ? Math.min(1, Math.log10(1 + x / 1e4) / 4) : x / 100; bar.style.setProperty("--v", p); ring.style.setProperty("--p", p); e.classList.toggle("hot", k !== "net" && x >= 85); } };
        rows.append(e);
      }
      w.box.append(rows);
      w.vitals = v => Object.values(parts).forEach(p => p.set(v));
      w.draw = d => {
        const show = d.show || ["cpu", "ram", "gpu"];
        for (const k in parts) parts[k].e.hidden = !show.includes(k);
        w.box.dataset.style = d.style || "bars";
        w.box.style.setProperty("--n", show.length);
        if (vitals) w.vitals(vitals);
      };
    },
    opts(d, set) {
      const show = new Set(d.show || ["cpu", "ram", "gpu"]);
      return [el("h3", "", "Shown as"), choice([["bars", "Bars"], ["rings", "Rings"]], d.style || "bars", v => set({ style: v })),
        el("h3", "", "Show"), ...STATS.map(([k, icon, name]) => flip(icon, name, show.has(k), v => { v ? show.add(k) : show.delete(k); if (!show.size) show.add("cpu"); set({ show: STATS.map(s => s[0]).filter(x => show.has(x)) }); }))];
    },
  },
  music: {
    icon: "note", name: "Now playing", px: [340, 140], tip: "Whatever is making noise",
    sample: {},
    make(w) {
      const art = el("div", "wart", svg("note")), song = el("b"), who = el("small", "dim"), play = button("round big", "Play or pause", () => invoke("media", { what: "toggle" })), behind = el("i", "wblur");
      const back = button("round", "Previous track", () => invoke("media", { what: "prev" }), svg("prev")), skip = button("round", "Next track", () => invoke("media", { what: "next" }), svg("next"));
      w.box.append(behind, art, el("div", "wplay", el("div", "wsong", song, who), el("div", "wbtns", back, play, skip)));
      let was = null, seen = "";
      w.vitals = async v => {
        const m = v.media, on = !!m?.playing;
        song.textContent = m ? m.title || "Playing" : "Nothing playing";
        who.textContent = m?.artist || (m ? "" : "Start some music");
        play.disabled = back.disabled = skip.disabled = !m;
        if (on !== was) play.replaceChildren(svg((was = on) ? "pause" : "play"));
        const key = m ? m.title + "|" + m.artist : "";
        if (key === seen) return;
        seen = key;
        const src = m && w.live !== false ? await invoke("media_art").catch(() => "") : "";
        if (seen !== key) return;
        const img = src && Object.assign(el("img"), { src, alt: "", draggable: false });
        art.replaceChildren(img || svg("note"));
        behind.style.backgroundImage = src ? `url("${src}")` : "";
      };
      w.draw = d => { w.box.dataset.style = d.style || "side"; w.vitals(vitals || {}); };
    },
    opts: (d, set) => [el("h3", "", "Layout"), choice([["side", "Cover beside"], ["plain", "No cover"]], d.style || "side", v => set({ style: v }))],
  },
  games: {
    icon: "pad", name: "Keep playing", px: [380, 220], tip: "Your last few games",
    sample: {},
    make(w) {
      const row = el("div", "wgames");
      w.box.append(el("div", "whead", el("b", "", "Keep playing"), el("small"), button("round", "Open the launcher", () => invoke("open_stage", { page: "games" }), svg("pad"))), row);
      let was = "";
      w.refresh = async () => {
        const list = w.live === false ? [] : await invoke("games_recent").catch(() => []);
        if (JSON.stringify(list) === was) return;
        was = JSON.stringify(list);
        row.replaceChildren(...(list || []).map(g => gameCard(g, () => invoke("game_play", { id: g.id }))));
        if (!list?.length) row.append(el("p", "dim", "Games you play show up here"));
      };
      w.draw = () => w.refresh();
    },
  },
};

// ---------- pieces they share ----------
const STATS = [["cpu", "cpu", "CPU", v => v.cpu], ["ram", "ram", "Memory", v => v.ram], ["gpu", "gpu", "Graphics", v => v.gpu], ["net", "web", "Download", v => v.down, v => bytes(v) + "/s"]];
const CITIES = ["America/New_York", "America/Chicago", "America/Denver", "America/Los_Angeles", "Europe/London", "Europe/Paris", "Asia/Tokyo", "Australia/Sydney"];
const zones = () => { try { return Intl.supportedValuesOf("timeZone").filter(z => z.includes("/") && !z.startsWith("Etc")); } catch { return CITIES; } };
const cityOf = z => z.split("/").pop().replace(/_/g, " ");
const clockOf = ms => { const s = Math.max(0, Math.ceil(ms / 1000)), h = Math.floor(s / 3600); return (h ? h + ":" : "") + String(Math.floor(s / 60) % 60).padStart(h ? 2 : 1, "0") + ":" + String(s % 60).padStart(2, "0"); };
const clockOpts = (d, set) => [
  el("h3", "", "Face"), choice([["digits", "Digits"], ["hands", "Hands"]], d.style || "digits", v => set({ style: v })),
  flip("timer", "Seconds", !!d.secs, v => set({ secs: v })), flip("tag", "Date", d.date !== false, v => set({ date: v }))];
const textSizes = (d, set) => choice([["s", "Small"], ["m", "Normal"], ["l", "Big"]], d.type || "m", set);
const todoOrder = d => { const l = (d.items || []).filter(i => !(d.hide && i.done)); return d.sink ? [...l.filter(i => !i.done), ...l.filter(i => i.done)] : l; };
/** The top of an editor: what it is, and a name you can type right into. */
function editHead(icon, value, hint, set) {
  const n = label(el("input", "rename title"), "Name");
  n.type = "text"; n.value = value || ""; n.placeholder = hint; n.maxLength = 60; n.spellcheck = false;
  n.oninput = () => set(n.value.trim());
  return el("header", "slim", svg(icon), n);
}
async function copyText(text, b) {
  if (!text) return sound("no");
  try { await navigator.clipboard.writeText(text); } catch { const t = el("textarea"); t.value = text; document.body.append(t); t.select(); document.execCommand("copy"); t.remove(); }
  const was = b.firstChild; b.replaceChildren(svg("check")); sound("on");
  setTimeout(() => b.replaceChildren(was), 1200);
}
/** A ring that fills from the top. --p goes from 0 to 1. */
function ringEl() {
  const s = document.createElementNS(NS, "svg");
  s.setAttribute("viewBox", "0 0 100 100"); s.setAttribute("aria-hidden", "true"); s.setAttribute("class", "ring");
  for (const c of ["rback", "rfill"]) {
    const o = document.createElementNS(NS, "circle");
    for (const [k, v] of [["cx", 50], ["cy", 50], ["r", 45], ["pathLength", 1], ["class", c]]) o.setAttribute(k, v);
    s.append(o);
  }
  return s;
}
function clockFace() {
  const s = document.createElementNS(NS, "svg"), hand = {};
  s.setAttribute("viewBox", "0 0 100 100"); s.setAttribute("aria-hidden", "true"); s.setAttribute("class", "wface");
  for (let i = 0; i < 12; i++) { const l = document.createElementNS(NS, "path"); l.setAttribute("d", i % 3 ? "M50 6v3" : "M50 5v7"); l.setAttribute("class", i % 3 ? "" : "big"); l.setAttribute("transform", `rotate(${i * 30} 50 50)`); s.append(l); }
  for (const [k, d] of [["h", "M50 55V28"], ["m", "M50 57V15"], ["s", "M50 60V13"]]) { const l = hand[k] = document.createElementNS(NS, "path"); l.setAttribute("d", d); l.setAttribute("class", "hand " + k); s.append(l); }
  // Hands only ever go forward, so 59 to 0 doesn't swing all the way back.
  const at = {}, turn = (k, deg) => { if (at[k] == null) at[k] = deg; else at[k] += ((deg - at[k]) % 360 + 360) % 360; hand[k].style.transform = `rotate(${at[k]}deg)`; };
  s.set = (h, m, sec, secs) => { turn("h", (h % 12) * 30 + m / 2); turn("m", m * 6); hand.s.style.display = secs ? "" : "none"; if (secs) turn("s", sec * 6); };
  return s;
}
function tickRow() {
  const b = button("wtick", "", () => b.flip(), el("i", "tick", svg("check")), el("span"));
  return b;
}
function tickSet(b, it, flipIt) {
  if (!b) return b;
  b.flip = flipIt;
  b.lastChild.textContent = it.t;
  label(b, it.t).setAttribute("aria-pressed", !!it.done);
  b.classList.toggle("done", !!it.done);
  return b;
}

// ---------- calculator ----------
/** Works out "2 + 3 × 4" the way you'd do it on paper. NaN if it isn't finished or can't be done. */
function reckon(text) {
  const parts = text.replace(/\s/g, "").match(/\d+\.(?!\d)|\d*\.?\d+(?:e[+-]?\d+)?|[+−×÷%()]/g);
  if (!parts || parts.join("") !== text.replace(/\s/g, "")) return NaN;
  let i = 0;
  const one = () => {
    const p = parts[i++];
    if (p === "−") return -one();
    if (p === "+") return one();
    let v;
    if (p === "(") { v = sum(); if (parts[i++] !== ")") return NaN; } else v = p === undefined ? NaN : Number(p);
    while (parts[i] === "%") { i++; v /= 100; }
    return v;
  };
  const times = () => { let v = one(); while (parts[i] === "×" || parts[i] === "÷") v = parts[i++] === "×" ? v * one() : v / one(); return v; };
  const sum = () => {
    let v = times();
    while (parts[i] === "+" || parts[i] === "−") {
      const op = parts[i++], from = i, by = times();
      // "200 + 10%" means ten percent of the 200.
      const part = i - from === 2 && parts[i - 1] === "%" ? v * by : by;
      v = op === "+" ? v + part : v - part;
    }
    return v;
  };
  const v = sum();
  return i === parts.length ? v : NaN;
}
const tidyNum = v => String(+v.toPrecision(12)).replace(/^-/, "−");
/** `on` hears about every change: { text } while you type, and { text, past } after "=". */
function calculator({ on } = {}) {
  const sumLine = el("span"), out = el("b", "", "0"), face = el("div", "cface", sumLine, out);
  let text = "", fresh = false, past = [];
  const show = () => { out.textContent = text || "0"; face.style.setProperty("--long", Math.max(1, (text.length + 1) / 11)); const v = /[+−×÷%(]/.test(text.slice(1)) ? reckon(text) : NaN; sumLine.textContent = !fresh && Number.isFinite(v) ? "= " + tidyNum(v) : fresh || ""; };
  const press = k => { type(k); on?.(k === "=" && fresh ? { text, past } : { text }); };
  const type = k => {
    if (k === "C") { text = ""; fresh = false; return show(); }
    if (k === "back") { text = fresh ? "" : text.slice(0, -1); fresh = false; return show(); }
    if (k === "=") {
      const v = reckon(text);
      if (!text || fresh) return;
      if (!Number.isFinite(v)) { sound("no"); face.classList.add("nope"); return setTimeout(() => face.classList.remove("nope"), 450); }
      const sum = text;
      fresh = sum + " =";
      text = tidyNum(v).replace(/e\+?/, "e");
      if (sum !== text) past = [[sum, text], ...past.filter(p => p[0] !== sum)].slice(0, 30);
      return show();
    }
    const op = /[+×÷−]/.test(k);
    if (fresh && !op && k !== "%") text = ""; // a new sum
    fresh = false;
    if (op && /[+−×÷]$/.test(text)) text = text.slice(0, -1);
    if (op && !text && k !== "−") return show();
    if (k === "." && /\.\d*$/.test(text)) return show();
    if (text.length < 40) text += k;
    show();
  };
  const keys = ["C", "back", "%", "÷", "7", "8", "9", "×", "4", "5", "6", "−", "1", "2", "3", "+", "0", ".", "="];
  const names = { C: "Clear", back: "Delete the last one", "%": "Percent", "÷": "Divide", "×": "Times", "−": "Minus", "+": "Plus", "=": "Equals", ".": "Point" };
  const byKey = {};
  const box = el("div", "calc", face, el("div", "ckeys", ...keys.map(k => byKey[k] = button("ckey" + (/[÷×−+]/.test(k) ? " op" : k === "=" ? " eq" : k === "0" ? " zero" : ""), names[k] || k, () => press(k), k === "back" ? svg("back") : k))));
  box.load = d => { if (d.past) past = d.past; if ((d.text || "") !== text) { text = d.text || ""; fresh = false; } show(); };
  box.put = v => { text = /[+−×÷(]$/.test(text) ? text + v : v; fresh = false; show(); on?.({ text }); box.focus(); };
  box.value = () => { const v = reckon(text); return (Number.isFinite(v) ? tidyNum(v) : text).replace(/−/g, "-"); };
  box.forget = () => { past = []; };
  box.onkeydown = e => {
    if (e.ctrlKey && e.key === "c") return void navigator.clipboard?.writeText(box.value());
    if (e.ctrlKey || e.altKey) return;
    const k = { "*": "×", "/": "÷", "-": "−", ",": ".", Enter: "=", Backspace: "back", Delete: "C", c: "C" }[e.key] || e.key;
    if (k.length === 1 && !/[\d.+−×÷%()=C]/.test(k) || k.length > 1 && k !== "back") return;
    e.preventDefault();
    press(k);
    const b = byKey[k]; // the key on screen goes down with the real one
    if (b) { b.classList.add("down"); setTimeout(() => b.classList.remove("down"), 110); }
  };
  return box;
}

// ---------- on the desktop ----------
/** Builds one, for the desktop or, with `show`, as a picture of itself in the gallery. */
function newWidget(it, show) {
  const kindOf = WIDGETS[it.widget], box = el("div", "wbox w-" + it.widget), t = el("div", "tile-fs widget", box);
  const w = { box, draw: () => {}, seen: "", data: it.data || {}, live: !show };
  w.save = data => {
    w.data = data;
    if (show) return;
    w.seen = JSON.stringify(data); t.item.data = data;
    invoke("widget_save", { id: t.item.path, data }).catch(e => note("widget: " + e));
  };
  w.edit = () => { const r = box.getBoundingClientRect(); if (!show) invoke("open_panel", { kind: "edit", id: t.item.path, x: r.left + r.width / 2, y: r.top, size: [r.width, r.height] }); };
  t.widget = w;
  t.item = it;
  if (kindOf) kindOf.make(w); else box.append(el("p", "dim", "This widget needs a newer Frosty."));
  w.seen = null;
  dressWidget(t, it);
  return t;
}
function dressWidget(t, it) {
  t.item = it;
  t.setAttribute("aria-label", it.name);
  t.classList.toggle("tinted", !!it.color);
  t.dataset.size = it.size;
  it.color ? t.style.setProperty("--c", it.color) : t.style.removeProperty("--c");
  const now = JSON.stringify(it.data ?? null);
  if (now !== t.widget.seen) { t.widget.seen = now; t.widget.data = it.data || {}; t.widget.draw(t.widget.data); }
  tickSoon();
}
const samples = new Set(); // the ones in the gallery
const homeWidgets = () => [...(kind === "home" ? [...desk.tiles.values()].filter(t => t.widget).map(t => t.widget) : samples)];
let tickAsked = false;
/** New clocks get their time straight away, not at the next second. */
function tickSoon() {
  if (tickAsked) return;
  tickAsked = true;
  queueMicrotask(() => { tickAsked = false; if (cfg) tick(); });
}
function tickWidgets() { for (const w of homeWidgets()) w.tick?.(); }
function vitalsWidgets() { if (vitals) for (const w of homeWidgets()) w.vitals?.(vitals); }

// ---------- in the pop-out ----------
/** The gallery: every widget as it really looks, a little smaller. */
function widgetGallery(add) {
  samples.clear();
  const look = { notes: null, todo: "#86e0a3", timer: "#ffb072", music: "#b08cff" };
  return el("div", "gallery", ...Object.entries(WIDGETS).map(([k, w]) => {
    const [pw, ph] = w.px, fit = Math.min(172 / pw, 128 / ph), t = newWidget({ path: "", name: w.name, widget: k, size: "m", data: w.sample, color: look[k] }, true);
    Object.assign(t.style, { width: pw + "px", height: ph + "px", transform: `scale(${fit.toFixed(3)})` });
    t.inert = true;
    samples.add(t.widget);
    if (vitals) t.widget.vitals?.(vitals);
    const b = button("wcard", "Add " + w.name, () => add(k), el("div", "wshow", t), el("b", "", w.name), el("small", "", w.tip));
    return b;
  }));
}
let lastWords = null; // what still has to be saved
function editWidget(it, size) {
  let timer = 0, next = null, waiting = [], data = { ...(it.data || {}) };
  const send = async () => {
    clearTimeout(timer); lastWords = null;
    if (!next) return;
    const now = next, tell = waiting; next = null; waiting = [];
    const ok = await invoke("widget_save", { id: it.path, data: now }).then(() => true).catch(e => { sound("no"); note("widget: " + e); return false; });
    tell.forEach(f => f(ok));
  };
  /** Changes only what it's given; undefined takes something out. Saves a moment after the last change. */
  const save = patch => {
    Object.assign(data, patch);
    next = data = JSON.parse(JSON.stringify(data));
    lastWords = send; clearTimeout(timer); timer = setTimeout(send, 350);
    return new Promise(done => waiting.push(done));
  };
  const w = WIDGETS[it.widget];
  // Never smaller than the widget it opens over, or that would stick out from behind.
  sheetWide = Math.max(w?.wide || 340, size ? Math.ceil(size[0]) + 8 : 0);
  sheetTall = size ? Math.ceil(size[1]) + 8 : 0;
  return w?.edit?.(data, save);
}
