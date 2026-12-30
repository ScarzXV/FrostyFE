"use strict";
// The volume mixer and each app's EQ. The same pieces sit in the pop-out and in Settings.
const MX = { state: null, rows: new Map(), box: null, eq: null, order: [], timer: 0, wave: null };
Object.assign(PATHS, {
  mixer: "M6 4v7M6 15v5M12 4v3M12 11v9M18 4v9M18 17v3M4 13h4M10 9h4M16 15h4",
  mic: "M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3M6 11a6 6 0 0 0 12 0M12 17v4M9 21h6",
  micoff: "M15 9V6a3 3 0 0 0-5.900-.8M9 9v3a3 3 0 0 0 4.500 2.600M6 11a6 6 0 0 0 9.500 4.900M18 11a6 6 0 0 1-.4 2.200M12 17v4M9 21h6M4 4l16 16",
  curve: "M3 15c3 0 3-7 6.500-7S13 16 16 16s2.500-5 5-5",
  deck: "M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2M7 9h2v2H7zM11 9h2v2h-2zM15 9h2v2h-2zM7 13.500h2v2H7zM11 13.500h2v2h-2zM15 13.500h2v2h-2z",
  head: "M5 13v-1a7 7 0 0 1 14 0v1M5 13h2.500v6H6a1 1 0 0 1-1-1zM19 13h-2.500v6H18a1 1 0 0 0 1-1z",
});
/** Levels only come while someone is looking. */
const mixerSeen = () => MX.box?.isConnected && (kind === "panel" ? document.documentElement.classList.contains("in") : stage.open && stage.page === "settings");
function mixerBeat(first) {
  clearTimeout(MX.timer);
  if (!first && !mixerSeen()) { MX.box = null; return void invoke("mixer_watch", { on: false, eq: null }).catch(() => {}); }
  invoke("mixer_watch", { on: true, eq: MX.eq?.key || null }).catch(() => {});
  MX.timer = setTimeout(mixerBeat, 2000);
}
const mixSend = (key, what) => { const s = eased(v => invoke("mixer_set", { key, what, value: v })); return v => s(v, true); };
/** A slider whose track also shows how loud it is right now. */
function mixSlider(name, get, key) {
  const r = label(el("input"), name), o = el("output"), send = mixSend(key, "vol");
  const box = el("div", "vol live", r, o);
  let held = 0;
  r.type = "range"; r.min = 0; r.max = 100;
  const paint = () => { o.textContent = r.value; r.style.setProperty("--v", r.value / 100); };
  r.oninput = () => { held = Date.now(); paint(); send(+r.value); };
  box.addEventListener("wheel", e => { if (!e.ctrlKey && document.activeElement === r) { e.preventDefault(); r.value = +r.value + (e.deltaY < 0 ? 2 : -2); r.oninput(); } }, { passive: false });
  box.sync = () => { if (Date.now() - held > 1500) { r.value = get(); paint(); } };
  box.level = v => r.style.setProperty("--l", Math.min(1, v * r.value / 100 * 1.02).toFixed(3));
  box.loud = v => r.style.setProperty("--l", Math.min(1, v).toFixed(3));
  return box;
}
/** Which device sound goes to, or comes from. */
function devicePick(kindOf) {
  const list = el("div", "sub outs"), name = el("span"), b = button("row more", "Choose the device", () => { list.hidden = !list.hidden; b.setAttribute("aria-expanded", !list.hidden); kind === "panel" && refit(); }, svg(kindOf === "outs" ? "head" : "mic"), name, svg("chev"));
  list.hidden = true;
  b.setAttribute("aria-expanded", false);
  let was = "";
  const sync = () => {
    const l = MX.state?.[kindOf] || [], sig = JSON.stringify(l);
    if (sig === was) return;
    was = sig;
    name.textContent = l.find(d => d.on)?.name || (kindOf === "outs" ? "No speakers or headphones" : "No microphone");
    list.replaceChildren(...l.map(d => { const c = button("row", d.name, () => { invoke("mixer_set", { key: "", what: "device", value: d.id }); sound("on"); }, el("span", "", d.name), el("i", "tick", svg("check"))); c.setAttribute("aria-pressed", d.on); return c; }));
  };
  return { parts: [b, list], sync };
}
const EQ_WORDS = { off: "EQ", on: "EQ", ready: "EQ", cant: "EQ" };
function mixRow(a, openEq) {
  const get = () => MX.state?.apps.find(x => x.key === a.key) || a;
  const face = button("mface", "Mute " + a.name, () => { const on = !get().muted; get().muted = on; sync(); sound(on ? "off" : "on"); invoke("mixer_set", { key: a.key, what: "mute", value: on }); }, a.key === "system" ? svg("bell") : a.key === "frosty" ? svg("frost") : appIcon(a.icon, a.name));
  const v = mixSlider(a.name + " volume", () => get().vol, a.key), sub = el("small");
  const eq = a.can && button("chip eqb", "EQ for " + a.name, () => openEq(a.key), svg("curve"), EQ_WORDS.off);
  const r = el("div", "mrow", face, el("div", "mmid", el("div", "mname", el("b", "", a.name), sub), v), eq);
  const sync = () => {
    const s = get();
    v.sync();
    r.classList.toggle("muted", !!s.muted);
    r.classList.toggle("quiet", !s.playing);
    face.setAttribute("aria-pressed", !!s.muted);
    sub.textContent = s.muted ? "Muted" : s.eq === "cant" ? "EQ can't reach it" : s.eq !== "off" && s.preset ? s.preset : "";
    if (eq) { eq.classList.toggle("on", s.eq === "on" || s.eq === "ready"); eq.classList.toggle("bad", s.eq === "cant"); eq.title = s.why || ""; }
  };
  r.sync = sync; r.meter = v; r.key = a.key;
  sync();
  return r;
}
/** Everything with a volume. `openEq` is called with an app. */
async function mixerBox(openEq) {
  MX.eq = null;
  MX.state = await invoke("mixer_state", { eq: null }) || { apps: [], outs: [], ins: [] };
  MX.order = [...MX.state.apps].sort((a, b) => b.can - a.can || b.playing - a.playing).map(a => a.key);
  MX.rows.clear();
  const mute = (key, on, off) => { const b = button("mface", "Mute", () => { const m = MX.state[key]; if (!m) return; m.muted = !m.muted; draw(); sound(m.muted ? "off" : "on"); invoke("mixer_set", { key, what: "mute", value: m.muted }); }); b.sync = () => { b.replaceChildren(svg(MX.state?.[key]?.muted ? off : on)); b.setAttribute("aria-pressed", !!MX.state?.[key]?.muted); }; return b; };
  const all = mixSlider("Volume", () => MX.state?.master?.vol ?? 0, "master"), mic = mixSlider("Microphone", () => MX.state?.mic?.vol ?? 0, "mic");
  const mA = mute("master", "vol", "mute"), mM = mute("mic", "mic", "micoff"), out = devicePick("outs"), inn = devicePick("ins");
  const list = el("div", "mlist"), none = el("p", "say note", "Nothing is making sound right now.");
  const top = el("div", "mrow top", mA, el("div", "mmid", el("div", "mname", el("b", "", "Everything")), all)), low = el("div", "mrow", mM, el("div", "mmid", el("div", "mname", el("b", "", "Microphone")), mic));
  const box = el("div", "mixer", top, ...out.parts, el("h3", "", "Apps"), list, none, el("div", "gap"), low, ...inn.parts);
  const draw = () => {
    const s = MX.state;
    if (!s?.apps) return;
    const before = MX.rows.size;
    for (const a of s.apps) if (!MX.order.includes(a.key)) MX.order.push(a.key);
    for (const [k, r] of MX.rows) if (!s.apps.some(a => a.key === k)) { r.remove(); MX.rows.delete(k); }
    for (const k of MX.order) {
      const a = s.apps.find(x => x.key === k);
      if (!a) continue;
      let r = MX.rows.get(k);
      if (!r) { MX.rows.set(k, r = mixRow(a, openEq)); list.append(r); }
      r.sync();
    }
    none.hidden = s.apps.length > 0;
    top.classList.toggle("muted", !!s.master?.muted); low.hidden = !s.mic; low.classList.toggle("muted", !!s.mic?.muted);
    all.sync(); mic.sync(); mA.sync(); mM.sync(); out.sync(); inn.sync();
    if (before && before !== MX.rows.size && kind === "panel" && box.isConnected) refit();
  };
  box.draw = draw;
  box.levels = l => { all.loud(l.master); for (const [k, r] of MX.rows) r.meter.loud(l.apps[k] || 0); };
  draw();
  MX.box = box;
  mixerBeat(true);
  return box;
}

