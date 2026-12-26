"use strict";
// Clean up, inside Tasks: shows what will close, asks the apps to close, then reports back.
let C = null;
function cleanSheet() {
  C = { box: el("div", "clean"), rows: new Map(), asked: 0 };
  C.box.hidden = true;
  return C.box;
}
function shutClean() { C.asked++; C.box.hidden = true; }

const cleanHead = (title, text) => el("header", "", el("h2", "", title), el("p", "", text));
async function openClean() {
  const n = ++C.asked;
  C.box.hidden = false;
  C.box.replaceChildren(cleanHead("Clean up", "Looking at what's open..."));
  const { rows } = await invoke("cleanup_plan");
  if (n !== C.asked) return;
  C.rows = new Map(rows.map(r => [r.key, r]));
  const face = r => {
    if (!r.icon) return el("b", "ico", (r.name[0] || "?").toUpperCase());
    const i = el("img", "ico");
    i.src = r.icon; i.alt = "";
    return i;
  };
  const go = button("chip go", "Close these apps", () => runClean(), "Close");
  const count = () => {
    const k = rows.filter(r => r.on).length;
    go.textContent = k ? `Close ${k} ${k === 1 ? "app" : "apps"}` : "Nothing ticked";
    go.disabled = !k;
  };
  const pick = r => {
    const b = button("row", r.name, () => { r.on = !r.on; b.setAttribute("aria-pressed", r.on); count(); },
      face(r), el("span", "", r.name), r.count > 1 && el("small", "", r.count + " windows"), el("i", "tick", svg("check")));
    b.setAttribute("aria-pressed", !!r.on);
    return b;
  };
  const by = f => rows.filter(f).sort((a, b) => a.name.localeCompare(b.name));
  const open = by(r => r.verdict !== "keep" && !r.background), back = by(r => r.verdict !== "keep" && r.background), keep = by(r => r.verdict === "keep");
  const part = (name, text, kids) => kids.length ? [el("h3", "", name), text && el("p", "hint", text), ...kids] : [];
  count();
  C.box.replaceChildren(
    cleanHead("Clean up", "Ticked apps get asked to close. If one has unsaved work, it can still ask you first."),
    el("div", "pick",
      ...(open.length ? part("Open now", "", open.map(pick)) : [el("p", "say", "No apps to close right now.")]),
      ...part("In the background", "Off unless you tick them. These are ended right away, without asking.", back.map(pick)),
      ...part("Always stays open", "", keep.length ? [el("div", "keeps", ...keep.map(r => el("span", "keep", face(r), r.name)))] : [])),
    el("div", "foot", button("chip", "Cancel", shutClean, "Cancel"), go));
}
async function runClean() {
  const n = ++C.asked, all = [...C.rows.values()].filter(r => r.verdict !== "keep"), before = vitals?.ram_used;
  C.box.replaceChildren(cleanHead("Closing...", "Giving each app a moment to finish up."), el("div", "busy", svg("broom")));
  const r = await invoke("cleanup_run", { on: all.filter(x => x.on).map(x => x.key), off: all.filter(x => !x.on).map(x => x.key) });
  await new Promise(f => setTimeout(f, 1700)); // so the memory number has caught up
  if (n !== C.asked) return;
  const name = k => C.rows.get(k)?.name || k.split("\\").pop();
  const freed = before && vitals ? before - vitals.ram_used : 0;
  if (r.closed) sound("done");
  const kids = [cleanHead(r.closed ? `Closed ${r.closed} ${r.closed === 1 ? "app" : "apps"}` : "Nothing closed yet",
    freed > 5e7 ? `${bytes(freed)} of memory freed.` : r.still.length || r.hidden.length ? "" : "All done.")];
  const list = el("div", "pick");
  if (r.still.length) list.append(el("h3", "", "Still open"), el("p", "hint", "These may be asking you to save. Click one to see it."),
    ...r.still.map(s => row_(name(s.key), () => { invoke("focus_window", { hwnd: s.hwnd }); leave(); })));
  if (r.hidden.length) {
    const end = button("chip", "End them", async () => { end.disabled = true; end.textContent = "Ended"; await invoke("cleanup_end", { keys: r.hidden }); }, "End them");
    list.append(el("h3", "", "Still running in the background"), el("p", "hint", r.hidden.map(name).join(", ") + ". They may be finishing up, so give them a minute before ending them."), end);
  }
  C.box.replaceChildren(...kids, list, el("div", "foot one", button("chip go", "Done", shutClean, "Done")));
}
const row_ = (text, fn) => button("row", text, fn, svg("bar"), el("span", "", text));
