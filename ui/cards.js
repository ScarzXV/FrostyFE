"use strict";
// The launcher's cards: how they stand, lean, shine, fan in and open up. Settings shows a small
// row of the same cards, so everything here works for both.
const LOOK = { slant: 9, width: 100, name: 100, gap: 14, round: 30, grow: 12, drift: true, tilt: true };
const cardLook = () => ({ ...LOOK, ...cfg?.games });
const pace = () => 1 / Math.max(theme.motion, .05);
const DEG = Math.PI / 180;

/** Fills a card for a shelf. True when something changed. */
function cardFace(e, s) {
  const art = shelfArt(s), photo = !!art.machine && !art.own, sig = JSON.stringify([s.name, s.color, art]);
  if (e.sig === sig) return false;
  e.sig = sig; e.fit = "";
  e.style.setProperty("--c", s.color);
  e.classList.toggle("photo", photo);
  e.replaceChildren(el("span", "cbody",
    el("span", "sart", (art.own || art.hero) && pic(art.own || art.hero, "wide"), photo && pic(art.machine, "machine"), !art.own && !art.hero && !art.machine && s.kind === "add" && svg("plus")),
    el("span", "sname", el("b", "", s.name)), el("span", "sshine")));
  e.querySelectorAll("img").forEach(i => { i.loading = "eager"; });
  return true;
}
let ruler = null;
/** The biggest a name can be and still stand inside its card on one line. */
function nameSize(text, long, wide, font) {
  ruler ??= el("canvas").getContext("2d");
  ruler.font = `600 100px ${font}`;
  return Math.max(9, Math.min(wide * .31, long / (ruler.measureText(text).width / 100 + .3)));
}
/** Puts every card in its place. The one at `at` stands in the middle and is a little bigger. */
function layCards(r, cards, at, drag = 0) {
  const c = cardLook(), mini = r.classList.contains("mini"), W = r.clientWidth || innerWidth, H = r.clientHeight || innerHeight, grow = 1 + c.grow / 100;
  const h = Math.round(Math.min(H, (H + (mini ? 0 : .075 * innerHeight)) / grow)), size = mini ? h * .36 : Math.max(150, Math.min(290, W * (W > H ? .118 : .2)));
  const w = Math.round(size * c.width / 100), small = mini ? size / 250 : 1, gap = c.gap * small, step = w + gap, round = Math.min(c.round * small, w / 2.2), pw = Math.min(w, h * .42);
  r.lay = { w, h, W, H, step, grow, slant: c.slant, round };
  for (const [k, v] of [["w", w + "px"], ["h", h + "px"], ["pw", pw.toFixed(1) + "px"], ["sl", c.slant + "deg"], ["round", round.toFixed(1) + "px"], ["out", Math.ceil(h * Math.tan(c.slant * DEG) / 2 + 26 * small + 4) + "px"]]) if (r.style.getPropertyValue("--" + k) !== v) r.style.setProperty("--" + k, v);
  cards.forEach((e, i) => {
    if (!e) return;
    const d = i - at + drag / step, near = Math.max(0, 1 - Math.abs(d)), side = Math.max(-1, Math.min(1, d));
    // The chosen one is bigger, so its neighbors make room.
    e.style.transform = `translate3d(${(d * step + side * w * (grow - 1) * .75 - w / 2).toFixed(1)}px, ${(-h / 2).toFixed(1)}px, 0) skewX(${-c.slant}deg) scale(${(1 + (grow - 1) * near).toFixed(4)})`;
    e.style.setProperty("--lean", c.drift ? (d * -13 * small).toFixed(1) + "px" : "0px");
    e.style.opacity = Math.abs(d) * step > W / 2 + w * 1.5 ? 0 : 1;
    e.style.zIndex = i === at ? 2 : 1;
    e.classList.toggle("sel", i === at);
    e.setAttribute("aria-current", i === at);
    const text = $(".sname b", e), photo = e.classList.contains("photo"), fit = [w, h, c.name, theme.font, text?.textContent, photo].join();
    if (text && e.fit !== fit) { e.fit = fit; text.style.fontSize = (nameSize(text.textContent, photo ? h - pw * 1.2 : h * .84, w, theme.font) * c.name / 100).toFixed(1) + "px"; }
  });
}

