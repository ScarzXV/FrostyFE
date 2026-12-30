"use strict";
// The choices for one key, inside Elgato's app.
let ws, id, action, s = {}, lists = null;
const box = document.getElementById("box"), say = document.getElementById("say");
const send = m => ws.send(JSON.stringify(m));
function save(patch) { s = { ...s, ...patch }; send({ event: "setSettings", context: id, payload: s }); draw(); }
function pick(name, options, now, set) {
  const l = document.createElement("label"), t = document.createElement("span"), e = document.createElement("select");
  t.textContent = name;
  for (const [v, text] of options) e.append(new Option(text, v, false, v === now));
  if (!options.some(o => o[0] === now)) e.prepend(new Option(s.name || "Choose", now, false, true));
  e.onchange = () => set(e.value, e.selectedOptions[0].textContent);
  l.append(t, e);
  box.append(l);
}
const DRAW = {
  open: () => pick("Opens", [["games", "Games"], ["start", "Apps"], ["search", "Search"], ["files", "Files"], ["tasks", "Tasks"], ["mixer", "Mixer"], ["settings", "Settings"]], s.page || "games", page => save({ page })),
  do: () => pick("Does", [["cleanup", "Clean up"], ["surprise", "Surprise me"], ["output", "Next sound output"], ["lock", "Lock the PC"], ["sleep", "Sleep"]], s.what || "cleanup", what => save({ what })),
  stat: () => pick("Shows", [["cpu", "CPU"], ["gpu", "Graphics"], ["ram", "Memory"], ["net", "Download speed"]], s.what || "cpu", what => save({ what })),
  media: () => pick("Shows", [["now", "Now playing"], ["toggle", "Play and pause"], ["prev", "Previous"], ["next", "Next"]], s.what || "now", what => save({ what })),
  game() {
    pick("Game", [["recent", "Recently played"], ["fav", "Favorites"], ["id", "One game"]], s.pick || "recent", p => save({ pick: p }));
    if (s.pick === "id") {
      const all = [...(lists?.recent || []), ...(lists?.favs || [])].filter((g, i, l) => l.findIndex(x => x.id === g.id) === i);
      pick("Which", all.map(g => [g.id, g.name]), s.id || "", (g, name) => save({ id: g, name }));
      say.textContent = "Games you've played or marked as a favorite in Frosty are in this list.";
    } else pick("Which", Array.from({ length: 10 }, (_, i) => [String(i), i ? "Number " + (i + 1) : "The latest"]), String(s.n || 0), n => save({ n: +n }));
  },
  volume() {
    const apps = (lists?.apps || []).map(a => [a.key, a.name]);
    pick("Sound", [["master", "Everything"], ["mic", "Microphone"], ["playing:0", "Whatever's playing"], ["playing:1", "The second app playing"], ["playing:2", "The third app playing"], ...apps], s.key || "master", (key, name) => save({ key, name }));
    pick("Press", [["mute", "Mute"], ["up", "Louder"], ["down", "Quieter"], ["eq", "Its EQ on and off"], ["mixer", "Open the mixer"]], s.press || "mute", press => save({ press }));
    pick("Step", [["1", "1%"], ["2", "2%"], ["5", "5%"], ["10", "10%"]], String(s.step || 5), step => save({ step: +step }));
    say.textContent = "On a dial, turn for volume, press to mute, tap the screen for the mixer.";
  },
  smart() { say.textContent = "This key fills itself in. Put one on every key and Frosty lays them out for your Stream Deck: pages on top, your latest games in the middle, music and volume at the bottom."; },
};
function draw() {
  box.replaceChildren(); say.textContent = "";
  DRAW[action]?.();
  if (lists && !lists.linked) say.textContent = "Frosty isn't linked right now. Open it and turn on Stream Deck in its settings.";
}
window.connectElgatoStreamDeckSocket = (port, uuid, event, info, actionInfo) => {
  const a = JSON.parse(actionInfo);
  id = uuid; action = a.action.split(".").pop(); s = a.payload.settings || {};
  ws = new WebSocket("ws://127.0.0.1:" + port);
  ws.onopen = () => { send({ event, uuid }); send({ event: "sendToPlugin", action: a.action, context: id, payload: { ask: "lists" } }); draw(); };
  ws.onmessage = e => {
    const m = JSON.parse(e.data);
    if (m.event === "sendToPropertyInspector") { lists = m.payload; if (lists.accent) document.documentElement.style.setProperty("--accent", lists.accent); draw(); }
    if (m.event === "didReceiveSettings") { s = m.payload.settings || {}; draw(); }
  };
};