// ---------- the EQ ----------
const EQ_LOW = 20, EQ_SPAN = Math.log(1000), EQ_TOP = 15;
const eqX = f => Math.log(f / EQ_LOW) / EQ_SPAN, eqF = x => EQ_LOW * Math.exp(x * EQ_SPAN);
/** The same filters the app uses, so the line drawn is what you hear. */
function eqCoef({ kind: k, f, g, q }) {
  const w = 2 * Math.PI * Math.min(f, 22560) / 48000, a = 10 ** (g / 40);
  if (k !== "bell") {
    const s = k === "high" ? -1 : 1, c = Math.cos(w) * s, t = 2 * Math.sqrt(a) * Math.sin(w) / (2 * q), a0 = a + 1 + (a - 1) * c + t;
    return [a * (a + 1 - (a - 1) * c + t) / a0, s * 2 * a * (a - 1 - (a + 1) * c) / a0, a * (a + 1 - (a - 1) * c - t) / a0, s * -2 * (a - 1 + (a + 1) * c) / a0, (a + 1 + (a - 1) * c - t) / a0];
  }
  const G = a * a, d = 1 / (2 * a * q), e = Math.exp(-d * w), a1 = -2 * e * (d <= 1 ? Math.cos(Math.sqrt(1 - d * d) * w) : Math.cosh(Math.sqrt(d * d - 1) * w)), a2 = e * e;
  const p1 = Math.sin(w / 2) ** 2, p0 = 1 - p1, p2 = 4 * p0 * p1, n0 = (1 + a1 + a2) ** 2, n1 = (1 - a1 + a2) ** 2, n2 = -4 * a2;
  const r1 = (n0 * p0 + n1 * p1 + n2 * p2) * G * G, r2 = (-n0 + n1 + 4 * (p0 - p1) * n2) * G * G, m2 = (r1 - r2 * p1 - n0) / (4 * p1 * p1), m1 = r2 + n0 + 4 * (p1 - p0) * m2;
  const k0 = Math.sqrt(Math.max(0, n0)), k1 = Math.sqrt(Math.max(0, m1)), u = (k0 + k1) / 2, b0 = (u + Math.sqrt(Math.max(0, u * u + m2))) / 2;
  return [b0, (k0 - k1) / 2, -m2 / (4 * b0), a1, a2];
}
function eqDb(coefs, f) {
  const w = 2 * Math.PI * f / 48000, c1 = Math.cos(w), s1 = Math.sin(w), c2 = Math.cos(2 * w), s2 = Math.sin(2 * w);
  let m = 1;
  for (const [b0, b1, b2, a1, a2] of coefs) m *= Math.hypot(b0 + b1 * c1 + b2 * c2, b1 * s1 + b2 * s2) / Math.hypot(1 + a1 * c1 + a2 * c2, a1 * s1 + a2 * s2);
  return 20 * Math.log10(m);
}
const eqFlat = () => [["low", 80, .7], ["bell", 200, 1], ["bell", 500, 1], ["bell", 1500, 1], ["bell", 4500, 1], ["high", 10000, .7]].map(([kind, f, q]) => ({ kind, f, g: 0, q }));
/** Each: how much every point goes up or down, and anything moved or made wider. */
const EQ_SETS = {
  Flat: [[0, 0, 0, 0, 0, 0]],
  Bass: [[6, 2, -1, 0, 0, 1], { 0: { f: 75 } }],
  Warm: [[2.5, 2, 0, -.5, -1.5, -2]],
  Bright: [[0, -1, -.5, 1, 2.5, 4]],
  "Clear voices": [[-6, -2.5, 0, 3, 3.5, 0], { 0: { f: 110 }, 3: { f: 1800, q: .8 }, 4: { f: 3800 } }],
  Footsteps: [[-7, -3, 0, 2, 6, 1], { 0: { f: 120 }, 3: { f: 1500 }, 4: { f: 3400, q: .8 } }],
  Movie: [[4, 1, -1.5, 1.5, 2, 2.5], { 0: { f: 60 } }],
  Night: [[-8, -3, 0, 1.5, 0, -3], { 0: { f: 130 } }],
  "Less harsh": [[0, 0, 0, -1, -4, -2.5], { 4: { f: 3600, q: .9 } }],
};
function eqPreset(name) {
  const [g, more = {}] = EQ_SETS[name];
  return eqFlat().map((b, i) => ({ ...b, g: g[i], ...more[i] }));
}
const hz = f => (f >= 1000 ? (f / 1000).toFixed(f >= 10000 ? 0 : 1).replace(/\.0$/, "") + " kHz" : Math.round(f) + " Hz"), dbs = g => (g > 0 ? "+" : "") + (Math.abs(g) < .05 ? "0" : g.toFixed(1)) + " dB";
const POINT = ["Lows", "Punch", "Body", "Mids", "Presence", "Air"];

