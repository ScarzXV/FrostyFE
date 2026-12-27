"use strict";
// Widgets: small things that work right on the desktop. The desktop never takes the keyboard,
// so anything you type opens in a pop-out right over the widget.
// Each has an icon, a name, make() for the desktop, and maybe edit() for the pop-out.
const WIDGETS = {
  notes: {
    icon: "pen", name: "Notes",
    make(w) {
      const text = el("div", "wtext");
      w.box.append(text);
      w.draw = d => { text.textContent = d.text || "Click to write something"; text.classList.toggle("dim", !d.text); };
      w.click = w.edit;
    },
    edit(d, save) {
      const t = label(el("textarea", "wedit"), "Note");
      t.value = d.text || ""; t.placeholder = "Write something"; t.spellcheck = false; t.maxLength = 50000;
      t.oninput = () => save({ text: t.value });
      focusNext = () => { t.focus(); t.setSelectionRange(t.value.length, t.value.length); };
      return [t];
    },
  },
  todo: {
    icon: "check", name: "To-do list",
    make(w) {
      const list = el("div", "wlist"), left = el("small", "dim");
      w.box.append(el("div", "whead", el("b", "", "To do"), left, button("round", "Add to the list", w.edit, svg("plus"))), list);
      w.draw = d => {
        const items = d.items || [], open = items.filter(i => !i.done).length;
        left.textContent = items.length ? (open ? `${open} left` : "All done") : "";
        list.replaceChildren(...items.map((it, n) => tickRow(it, () => { it.done = !it.done; w.save({ items }); w.draw({ items }); })));
        if (!items.length) list.append(el("p", "dim", "Click to add something"));
      };
      w.click = w.edit;
    },
    edit(d, save) {
      const items = (d.items || []).map(i => ({ ...i })), list = el("div", "wlist"), add = label(el("input", "rename"), "Something to do");
      add.type = "text"; add.placeholder = "Add something, then Enter"; add.maxLength = 200; add.spellcheck = false; add.className = "typed";
      const clear = button("chip", "Clear finished", () => { items.splice(0, items.length, ...items.filter(i => !i.done)); change(); }, "Clear finished");
      const draw = () => {
        list.replaceChildren(...items.map((it, n) => {
          const r = tickRow(it, () => { it.done = !it.done; change(); });
          return el("div", "wline", r, button("round", "Remove " + it.t, () => { items.splice(n, 1); change(); }, svg("x")));
        }));
        clear.hidden = !items.some(i => i.done);
      };
      const change = () => { draw(); save({ items }); refit(); };
      add.onkeydown = e => {
        if (e.key !== "Enter" || !add.value.trim()) return;
        items.push({ t: add.value.trim(), done: false });
        add.value = "";
        change();
        list.scrollTop = 1e6;
      };
      draw();
      focusNext = () => add.focus();
      return [el("header", "slim", svg("check"), el("h2", "", "To do")), list, add, el("div", "wfoot", clear)];
    },
  },
  calc: {
    icon: "calc", name: "Calculator",
    make(w) { w.box.append(calculator(w.edit)); w.click = w.edit; },
    edit() {
      const c = calculator();
      c.tabIndex = -1;
      focusNext = () => c.focus();
      return [c];
    },
  },
  timer: {
    icon: "timer", name: "Timer",
    make(w) {
      // { len } while waiting, { len, end } while running, { len, left } while paused.
      let d = {}, rang = 0;
      const out = el("strong", "wnum"), ring = el("i", "wring"), go = button("round big", "Start", () => {
        if (rang) return set({ len: len() });
        if (d.end) return set({ len: len(), left: Math.max(0, d.end - Date.now()) });
        set({ len: len(), end: Date.now() + (d.left ?? len()) });
      });
      const len = () => d.len || 300000;
      const set = n => { rang = 0; w.save(n); w.draw(n); };
      const more = by => { const l = Math.max(60000, Math.min(35940000, len() + by * 60000)); set(d.end ? { len: l, end: d.end + l - len() } : { len: l }); };
      const step = (by, t) => button("chip", t + " minutes", () => more(by), t);
      w.box.append(ring, el("div", "wmid", out, el("div", "wbtns", step(-5, "-5"), step(-1, "-1"), go, step(1, "+1"), step(5, "+5"))),
        button("round wreset", "Start over", () => set({ len: len() }), svg("undo")));
      let icon = "";
      w.tick = () => {
        const left = d.end ? d.end - Date.now() : d.left ?? len(), s = Math.max(0, Math.ceil(left / 1000)), h = Math.floor(s / 3600);
        if (d.end && left <= 0 && !rang) rang = left > -60000 ? 1 : 99; // long over, say after a restart: no fuss
        if (rang && rang < 9) { rang++; sound("done"); }
        out.textContent = (h ? h + ":" : "") + String(Math.floor(s / 60) % 60).padStart(h ? 2 : 1, "0") + ":" + String(s % 60).padStart(2, "0");
        ring.style.setProperty("--p", Math.max(0, Math.min(1, left / len())));
        w.box.classList.toggle("ringing", !!rang);
        const want = rang ? "check" : d.end ? "pause" : "play";
        if (want !== icon) { go.replaceChildren(svg(icon = want)); label(go, { check: "Stop", pause: "Pause", play: "Start" }[want]); }
      };
      w.draw = n => { d = n || {}; w.tick(); };
    },
  },
  clock: {
    icon: "clock", name: "Clock",
    make(w) { w.box.append(timeEl("strong", "wnum", "time", "m"), timeEl("span", "dim", "date", "long")); w.draw = () => {}; },
  },
  stats: {
    icon: "pulse", name: "PC stats",
    make(w) {
      const line = (icon, name, get) => {
        const n = el("b"), bar = el("i", "wbar"), e = el("div", "wstat", svg(icon), el("span", "", name), n, bar);
        return [e, v => { const x = get(v); e.hidden = x == null; if (x == null) return; n.textContent = x + "%"; bar.style.setProperty("--v", x / 100); e.classList.toggle("hot", x >= 85); }];
      };
      const lines = [line("cpu", "CPU", v => v.cpu), line("ram", "Memory", v => v.ram), line("gpu", "Graphics", v => v.gpu)];
      w.box.append(...lines.map(l => l[0]));
      w.vitals = v => lines.forEach(l => l[1](v));
      w.draw = () => vitals && w.vitals(vitals);
    },
  },
  music: {
    icon: "note", name: "Now playing",
    make(w) {
      const song = el("b"), who = el("small", "dim"), play = button("round big", "Play or pause", () => invoke("media", { what: "toggle" }));
      const back = button("round", "Previous track", () => invoke("media", { what: "prev" }), svg("prev")), skip = button("round", "Next track", () => invoke("media", { what: "next" }), svg("next"));
      w.box.append(el("div", "wsong", song, who), el("div", "wbtns", back, play, skip));
      let was = null;
      w.vitals = v => {
        const m = v.media, on = !!m?.playing;
        song.textContent = m ? m.title || "Playing" : "Nothing playing";
        who.textContent = m?.artist || "";
        play.disabled = back.disabled = skip.disabled = !m;
        if (on !== was) play.replaceChildren(svg((was = on) ? "pause" : "play"));
      };
      w.draw = () => w.vitals(vitals || {});
    },
  },
};
function tickRow(it, flipIt) {
  const b = button("wtick" + (it.done ? " done" : ""), it.t, flipIt, el("i", "tick", svg("check")), el("span", "", it.t));
  b.setAttribute("aria-pressed", !!it.done);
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
function calculator(onFace) {
  const sumLine = el("span"), out = el("b", "", "0"), face = el("div", "cface", sumLine, out);
  let text = "", fresh = false;
  const show = () => { out.textContent = text || "0"; const v = /[+−×÷%(]/.test(text.slice(1)) ? reckon(text) : NaN; sumLine.textContent = !fresh && Number.isFinite(v) ? "= " + tidyNum(v) : fresh || ""; };
  const press = k => {
    if (k === "C") { text = ""; fresh = false; return show(); }
    if (k === "back") { text = fresh ? "" : text.slice(0, -1); fresh = false; return show(); }
    if (k === "=") {
      const v = reckon(text);
      if (!text) return;
      if (!Number.isFinite(v)) { sound("no"); face.classList.add("nope"); return setTimeout(() => face.classList.remove("nope"), 450); }
      fresh = text + " =";
      text = tidyNum(v).replace(/e\+?/, "e");
      return show();
    }
    const op = /[+×÷−]/.test(k);
    if (fresh && !op && k !== "%") text = ""; // a new sum
    fresh = false;
    if (op && /[+−×÷]$/.test(text)) text = text.slice(0, -1);
    if (op && !text && k !== "−") return;
    if (k === "." && /\.\d*$/.test(text)) return;
    if (text.length < 40) text += k;
    show();
  };
  const keys = ["C", "back", "%", "÷", "7", "8", "9", "×", "4", "5", "6", "−", "1", "2", "3", "+", "0", ".", "="];
  const names = { C: "Clear", back: "Delete the last one", "%": "Percent", "÷": "Divide", "×": "Times", "−": "Minus", "+": "Plus", "=": "Equals", ".": "Point" };
  const box = el("div", "calc", face, el("div", "ckeys", ...keys.map(k => button("ckey" + (/[÷×−+]/.test(k) ? " op" : k === "=" ? " eq" : k === "0" ? " zero" : ""), names[k] || k, () => press(k), k === "back" ? svg("back") : k))));
  box.onkeydown = e => {
    if (e.ctrlKey || e.altKey) return;
    const k = { "*": "×", "/": "÷", "-": "−", ",": ".", Enter: "=", Backspace: "back", Delete: "C", c: "C" }[e.key] || e.key;
    if (k.length === 1 && !/[\d.+−×÷%()=C]/.test(k) || k.length > 1 && k !== "back") return;
    e.preventDefault();
    press(k);
  };
  return box;
}

// ---------- on the desktop ----------
function newWidget(it) {
  const kindOf = WIDGETS[it.widget], box = el("div", "wbox w-" + it.widget), t = el("div", "tile-fs widget", box);
  const w = { box, draw: () => {}, seen: "" };
  w.save = data => { w.seen = JSON.stringify(data); t.item.data = data; invoke("widget_save", { id: t.item.path, data }).catch(e => note("widget: " + e)); };
  w.edit = () => { const r = box.getBoundingClientRect(); invoke("open_panel", { kind: "edit", id: t.item.path, x: r.left + r.width / 2, y: r.top }); };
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
  const now = JSON.stringify(it.data);
  if (now !== t.widget.seen) { t.widget.seen = now; t.widget.draw(it.data || {}); }
  tickSoon();
}
const homeWidgets = () => [...desk.tiles.values()].filter(t => t.widget).map(t => t.widget);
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
let lastWords = null; // what still has to be saved
function editWidget(it) {
  let timer = 0, next = null;
  const send = () => { clearTimeout(timer); lastWords = null; if (next) { const data = next; next = null; invoke("widget_save", { id: it.path, data }).catch(e => { sound("no"); note("widget: " + e); }); } };
  return WIDGETS[it.widget]?.edit?.(it.data || {}, data => { next = data; lastWords = send; clearTimeout(timer); timer = setTimeout(send, 350); });
}
