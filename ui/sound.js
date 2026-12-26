"use strict";
// Soft interface sounds. Each one is played live from a few quiet notes, so there are no
// sound files, and the volume and character can change at any time.
const SOUND = { on: true, volume: 45, style: "soft", in_games: true, hover: true, clicks: true, moves: true, tiles: true };
const soundSet = () => ({ ...SOUND, ...cfg?.sound });
/** Notes: [pitch in Hz, start in s, length in s, loudness, pitch to glide to]. */
const C4 = 261.6, D4 = 293.7, E4 = 329.6, G4 = 392, A4 = 440, C5 = 523.3, D5 = 587.3, E5 = 659.3, G5 = 784, A5 = 880, C6 = 1046.5;
const SOUNDS = {
  hover: ["hover", [[E5, 0, .07, .1]]],
  tap: ["clicks", [[G4, 0, .1, .3], [G5, 0, .05, .07]]],
  tick: ["clicks", [[A5, 0, .035, .09]]],
  on: ["clicks", [[C5, 0, .12, .24], [G5, .06, .18, .22]]],
  off: ["clicks", [[G5, 0, .1, .17], [C5, .06, .18, .22]]],
  launch: ["clicks", [[C5, 0, .16, .2], [E5, .055, .18, .19], [G5, .11, .3, .19]]],
  no: ["clicks", [[E4, 0, .12, .26], [D4, .1, .2, .26]]],
  done: ["clicks", [[C5, 0, .3, .2], [E5, .09, .3, .19], [G5, .18, .34, .18], [C6, .27, .6, .16]]],
  open: ["moves", [[C4, 0, .26, .26], [G4, .05, .32, .2]]],
  close: ["moves", [[G4, 0, .16, .17], [C4, .05, .24, .21]]],
  slide: ["moves", [[D5, 0, .2, .13, E5], [A4, .03, .24, .13]]],
  peek: ["moves", [[G4, 0, .16, .1, A4]]],
  lift: ["tiles", [[E4, 0, .15, .24, A4]]],
  drop: ["tiles", [[A4, 0, .13, .24, E4], [C4, .05, .2, .22]]],
  make: ["tiles", [[E5, 0, .15, .2], [A5, .07, .3, .17]]],
  gone: ["tiles", [[E4, 0, .16, .2, D4], [C4, .08, .28, .2]]],
  welcome: ["moves", [[C4, 0, 1.3, .22], [G4, .12, 1.3, .18], [E5, .26, 1.4, .15], [C6, .44, 1.3, .08]]],
};
/** What each note is made of: [multiple of the pitch, loudness, share of the length]. */
const STYLES = {
  soft: { wave: "sine", parts: [[1, 1, 1], [2, .13, .6]], rise: .012, tone: 2600, room: .22, pitch: 1 },
  glass: { wave: "sine", parts: [[1, .8, 1.5], [2.76, .15, .8], [5.4, .05, .4]], rise: .004, tone: 6000, room: .34, pitch: 1 },
  wood: { wave: "triangle", parts: [[1, 1, .55], [3.9, .09, .18]], rise: .003, tone: 1700, room: .1, pitch: .75 },
};
const HOVERS = [E5, G5, D5, A5];
let audio = null, hoverAt = 0;