// ---------- leaning and shining ----------
/** Tips a card toward a point: -1 to 1 across and down it. */
function tipCard(e, x, y) {
  x = Math.max(-1, Math.min(1, x)); y = Math.max(-1, Math.min(1, y));
  for (const [k, v] of [["rx", (-y * 6).toFixed(2) + "deg"], ["ry", (x * 13).toFixed(2) + "deg"], ["sx", (x * 50).toFixed(1) + "%"], ["sy", (y * 50).toFixed(1) + "%"]]) e.style.setProperty("--" + k, v);
  e.classList.add("lit");
}
function restCard(e) {
  if (!e) return;
  e.classList.remove("lit");
  e.style.setProperty("--rx", "0deg"); e.style.setProperty("--ry", "0deg");
}
/** Cards under the mouse lean toward it. */
function tipCards(r) {
  let on = null, at = null, busy = false;
  const off = () => { restCard(on); on = null; };
  r.addEventListener("pointermove", m => {
    at = m;
    if (busy) return;
    busy = true;
    requestAnimationFrame(() => {
      busy = false;
      const e = at?.target.closest?.(".slice");
      if (e !== on) off();
      if (!e || !r.lay || calm.matches || !cardLook().tilt || r.classList.contains("held")) return off();
      const b = e.getBoundingClientRect(), y = at.clientY - (b.top + b.bottom) / 2, x = at.clientX - (b.left + b.right) / 2 + y * Math.tan(r.lay.slant * DEG);
      on = e;
      tipCard(e, x / (r.lay.w / 2), y / (r.lay.h / 2));
    });
  });
  r.addEventListener("pointerleave", () => { at = null; off(); });
}
let stickRest = 0;
/** The right stick leans the chosen card. */
function tipStick(x, y) {
  const e = $(".slice.sel", P.rail);
  if (!e || calm.matches || !cardLook().tilt) return;
  tipCard(e, x / 16, y / 16);
  clearTimeout(stickRest);
  stickRest = setTimeout(() => restCard(e), 110);
}

// ---------- fanning in ----------
/** Deals the cards out from the middle, one after another. */
function fanCards(r) {
  if (calm.matches || !r.lay) return;
  const { step, W } = r.lay, k = pace(), at = +($(".slice.sel", r)?.dataset.i || 0), go = [];
  for (const e of r.children) {
    const d = +e.dataset.i - at, far = Math.abs(d), body = $(".cbody", e);
    if (!body || far * step > W / 2 + step) continue;
    body.getAnimations().forEach(a => a.id === "fan" && a.cancel());
    const a = body.animate([{ transform: `translate3d(${(-d * step * .92).toFixed(0)}px, ${26 + far * 7}px, 0) rotate(${Math.max(-16, Math.min(16, d * 3.5))}deg) scale(.84)`, opacity: 0 }, { opacity: 1, offset: .4 }, { transform: "none" }],
      { id: "fan", duration: (640 + far * 26) * k, delay: (50 + far * 62) * k, easing: "cubic-bezier(.2, 1.02, .3, 1)", fill: "backwards" });
    a.pause();
    go.push(a);
  }
  // The window may still be on its way up, and it would be a shame to miss it.
  let tries = 0;
  (function start() {
    if (kind !== "stage" || document.documentElement.classList.contains("in") || ++tries > 60) return go.forEach(a => a.play());
    setTimeout(start, 16);
  })();
}

// ---------- opening up ----------
/** The chosen card grows until it fills the screen, or shrinks back into its place. Every part
 *  only slides or scales, so the graphics card can do all of it. */