/** One app's EQ: drag the points, or use the sliders. */
async function eqBox(key, back) {
  const st = MX.state = await invoke("mixer_state", { eq: key }) || MX.state || { apps: [] }, a = st.apps.find(x => x.key === key);
  if (!a) return null;
  const got = await invoke("eq_get", { key });
  let eq = got.eq, own = got.presets, sel = 0, was = null;
  const W = 640, H = 250, y = g => H / 2 - g / EQ_TOP * (H / 2 - 14), save = eased((v, keep) => invoke("eq_set", { key, eq: v, keep: !!keep }));
  const send = keep => save(JSON.parse(JSON.stringify(eq)), keep);
  /** Moving anything turns it on: that's what you'd expect to hear. */
  const touch = keep => { eq.preset = ""; if (!eq.on) { eq.on = true; turn(); } draw(); send(keep); };

  const s = document.createElementNS(NS, "svg"), wave = document.createElementNS(NS, "path"), fill = document.createElementNS(NS, "path"), line2 = document.createElementNS(NS, "path"), lines = document.createElementNS(NS, "path");
  s.setAttribute("viewBox", `0 0 ${W} ${H}`); s.setAttribute("preserveAspectRatio", "none"); s.setAttribute("aria-hidden", "true");
  for (const [e, c] of [[lines, "grid"], [wave, "wave"], [fill, "under"], [line2, "curve"]]) { e.setAttribute("class", c); s.append(e); }
  const marks = [50, 100, 200, 500, 1000, 2000, 5000, 10000];
  lines.setAttribute("d", marks.map(f => `M${(eqX(f) * W).toFixed(1)} 0V${H}`).join("") + [-12, -6, 0, 6, 12].map(g => `M0 ${y(g)}H${W}`).join(""));
  const graph = el("div", "eqg", s, ...marks.map(f => { const m = el("small", "", f >= 1000 ? f / 1000 + "k" : f); m.style.left = eqX(f) * 100 + "%"; return m; }));
  const dots = eq.bands.map((b, i) => {
    const d = button("eqdot", POINT[i] || "Point " + (i + 1), () => pick(i), String(i + 1));
    d.dataset.quiet = "";
    d.onpointerdown = e => { if (e.button) return; e.preventDefault(); d.focus({ preventScroll: true }); grab(i, e); };
    d.onkeydown = e => {
      const m = { ArrowUp: [0, .5], ArrowDown: [0, -.5], ArrowLeft: [-1, 0], ArrowRight: [1, 0] }[e.key];
      if (!m) return;
      e.preventDefault(); e.stopPropagation();
      pick(i); shift(eq.bands[i], eqX(eq.bands[i].f) + m[0] * .01, eq.bands[i].g + m[1]); touch(true);
    };
    d.onfocus = () => pick(i);
    return d;
  });
  graph.append(...dots);
  const shift = (b, x, g) => { b.f = Math.round(Math.max(EQ_LOW, Math.min(20000, eqF(x)))); b.g = Math.round(Math.max(-EQ_TOP, Math.min(EQ_TOP, g)) * 10) / 10; if (Math.abs(b.g) < .25) b.g = 0; };
  function grab(i, e) {
    pick(i);
    const r = graph.getBoundingClientRect(), b = eq.bands[i], from = { x: eqX(b.f), g: b.g, cx: e.clientX, cy: e.clientY };
    let moved = false;
    graph.setPointerCapture(e.pointerId);
    graph.classList.add("held"); sound("lift");
    graph.onpointermove = m => {
      if (!moved && Math.hypot(m.clientX - from.cx, m.clientY - from.cy) < 3) return;
      moved = true;
      const k = m.shiftKey ? .25 : 1; // finer with Shift
      shift(b, from.x + (m.clientX - from.cx) / r.width * k, from.g - (m.clientY - from.cy) / (r.height * (H / 2 - 14) / H) * EQ_TOP * k);
      touch(false);
    };
    graph.onpointerup = graph.onpointercancel = () => { graph.onpointermove = graph.onpointerup = graph.onpointercancel = null; graph.classList.remove("held"); if (moved) { touch(true); sound("drop"); } };
  }
  graph.ondblclick = () => { eq.bands[sel].g = 0; touch(true); sound("drop"); };
  // A press anywhere takes the closest point along.
  graph.onpointerdown = e => {
    if (e.button || e.target.closest(".eqdot")) return;
    const r = graph.getBoundingClientRect(), x = (e.clientX - r.left) / r.width, i = eq.bands.reduce((m, b, n) => (Math.abs(eqX(b.f) - x) < Math.abs(eqX(eq.bands[m].f) - x) ? n : m), 0);
    e.preventDefault();
    if (Math.abs(eqX(eq.bands[i].f) - x) < .1) grab(i, e);
  };
  graph.addEventListener("wheel", e => { e.preventDefault(); const b = eq.bands[sel]; b.q = Math.round(Math.max(.3, Math.min(8, b.q * (e.deltaY < 0 ? 1.12 : .89))) * 100) / 100; touch(true); }, { passive: false });

  // the chosen point
  const names = el("b"), range = (text, min, max, step, get, set, show) => {
    const r = label(el("input"), text), o = el("output");
    r.type = "range"; r.min = min; r.max = max; r.step = step;
    r.oninput = () => { set(eq.bands[sel], +r.value); touch(false); };
    r.onchange = () => touch(true);
    const l = el("label", "eqs", el("span", "", text), el("div", "vol", r, o));
    l.sync = b => { if (document.activeElement !== r || !r.matches(":active")) r.value = get(b); o.textContent = show(b); r.style.setProperty("--v", (r.value - min) / (max - min)); };
    return l;
  };
  const ctl = [range("Amount", -EQ_TOP, EQ_TOP, .1, b => b.g, (b, v) => { b.g = v; }, b => dbs(b.g)), range("Pitch", 0, 1, .002, b => eqX(b.f), (b, v) => { b.f = Math.round(eqF(v)); }, b => hz(b.f)), range("Width", 0, 1, .01, b => 1 - Math.log(b.q / .3) / Math.log(8 / .3), (b, v) => { b.q = Math.round(.3 * (8 / .3) ** (1 - v) * 100) / 100; }, b => (b.q > 3 ? "Narrow" : b.q > 1.3 ? "Medium" : b.q > .6 ? "Wide" : "Very wide"))];
  const lv = label(el("input"), "Loudness"), lo = el("output");
  lv.type = "range"; lv.min = -12; lv.max = 12; lv.step = .5;
  lv.oninput = () => { eq.level = +lv.value; touch(false); };
  lv.onchange = () => touch(true);

  // presets
  const chips = el("div", "tags eqsets"), typed = label(el("input", "rename"), "Name for your preset"), keep = el("div", "eqsave", typed, button("chip go", "Save", () => store(), "Save"));
  typed.type = "text"; typed.placeholder = "Name it"; typed.maxLength = 40; typed.spellcheck = false;
  typed.onkeydown = e => { if (e.key === "Enter") store(); if (e.key === "Escape") { e.stopPropagation(); keep.hidden = true; fit(); } };
  keep.hidden = true;
  const fit = () => kind === "panel" && refit();
  const use = (name, bands, level) => { eq = { ...eq, on: true, bands: bands.map(b => ({ ...b })), level, preset: name }; turn(); draw(); send(true); };
  async function store() {
    const n = typed.value.trim();
    if (!n) { sound("no"); return typed.focus(); }
    eq.preset = n;
    try { await invoke("eq_preset", { name: n, eq }); } catch (e) { note("preset: " + e); return sound("no"); }
    own = [...own.filter(p => p.preset.toLowerCase() !== n.toLowerCase()), JSON.parse(JSON.stringify(eq))];
    keep.hidden = true; typed.value = "";
    sound("done"); send(true); sets(); draw(); fit();
  }
  function sets() {
    const one = (name, fn) => { const b = button("chip", name, fn, name); b.name = name; return b; };
    const mine = p => { const b = one(p.preset, () => use(p.preset, p.bands, p.level)); b.oncontextmenu = e => { e.preventDefault(); drop(); }; const drop = async () => { if (!b.classList.contains("sure")) { b.classList.add("sure"); b.lastChild.textContent = "Remove?"; return setTimeout(() => { b.classList.remove("sure"); b.lastChild.textContent = p.preset; }, 2500); } await invoke("eq_preset", { name: p.preset, eq: null }).catch(() => {}); own = own.filter(x => x !== p); sound("gone"); sets(); draw(); fit(); }; const x = button("chipx", "Remove " + p.preset, e => { e.stopPropagation(); drop(); }, svg("x")); return el("span", "ownset", b, x); };
    chips.replaceChildren(...Object.keys(EQ_SETS).map(n => one(n, () => use(n, eqPreset(n), 0))), ...own.map(mine), button("chip", "Save as your own", () => { keep.hidden = !keep.hidden; fit(); typed.focus(); }, svg("plus"), "Save as"));
  }

  // on, off, and how it's going
  const flipB = button("eqon", "EQ", () => { eq.on = !eq.on; turn(); draw(); send(true); }, el("i", "knob")), sub = el("small");
  const turn = () => { flipB.setAttribute("aria-pressed", eq.on); graph.classList.toggle("off", !eq.on); graph.classList.toggle("on", eq.on); };
  const hintBox = el("p", "hint eqhint");
  function status() {
    const x = MX.state?.apps?.find(z => z.key === key);
    const t = !eq.on ? "Off" : !x || x.eq === "off" ? "Starting" : x.eq === "cant" ? x.why : x.eq === "on" ? `On${x.delay ? `, ${x.delay} ms behind` : ""}` : "On, waiting for sound";
    if (sub.textContent !== t) sub.textContent = t;
    sub.classList.toggle("bad", eq.on && x?.eq === "cant");
    const h = MX.state?.order === 1 ? "" : "Streaming? While an app's EQ is on, record Desktop Audio in OBS. Capturing that one app by itself would come out silent.";
    if (hintBox.textContent !== h || hintBox.hidden === !!h) { hintBox.textContent = h; hintBox.hidden = !h; if (was !== null) fit(); }
    was = h;
  }
  function pick(i) { if (sel === i && was !== null && dots[i].classList.contains("sel")) return; sel = i; draw(); }
  function draw() {
    const c = eq.bands.filter(b => Math.abs(b.g) > .01).map(eqCoef), pts = [];
    for (let i = 0; i <= 160; i++) pts.push(`${(i / 160 * W).toFixed(1)} ${Math.max(-20, Math.min(H + 20, y(eqDb(c, eqF(i / 160))))).toFixed(1)}`);
    line2.setAttribute("d", "M" + pts.join("L"));
    fill.setAttribute("d", `M0 ${H / 2}L${pts.join("L")}L${W} ${H / 2}Z`);
    eq.bands.forEach((b, i) => {
      const d = dots[i];
      if (!d) return;
      d.style.left = eqX(b.f) * 100 + "%"; d.style.top = y(Math.max(-EQ_TOP, Math.min(EQ_TOP, b.g))) / H * 100 + "%";
      d.classList.toggle("sel", i === sel); d.classList.toggle("flat", Math.abs(b.g) < .05);
      label(d, `${POINT[i] || "Point " + (i + 1)}, ${hz(b.f)}, ${dbs(b.g)}`);
    });
    names.textContent = POINT[sel] || "Point " + (sel + 1);
    ctl.forEach(x => x.sync(eq.bands[sel]));
    lv.value = eq.level; lo.textContent = dbs(eq.level); lv.style.setProperty("--v", (eq.level + 12) / 24);
    for (const b of chips.querySelectorAll(".chip")) if (b.name) b.setAttribute("aria-pressed", b.name === eq.preset);
    status();
  }
  // the live sound behind it, eased so it breathes instead of flickering
  let now = null, want = null, raf = 0;
  const step = () => {
    raf = 0;
    if (!want || !graph.isConnected) return;
    now ??= want.map(() => 0);
    let far = 0;
    now = now.map((v, i) => { const d = want[i] - v; far = Math.max(far, Math.abs(d)); return v + d * (d > 0 ? .5 : .14); });
    const n = now.length - 1, p = now.map((v, i) => [i / n * W, H - v * (H - 10)]);
    let d = `M0 ${H}L${p[0].map(v => v.toFixed(1)).join(" ")}`;
    for (let i = 1; i <= n; i++) { const [x0, y0] = p[i - 1], [x1, y1] = p[i], m = ((x0 + x1) / 2).toFixed(1); d += `C${m} ${y0.toFixed(1)} ${m} ${y1.toFixed(1)} ${x1.toFixed(1)} ${y1.toFixed(1)}`; }
    wave.setAttribute("d", d + `L${W} ${H}Z`);
    if (far > .004) raf = requestAnimationFrame(step);
  };
  const box = el("div", "eqbox",
    el("header", "slim", button("round", "Back to the mixer", back, svg("back2")), appIcon(a.icon, a.name), el("div", "names", el("h2", "", a.name), sub), flipB),
    graph,
    el("div", "eqctl", names, ...ctl),
    el("h3", "", "Presets"), chips, keep,
    el("label", "eqs loud", el("span", "", "Loudness"), el("div", "vol", lv, lo)), hintBox);
  box.draw = status;
  box.levels = l => { want = l.wave || (now ? now.map(() => 0) : null); if (want && !raf) raf = requestAnimationFrame(step); };
  sets(); turn(); draw();
  MX.eq = { key }; MX.box = box;
  mixerBeat(true);
  return box;
}

