"use strict";
// The Settings page, and the short intro shown the first time Frosty starts.
const HEAR = [["hover", "Hover"], ["tap", "Click"], ["open", "Open"], ["slide", "Slide"], ["drop", "Drop"], ["done", "Finished"]];
/** Each tab: [id, icon, name, line under the title, what goes in it]. `soon` marks a placeholder. */
const soon = (...list) => () => [el("div", "soon", svg("frost"), el("strong", "", "Coming soon"), el("p", "", "This is where you'll find:"), el("div", "tags", ...list.map(t => el("span", "", t))))];
const TABS = [
  ["general", "gear", "General", "How Frosty starts and behaves", () => [
    button("row", "Show the intro again", () => showIntro(), svg("play"), el("span", "", "Show the intro again"), el("small", "", "The few gestures Frosty uses")),
    ...soon("Start with Windows", "Clock format", "Windows key", "Search folders")(),
  ]],
  ["look", "brush", "Look", "Colors, glass and motion", soon("Themes", "Accent color", "Glass and corners", "Animation speed", "Fonts")],
  ["bars", "bar", "Bar and dock", "What's on them and how they hide", soon("Icon size and growth", "What's on the bar", "Screen edges", "Auto-hide")],
  ["desk", "apps", "Desktop", "Your tiles and folders", soon("Tile size", "Names", "One-click opening", "Tidy up")],
  ["wall", "image", "Wallpaper", "What's behind everything", soon("Live wallpapers", "Clicks and mouse effects", "Frosty's own backgrounds")],
  ["sound", "vol", "Sounds", "Soft, calm and all yours", soundTab],
  ["update", "update", "Updates", "Keeping Frosty fresh", soon("Look for updates", "What's new", "Beta versions")],
  ["more", "pen", "Advanced", "The files behind it all", () => [
    button("row", "Layout file", () => { leave(); act("edit_layout"); }, svg("grid"), el("span", "", "Layout file"), el("small", "", "What goes where")),
    button("row", "Theme file", () => { leave(); act("edit_theme"); }, svg("brush"), el("span", "", "Theme file"), el("small", "", "Every color and size")),
    ...soon("Logs", "Reset settings", "Share a theme")(),
  ]],
];
let prefs = null;
function settingsPage() {
  prefs = { tab: "general", tabs: el("aside", "stabs"), title: el("h2"), sub: el("p", "sub2"), body: el("div", "scroll") };
  prefs.tabs.setAttribute("role", "tablist");
  for (const [id, icon, name] of TABS) {
    const b = button("place", name, () => settingsTab(id), svg(icon), el("span", "", name));
    b.setAttribute("role", "tab"); b.dataset.tab = id;
    prefs.tabs.append(b);
  }
  return el("section", "page settings", el("div", "sheet glass", prefs.tabs, el("div", "sbody", el("header", "", prefs.title, prefs.sub), prefs.body)));
}
function settingsTab(id = prefs.tab) {
  const [, , name, sub, make] = TABS.find(t => t[0] === id);
  prefs.tab = id;
  for (const b of prefs.tabs.children) b.setAttribute("aria-selected", b.dataset.tab === id);
  prefs.title.textContent = name; prefs.sub.textContent = sub;
  const kids = make().filter(Boolean);
  kids.forEach((k, i) => k.style.setProperty("--i", i));
  prefs.body.replaceChildren(...kids);
  prefs.body.scrollTop = 0;
}
function soundTab() {
  const s = soundSet(), set = (name, v, keep = true) => { cfg.sound = { ...soundSet(), [name]: v }; return invoke("set_option", { name: "sound." + name, value: v, keep }); };
  const vol = label(el("input"), "Sound volume"), out = el("output"), send = eased((v, keep) => set("volume", v, !!keep));
  vol.type = "range"; vol.min = 0; vol.max = 100; vol.value = s.volume;
  const paint = () => { out.textContent = vol.value; vol.style.setProperty("--v", vol.value / 100); };
  vol.oninput = () => { paint(); send(+vol.value, false); };
  vol.onchange = () => { send(+vol.value, true); sound("tap", true); };
  paint();
  const rest = el("div", "fold",
    el("div", "vol", svg("vol"), vol, out),
    el("h3", "", "Character"),
    choice([["soft", "Soft"], ["glass", "Glass"], ["wood", "Wood"]], s.style, v => { set("style", v); sound("open", true); }),
    el("h3", "", "Play for"),
    flip("tap", "Hovering over things", s.hover, v => set("hover", v)),
    flip("check", "Clicks, switches and sliders", s.clicks, v => set("clicks", v)),
    flip("move", "Menus and pages opening", s.moves, v => set("moves", v)),
    flip("apps", "Desktop tiles", s.tiles, v => set("tiles", v)),
    flip("play", "While a game is running", s.in_games, v => set("in_games", v)),
    el("h3", "", "Have a listen"),
    el("div", "tags", ...HEAR.map(([n, t]) => { const b = button("chip", "Play " + t, () => sound(n, true), t); b.dataset.quiet = ""; return b; })));
  const dim = on => { rest.classList.toggle("off", !on); rest.inert = !on; };
  dim(s.on);
  return [flip("note", "Interface sounds", s.on, v => { set("on", v); dim(v); }), rest];
}

