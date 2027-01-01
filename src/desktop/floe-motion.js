"use strict";
/* floe motion. No dependencies. One clock, interruptible springs.
   settle/float: one damped spring. Accepts release velocity.
   glide: two springs in series with equal stiffness. A critically damped lead moves the target and a
   follower at 0.75 damping ratio chases it. Starts at rest, quick in the middle, lands at rest. Overshoot stays
   under 0.05%, which is under 0.1 px on the sidebar. Can be retargeted at any moment. */
const floeMotion = (() => {
  const TOKENS = {
    step:      { kind: "glide",  k: 230, z: 0.75 },
    sidebarIn: { kind: "glide",  k: 800, z: 0.75 },
    sidebarOut:{ kind: "glide",  k: 1300, z: 0.75 },
    pane:      { kind: "glide",  k: 550, z: 0.75 },
    glass:     { kind: "glide",  k: 480, z: 0.75 },
    ink:       { kind: "glide",  k: 390, z: 0.75 },
    palette:   { kind: "glide",  k: 3700, z: 0.75 },
    menu:      { kind: "glide",  k: 1750, z: 0.75 },
    unfold:    { kind: "glide",  k: 900, z: 0.75 },
    fold:      { kind: "glide",  k: 1700, z: 0.75 },
    shift:     { kind: "glide",  k: 300, z: 0.75 },
    wash:      { kind: "glide",  k: 60, z: 0.75 },
    write:     { kind: "glide",  k: 26, z: 0.75 },
    dive:      { kind: "glide",  k: 4.4, z: 0.75 },
    arrive:    { kind: "glide",  k: 90, z: 0.75 },
    brush:     { kind: "glide",  k: 70, z: 0.75 },
    press:     { kind: "settle", k: 2400, z: 1 },
    release:   { kind: "settle", k: 900,  z: 1 },
    snap:      { kind: "settle", k: 520,  z: 1 },
    bloom:     { kind: "settle", k: 620,  z: 0.7 },  // 4.6% over, for glass without words on it
    stretch:   { kind: "settle", k: 520,  z: 0.78 }, // 2% over
  };
  for (const t of Object.values(TOKENS)) { t.m = 1; t.c = 2 * t.z * Math.sqrt(t.k * t.m); t.lead = 2 * Math.sqrt(t.k * t.m); }
  const H = 1 / 1000;                                 // fixed physics step; coarser steps visibly over-damp the stiff springs
  const live = new Set(); let raf = 0, last = 0, rate = 1;
  function advance(s) {
    const { k, c, m, kind, lead } = s.t;
    if (kind === "glide") {
      s.gv += ((-k * (s.g - s.to) - lead * s.gv) / m) * H; s.g += s.gv * H;
      s.v += ((-k * (s.x - s.g) - c * s.v) / m) * H;    s.x += s.v * H;
    } else { s.v += ((-k * (s.x - s.to) - c * s.v) / m) * H; s.x += s.v * H; }
  }
  const resting = s => Math.abs(s.x - s.to) < s.rest && Math.abs(s.v) < s.restV &&
    (s.t.kind !== "glide" || (Math.abs(s.g - s.to) < s.rest && Math.abs(s.gv) < s.restV));
  function tick(now) {
    const dt = Math.min(1 / 30, Math.max(0, (now - last) / 1000)) * rate; last = now;
    for (const s of [...live]) {
      s.acc += dt; while (s.acc >= H) { advance(s); s.acc -= H; }
      if (resting(s)) { s.x = s.g = s.to; s.v = s.gv = 0; live.delete(s); s.draw(s.x); s.done?.(true); s.done = null; }
      else s.draw(s.x);
    }
    raf = live.size ? requestAnimationFrame(tick) : 0;
  }
  const reduced = () => typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  /* unit "px": rest 0.25 px and 4 px/s. unit "ratio" (opacity, scale, 0..1): 0.002 and 0.02/s. */
  function spring(x, draw, unit = "px") {
    const s = { x, v: 0, g: x, gv: 0, to: x, acc: 0, draw, t: TOKENS.snap, done: null,
                rest: unit === "px" ? 0.25 : 0.002, restV: unit === "px" ? 4 : 0.02 };
    return {
      get value() { return s.x; }, get velocity() { return s.v; }, get target() { return s.to; },
      set(x) { live.delete(s); s.x = s.g = s.to = x; s.v = s.gv = 0; s.done?.(false); s.done = null; draw(x); },   // 1:1 tracking
      to(to, token = "snap", velocity) {                                                                       // retarget from the live value
        s.done?.(false); s.done = null; s.t = TOKENS[token];
        if (velocity !== undefined) s.v = velocity;
        s.to = to;
        if (s.t.kind === "glide" && !live.has(s)) { s.g = s.x; s.gv = 0; }
        if (reduced()) { this.set(to); return Promise.resolve(true); }
        live.add(s); if (!raf) { last = performance.now(); raf = requestAnimationFrame(tick); }
        return new Promise(r => { s.done = r; });                                                              // false when interrupted
      },
    };
  }
  const project = (v, d = 0.99) => (v / 1000) * d / (1 - d);                                                   // px travelled after release
  const rubber = (over, size, c = 0.55) => (over * size * c) / (size + c * Math.abs(over));
  function sample(name, travel = 1) {                                                                          // for tables, tests and CSS linear()
    const s = { x: 0, v: 0, g: 0, gv: 0, to: travel, t: TOKENS[name] }, out = [0];
    for (let i = 0; i < 2400; i++) { advance(s); out.push(s.x / travel); }
    return out;
  }
  return { TOKENS, H, set rate(r) { rate = r; }, get resting() { return !live.size; }, spring, project, rubber, sample };
})();
if (typeof module !== "undefined") module.exports = floeMotion;