PANELS.mixer = async () => {
  sheetWide = 430;
  const box = await mixerBox(key => { sound("slide"); invoke("open_panel", { kind: "eq", id: key, x: 0 }); });
  return [el("header", "slim", svg("mixer"), el("h2", "", "Volume mixer")), box];
};
PANELS.eq = async p => {
  sheetWide = 620;
  const box = await eqBox(p.id, () => { sound("slide"); invoke("open_panel", { kind: "mixer", id: null, x: 0 }); });
  return box && [box];
};
/** The same, inside the Settings page. */
async function mixerTab() {
  const host = el("div", "mhost"), show = async key => {
    const b = key ? await eqBox(key, () => { sound("slide"); show(null); }) : await mixerBox(k => { sound("slide"); show(k); });
    if (b) host.replaceChildren(b); else if (key) show(null);
  };
  await show(null);
  const saved = ((await invoke("eq_get", { key: "" }))?.all || []).filter(e => !MX.state?.apps?.some(a => a.key === e.key));
  const nice = k => { const n = k.split("\\").pop().replace(/\.exe$/i, ""); return n[0].toUpperCase() + n.slice(1); };
  return [host,
    part("EQ",
      pickOne("Delay", "Normal suits nearly everything. Quick is better for games, Safe if sound ever crackles", [["quick", "Quick"], ["normal", "Normal"], ["safe", "Safe"]], cfg.audio?.delay || "normal", v => put("audio.delay", v)),
      el("p", "hint", "An app's EQ stays with it, also after it updates. Nothing is added to the app or to Windows: Frosty turns the app down and plays its sound itself, a moment later.")),
    saved.length > 0 && part("Saved for apps that aren't open", ...saved.map(({ key: k, ...e }) => line(nice(k), e.on ? e.preset || "Your own" : "Off", button("round", "Forget its EQ", async ev => { const r = ev.currentTarget.closest(".set"); await invoke("eq_forget", { key: k }); sound("gone"); r.remove(); }, svg("x"))))),
  ].filter(Boolean);
}
if (kind === "panel" || kind === "stage") {
  me.listen("mixer", e => { MX.state = e.payload; if (MX.box?.isConnected) MX.box.draw(); });
  me.listen("levels", e => { if (MX.box?.isConnected) MX.box.levels(e.payload); });
}