// ---------- the intro ----------
const scene = (cls, ...kids) => el("div", "mini " + cls, el("i", "mtop"), el("i", "mdock", el("b"), el("b"), el("b"), el("b")), ...kids, el("i", "mcur"));
const STEPS = [
  ["Welcome to Frosty", "Your desktop, but calmer. Four quick things and you're ready.", () => el("div", "mini hello", svg("frost"))],
  ["The dock is at the bottom", "Push the mouse to the very bottom of the screen. Your apps float up, and leave again when you move away.", () => scene("low")],
  ["The bar is at the top", "Rest the mouse at the very top for the clock, music, Wi-Fi and how hard your PC is working.", () => scene("high")],
  ["Tap the Windows key", "It opens Start. Just start typing to search your apps, files and settings.", () => scene("key", el("i", "mstart"), el("i", "mkey", svg("frost")))],
  ["Right-click the desktop", "Make folders with your own colors and pictures, then drag them anywhere. Right-click a tile to change it.", () => scene("desk", el("i", "mtile"), el("i", "mtile two"), el("i", "mmenu"))],
  ["The snowflake has the rest", "Settings, updates and closing Frosty are all in there, at the left end of the top bar. If anything ever gets stuck, press Ctrl+Alt+Shift+F to get your normal desktop back.", () => scene("flake", el("i", "mflake", svg("frost")), el("i", "mmenu"))],
];
let introAt = 0;
function introSheet() {
  const box = el("div", "intro sheet glass");
  box.setAttribute("role", "dialog"); label(box, "Welcome to Frosty");
  return box;
}
function showIntro() {
  introAt = 0;
  stage.page = "welcome";
  invoke("stage_page", { page: "welcome" });
  document.documentElement.classList.add("intro-on");
  introStep(0);
  sound("welcome");
  if (!cfg.welcomed) { cfg.welcomed = true; invoke("set_option", { name: "welcomed", value: true, keep: true }); }
}
function introStep(by) {
  introAt = Math.max(0, Math.min(STEPS.length - 1, introAt + by));
  const [title, text, art] = STEPS[introAt], last = introAt === STEPS.length - 1;
  if (by) sound("slide");
  const next = button("chip go", last ? "Finish" : "Next", () => (last ? leave() : introStep(1)), last ? "Start using Frosty" : introAt ? "Next" : "Show me");
  next.dataset.quiet = "";
  const back = introAt ? button("chip", "Back", () => introStep(-1), "Back") : button("chip", "Skip", leave, "Skip");
  back.dataset.quiet = "";
  const dots = el("div", "steps", ...STEPS.map((_, i) => el("i", i === introAt ? "on" : "")));
  label(dots, `Step ${introAt + 1} of ${STEPS.length}`).setAttribute("role", "img");
  S.intro.replaceChildren(art(), el("h2", "", title), el("p", "", text), dots, el("div", "foot", back, next));
}