function bloom(back) {
  $(".gbloom", P.slices.parentNode)?.remove();
  const e = $(".slice.sel", P.rail), l = P.rail.lay;
  if (!e || !l || calm.matches) return false;
  const W = P.rail.parentNode.clientWidth, H = P.rail.parentNode.clientHeight, t = Math.tan(l.slant * DEG), cw = l.w * l.grow, ch = l.h * l.grow;
  const cy = P.rail.offsetTop + l.H / 2 - H / 2, ox = t * cy, BW = W + 2 * H * t + 80, BH = H + 80;
  // One window slides away toward each corner, and together they are the card. What's inside
  // slides the other way by just as much, so the picture itself stays put.
  const corners = [[-1, -1], [1, 1], [1, -1], [-1, 1]].map(([x, y]) => [ox + x * (cw - BW) / 2, cy + y * (ch - BH) / 2]);
  const img = $(".sart .wide", e), nw = img?.naturalWidth, nh = img?.naturalHeight, out = parseFloat(P.rail.style.getPropertyValue("--out"));
  // Big enough to reach past every edge the whole way, and never cropped before it's shown.
  const k2 = nw ? Math.max(BW / nw, BH / nh) : 0, aw = nw ? nw * k2 : BW, ah = nw ? nh * k2 : BH;
  const s0 = nw ? Math.max((l.w + 2 * out) / nw, l.h / nh) * l.grow / k2 : 1;
  const px = n => n.toFixed(2) + "px", box = c => { const b = el("i", c); b.style.cssText = `width:${px(BW)};height:${px(BH)};margin:${px(-BH / 2)} 0 0 ${px(-BW / 2)}`; return b; };
  const boxes = corners.map((_, i) => box("bx" + (i === 3 ? " bz" : ""))), C = box("bc"), art = el("i", "bart"), name = $(".sname b", e).cloneNode(true), top = el("div", "gbloom" + (e.classList.contains("photo") ? " photo" : ""), boxes[0], name);
  top.style.setProperty("--c", e.shelf.color);
  art.style.cssText = `width:${aw}px;height:${ah}px;margin:${-ah / 2}px 0 0 ${-aw / 2}px`;
  if (nw) { const i = el("img"); i.src = img.src; i.alt = ""; art.append(i); }
  C.append(art);
  boxes.forEach((b, i) => { b.style.borderRadius = l.round * l.grow + "px"; b.append(boxes[i + 1] || C); });
  P.slices.parentNode.append(top);
  const k = pace(), how = { duration: (back ? 430 : 560) * k, easing: back ? "cubic-bezier(.7, 0, .5, 1)" : "cubic-bezier(.5, .02, .16, 1)", fill: "both", direction: back ? "reverse" : "normal" };
  const sk = `skewX(${-l.slant}deg)`, un = `skewX(${l.slant}deg)`;
  let was = [0, 0];
  boxes.forEach((b, i) => {
    const [x, y] = corners[i], first = i ? "" : sk + " ";
    b.animate([{ transform: `${first}translate(${px(x - was[0])}, ${px(y - was[1])})` }, { transform: `${first}translate(0px, 0px)` }], how);
    was = corners[i];
  });
  C.animate([{ transform: `translate(${px(-was[0])}, ${px(-was[1])}) ${un}` }, { transform: `translate(0px, 0px) ${un}` }], how);
  art.animate([{ transform: `translate(0px, ${px(cy)}) scale(${s0.toFixed(4)})` }, { transform: "translate(0px, 0px) scale(1)" }], how);
  name.animate([{ transform: `translate(-50%, -50%) translate(0px, ${px(cy)}) ${sk} scale(${l.grow}) rotate(180deg)`, opacity: 1 }, { opacity: 0, offset: .5 }, { transform: `translate(-50%, -50%) ${sk} scale(${l.grow * 1.7}) rotate(180deg)`, opacity: 0 }], how);
  const fade = back ? top.animate([{ opacity: 0 }, { opacity: 1, offset: .3 }, { opacity: 1 }], { ...how, direction: "normal", easing: "linear" })
    : top.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 330 * k, delay: 380 * k, easing: "ease", fill: "both" });
  fade.onfinish = () => top.remove();
  setTimeout(() => top.remove(), 1000 * k); // whatever happens, it never stays in the way
  return true;
}