// ---------- Stream Deck ----------
const DECKS = [["classic", "Stream Deck", "15 keys", 5, 3], ["mini", "Mini", "6 keys", 3, 2], ["xl", "XL", "32 keys", 8, 4], ["plus", "Plus (+)", "8 keys, 4 dials", 4, 2, 4], ["plusxl", "Plus XL", "36 keys, 6 dials", 9, 4, 6], ["neo", "Neo", "8 keys, info bar", 4, 2, -1], ["studio", "Studio", "32 keys, 2 dials", 16, 2, 2], ["pedal", "Pedal", "3 pedals", 3, 1]];
/** A little drawing of each one, so you can go by how yours looks. */
function deckFace(cols, rows, dials = 0) {
  const s = document.createElementNS(NS, "svg"), p = document.createElementNS(NS, "path"), body = document.createElementNS(NS, "path"), k = Math.min(9, 78 / cols - 2), g = 2, w = cols * (k + g) - g, more = dials ? 10 : 0, h = rows * (k + g) - g + more, x0 = (96 - w) / 2, y0 = (54 - h) / 2;
  const rr = (x, y, a, b, r) => `M${x + r} ${y}h${a - 2 * r}a${r} ${r} 0 0 1 ${r} ${r}v${b - 2 * r}a${r} ${r} 0 0 1 ${-r} ${r}h${2 * r - a}a${r} ${r} 0 0 1 ${-r} ${-r}v${2 * r - b}a${r} ${r} 0 0 1 ${r} ${-r}z`;
  let d = "";
  for (let y = 0; y < rows; y++) for (let x = 0; x < cols; x++) d += rr(x0 + x * (k + g), y0 + y * (k + g), k, k, k * .24);
  for (let i = 0; i < dials; i++) { const r = 2.8, x = x0 + w * (i + .5) / dials; d += `M${x - r} ${y0 + h - 2.5}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0`; }
  if (dials < 0) d += rr(x0 + w * .25, y0 + h - 5.5, w * .5, 5.5, 2);
  s.setAttribute("viewBox", "0 0 96 54"); s.setAttribute("aria-hidden", "true"); s.setAttribute("class", "dface");
  body.setAttribute("d", rr(x0 - 5, y0 - 5, w + 10, h + 10, 6)); body.setAttribute("class", "dbody"); p.setAttribute("d", d); p.setAttribute("class", "dkeys");
  s.append(body, p);
  return s;
}
function deckPick(now, set) {
  const box = el("div", "decks");
  const one = (id, name, sub, face) => { const b = button("dpick", name + ", " + sub, () => { for (const x of box.children) x.setAttribute("aria-pressed", x === b); sound("tap"); set(id); }, face, el("b", "", name), el("small", "", sub)); b.setAttribute("aria-pressed", now === id); b.dataset.quiet = ""; return b; };
  box.append(...DECKS.map(([id, name, sub, c, r, d]) => one(id, name, sub, deckFace(c, r, d))), one("auto", "Not sure", "Frosty finds out", svg("search")));
  return box;
}
let deckLive = null;
/** Where things stand, with the one thing to do next. */
function deckStatus(changed) {
  const box = el("div", "dstat"), icon = el("i"), text = el("span", "words"), act2 = el("span");
  const again = async s => {
    s ??= await invoke("deck_state");
    const got = (Array.isArray(s.found) ? s.found : []).map(d => d.kind), old = s.plugin && s.plugin !== s.newest;
    const [ok, t, h, b] = !s.app ? [0, "Elgato's app isn't here yet", "Frosty's keys live inside it. Install it, then come back", ["Get it", () => invoke("open_link", { url: "https://www.elgato.com/downloads" })]]
      : !s.plugin ? [0, "One more click", "Elgato's app will ask if you want to add Frosty's keys. Say Install", ["Add the keys", add]]
      : old ? [1, "Newer keys are ready", "Elgato's app will ask first", ["Update them", add]]
      : !s.linked ? [0, "Added. Waiting for your Stream Deck", "It links up by itself while Elgato's app is open"]
      : [1, got.length ? "Linked to your " + got.join(" and ") : "Linked", "In Elgato's app, drag Smart key from the FrostyFE list onto every key"];
    icon.replaceChildren(svg(ok ? "check" : "deck")); icon.className = ok ? "ok" : "";
    text.replaceChildren(el("em", "", t), el("small", "", h));
    act2.replaceChildren(...(b ? [button("chip" + (s.plugin && !old ? "" : " go"), b[0], b[1], b[0])] : []));
    changed?.(s);
  };
  const add = async () => { try { await invoke("deck_install"); sound("on"); } catch (e) { text.lastChild.textContent = e; sound("no"); } let n = 0; const look = () => { if (box.isConnected && n++ < 40) { again(); setTimeout(look, 1500); } }; setTimeout(look, 1500); };
  box.append(icon, text, act2);
  deckLive = s => { if (box.isConnected) again(s); };
  again();
  return box;
}
async function deckTab() {
  const d = { on: false, model: "auto", ...cfg.deck };
  const rest = el("div", "fold", part("", deckStatus()), part("Which one do you have?", deckPick(d.model, v => put("deck.model", v))),
    part("The keys", el("p", "hint", "Smart key fills itself in for the Stream Deck you have: Frosty's pages, your latest games with their covers, music, volumes and PC stats."), el("p", "hint", "There are also separate keys for a page, a game, now playing, any app's volume, PC stats and quick actions. On a Stream Deck +, dials turn volumes up and down.")));
  const dim = on => { rest.classList.toggle("off", !on); rest.inert = !on; };
  dim(d.on);
  return [part("", sw("Use a Stream Deck with Frosty", "Needs Elgato's own app. Nothing goes online", d.on, v => { put("deck.on", v); put("deck.asked", true); dim(v); if (v) setTimeout(() => deckLive?.(), 600); })), rest];
}
if (kind === "stage") me.listen("deck", e => deckLive?.(e.payload));
