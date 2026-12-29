"use strict";
// The launcher's own music: your files, one mix for everything or one per shelf. It fades out for
// games and whenever something else on the PC is playing.
const MU = { now: null, lists: new Map(), kept: new Map(), timer: 0 };
const musicLoud = () => (Math.max(0, Math.min(100, cfg.games?.music_volume ?? 35)) / 100) ** 1.6;
/** What should be playing: the file or folder, and whose it is. Null for silence. */
function musicWanted() {
  if (!P || !G.data || !cfg || !stage.open || cfg.games?.music === false || paused || vitals?.media?.playing || !P.start.hidden) return null;
  const inside = stage.page === "games", trying = stage.page === "settings" && prefs?.tab === "games";
  if (!inside && !trying) return null;
  const s = !inside ? null : G.view === "slices" ? shelfList()[G.at] : G.data.shelves.find(s => s.id === G.shelf), at = s?.music || G.data.music;
  return at && at !== "off" && musicLoud() > 0 ? { at, shelf: s?.music ? s.id : "" } : null;
}
function fadeTo(a, to, ms, then) {
  clearInterval(a.fading);
  const from = a.volume, t0 = performance.now();
  a.fading = setInterval(() => {
    const t = Math.min(1, (performance.now() - t0) / ms);
    a.volume = Math.max(0, Math.min(1, from + (to - from) * t));
    if (t === 1) { clearInterval(a.fading); then?.(); }
  }, 40);
}
/** Call whenever something changes; it works out the rest. */
function musicSync(soon) {
  if (kind !== "stage" || !P) return;
  clearTimeout(MU.timer);
  // Give fast scrolling through the shelves a moment to settle.
  MU.timer = setTimeout(musicNow, soon ? 0 : 450);
}
async function musicNow() {
  const w = musicWanted();
  if (MU.now && w?.at !== MU.now.at) {
    const old = MU.now;
    MU.now = null;
    fadeTo(old.a, 0, w ? 900 : 600, () => old.a.pause());
  }
  if (!w) return;
  if (MU.now) return void fadeTo(MU.now.a, musicLoud(), 250);
  const me = MU.now = { at: w.at, a: new Audio() };
  let list = MU.lists.get(w.at);
  if (!list) {
    list = await invoke("music_list", { shelf: w.shelf }).catch(() => []);
    for (let i = list.length - 1; i > 0; i--) { const j = Math.floor(Math.random() * (i + 1)); [list[i], list[j]] = [list[j], list[i]]; }
    MU.lists.set(w.at, list);
  }
  if (MU.now !== me) return;
  if (!list.length) return note("music: nothing to play");
  const was = MU.kept.get(w.at);
  if (was) { me.a = was; } else {
    let n = 0, bad = 0;
    const a = me.a;
    const play = () => { a.src = artUrl("music/" + list[n % list.length].id); if (MU.now?.a === a) a.play().catch(() => {}); };
    a.onended = () => { bad = 0; n++; play(); };
    a.onerror = () => { note("music: could not play " + list[n % list.length].name); if (++bad < Math.min(list.length, 8)) { n++; play(); } };
    a.src = artUrl("music/" + list[0].id);
    MU.kept.set(w.at, a);
    if (MU.kept.size > 5) { const old = MU.kept.keys().next().value; if (old !== w.at) { MU.kept.get(old).pause(); MU.kept.delete(old); } }
  }
  me.a.volume = me.a.paused ? 0 : me.a.volume;
  me.a.play().then(() => { if (MU.now === me) fadeTo(me.a, musicLoud(), 1400); else me.a.pause(); }).catch(() => {});
}
const musicName = at => at === "off" ? "None" : at ? at.split("\\").filter(Boolean).pop().replace(/\.[^.\\]+$/, "") : "";
/** Music for one shelf. */
function musicMenu(s) {
  const pick = async what => { const p = await invoke("choose_path", { what }); if (p) set(p); };
  const set = async v => { MU.lists.delete(v); if (await setShelf(s, "music", v)) { sound("done"); gSheet(null); } };
  gSheet([el("h2", "", "Music for " + s.name), s.music && s.music !== "off" && el("p", "gabout", "Now: " + musicName(s.music)),
    gRow("music", "Choose a song", () => pick("song")), gRow("folder", "Choose a folder of songs", () => pick("folder"), "Shuffled"),
    s.music && gRow("undo", "Same as the launcher", () => set("")), s.music !== "off" && gRow("mute", "Silence", () => set("off"))]);
}