/** The path every sound takes: a gentle tone filter, a little room, then a safety limiter. */
function soundPath(ctx) {
  const tone = ctx.createBiquadFilter(), room = ctx.createConvolver(), wet = ctx.createGain(), out = ctx.createGain(), stop = ctx.createDynamicsCompressor();
  tone.type = "lowpass"; tone.Q.value = .3;
  const n = Math.round(ctx.sampleRate * .7), echo = ctx.createBuffer(2, n, ctx.sampleRate);
  for (let c = 0; c < 2; c++) {
    const d = echo.getChannelData(c);
    for (let i = 0, soft = 0; i < n; i++) { soft += ((Math.random() * 2 - 1) - soft) * .25; d[i] = soft * (1 - i / n) ** 3.5; }
  }
  room.buffer = echo;
  stop.threshold.value = -14; stop.ratio.value = 12; stop.attack.value = .002; stop.release.value = .12;
  tone.connect(out); tone.connect(room); room.connect(wet); wet.connect(out); out.connect(stop); stop.connect(ctx.destination);
  return { ctx, tone, wet, out };
}
function schedule(p, name, set, at) {
  const st = STYLES[set.style] || STYLES.soft, v = Math.max(0, Math.min(100, set.volume)) / 100;
  p.tone.frequency.value = st.tone; p.wet.gain.value = st.room; p.out.gain.value = v * v * 1.6;
  let end = at;
  for (const [f0, t, len, loud, to] of SOUNDS[name][1]) {
    const f = name === "hover" ? HOVERS[hoverAt++ % HOVERS.length] : f0;
    for (const [mult, share, part] of st.parts) {
      const o = p.ctx.createOscillator(), g = p.ctx.createGain(), a = at + t, d = Math.max(.03, len * part);
      o.type = st.wave;
      o.frequency.setValueAtTime(f * mult * st.pitch, a);
      if (to) o.frequency.exponentialRampToValueAtTime(to * mult * st.pitch, a + d * .7);
      // Up quickly but not instantly, then a long fade: no clicks at either end.
      g.gain.setValueAtTime(0, a);
      g.gain.linearRampToValueAtTime(loud * share, a + st.rise);
      g.gain.setTargetAtTime(0, a + st.rise, d / 3.2);
      o.connect(g); g.connect(p.tone);
      o.start(a); o.stop(a + st.rise + d * 2.2);
      end = Math.max(end, a + st.rise + d * 2.2);
    }
  }
  return end;
}
const lastPlayed = {};
/** Plays a sound if its kind is switched on. `sure` is for trying sounds out in Settings. */
function sound(name, sure) {
  const set = soundSet(), now = performance.now();
  if (!cfg || !SOUNDS[name] || !(set.volume > 0)) return;
  if (!sure && (!set.on || !set[SOUNDS[name][0]] || (paused && !set.in_games))) return;
  if (now - (lastPlayed[name] ?? -1e9) < (name === "tick" ? 55 : name === "hover" ? 65 : 40)) return;
  lastPlayed[name] = now;
  try {
    audio ??= soundPath(new AudioContext({ latencyHint: "interactive" }));
    const go = () => {
      const end = schedule(audio, name, set, audio.ctx.currentTime + .004);
      // Asleep between sounds, so silence costs nothing.
      clearTimeout(audio.nap);
      audio.nap = setTimeout(() => audio.ctx.suspend(), (end - audio.ctx.currentTime + 2) * 1000);
    };
    if (audio.ctx.state === "suspended") audio.ctx.resume().then(() => { if (performance.now() - now < 400) go(); }); else go();
  } catch (e) { note("sound: " + e); }
}

// ---------- everywhere at once ----------
const TOUCH = "button, .tile-fs, .panel .row, .hit";
let hovered = null;
addEventListener("pointerover", e => {
  const t = e.target.closest?.(TOUCH);
  if (t === hovered) return;
  hovered = t;
  if (t && !t.disabled && !e.buttons) sound("hover");
});
document.documentElement.addEventListener("pointerleave", () => { hovered = null; });
addEventListener("click", e => {
  const t = e.target.closest?.(TOUCH);
  if (!t || t.disabled || t.closest("nav") || t.dataset.quiet != null) return;
  if (t.matches(".app, .tileapp, .hit")) return sound("launch");
  if (t.matches(".tile-fs")) return; // tiles make their own when they open
  const was = t.getAttribute("aria-pressed");
  if (was == null || t.closest(".choice, .dots")) return sound("tap");
  setTimeout(() => sound(t.getAttribute("aria-pressed") === "true" ? "on" : "off")); // after it has switched
}, true);
addEventListener("input", e => { if (e.target.type === "range") sound("tick"); }, true);
