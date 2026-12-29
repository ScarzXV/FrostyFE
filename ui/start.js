"use strict";
// Runs last: loads settings, then keeps this window in step with the app.
function draw() {
  applyLook();
  VIEWS[kind].draw();
  tick();
}
/** Which graphics card is doing the drawing, for the log. */
function gpuName() {
  try {
    const g = el("canvas").getContext("webgl"), x = g.getExtension("WEBGL_debug_renderer_info");
    const n = g.getParameter(x ? x.UNMASKED_RENDERER_WEBGL : g.RENDERER);
    g.getExtension("WEBGL_lose_context")?.loseContext();
    return n;
  } catch { return "the processor (no graphics card found)"; }
}
addEventListener("contextmenu", e => e.preventDefault());
(async () => {
  const v = VIEWS[kind];
  const on = (name, set, then) => listen(name, e => { set(e.payload); if (cfg) then?.(); });
  await Promise.all([
    on("config", p => { ({ config: cfg, theme, error, wallpaper, blur: hasBlur } = p); }, draw),
    on("apps", p => { apps = p; }, () => v.apps?.()),
    on("vitals", p => { vitals = p; }, () => v.vitals?.()),
    // A game is on screen: everything still works, but nothing moves.
    on("paused", p => { paused = p; }, () => { setStill(); if (kind === "stage") musicSync(true); v.back?.(); }),
    on("wallpaper", p => { wallpaper = p; }, () => v.back?.()),
    me.listen("geom", e => { geom = e.payload; if (cfg) { v.back?.(); v.geom?.(); } }),
  ]);
  const b = await invoke("boot");
  ({ config: cfg, theme, error, wallpaper, blur: hasBlur } = b.look);
  paused = b.paused; apps = b.apps; vitals = b.vitals; user = b.user;
  geom = b.geom || geom;
  draw();
  if (kind === "bar" && b.bar_out) barShow(true);
  if (kind === "stage") note("drawing on: " + gpuName());
  if (kind === "stage") note(`ready. Windows animation effects ${matchMedia("(prefers-reduced-motion: reduce)").matches ? "off" : "on"}, Frosty motion ${theme.motion}`);
})();
