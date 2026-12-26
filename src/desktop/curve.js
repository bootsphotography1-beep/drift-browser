"use strict";
/* The sidebar's one movement: cubic-bezier(.65, 0, .35, 1). Slow in, quick through the middle, slow out.
   A new target adds a second curve on top of what is left of the first, so changing your mind half way never jerks:
   position and speed both carry on. Same shape as the springs in floe-motion.js: value, target, set, to. */
const floeCurve = (() => {
  const X1 = 0.65, X2 = 0.35; // y1 is 0 and y2 is 1
  const at = (a, b, t) => ((1 - 3 * b + 3 * a) * t + (3 * b - 6 * a)) * t * t + 3 * a * t;
  const ease = (x) => {
    if (x <= 0) return 0; if (x >= 1) return 1;
    let lo = 0, hi = 1, t = x;
    for (let i = 0; i < 24; i++) { const d = at(X1, X2, t) - x; if (Math.abs(d) < 1e-6) break; d > 0 ? (hi = t) : (lo = t); t = (lo + hi) / 2; }
    return at(0, 1, t);
  };
  // milliseconds. Zen shows its hidden sidebar in 250 and hides it in 150, and changes space in 250
  const MS = { collapse: 320, peek: 250, hide: 200, page: 300, lead: 210, trail: 270, row: 240, scene: 420, quick: 160, out: 400, enter: 420, gust: 1100 };
  const live = new Set(); let raf = 0, last = 0, rate = 1;
  const reduced = () => typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  function tick(now) {
    const dt = Math.min(50, Math.max(0, now - last)) * rate; last = now;
    for (const s of [...live]) {
      s.parts = s.parts.filter((p) => (p.t += dt) < p.ms);
      if (!s.parts.length) live.delete(s);
      s.draw(value(s));
      if (!s.parts.length) { const d = s.done; s.done = null; d?.(true); }
    }
    raf = live.size ? requestAnimationFrame(tick) : 0;
  }
  const value = (s) => s.parts.reduce((v, p) => v + p.d * (1 - (p.even ? p.t / p.ms : ease(p.t / p.ms))), s.goal);
  function make(x, draw) {
    const s = { goal: x, parts: [], draw, done: null };
    const stop = (ok) => { const d = s.done; s.done = null; d?.(ok); };
    return {
      get value() { return value(s); }, get target() { return s.goal; }, get moving() { return s.parts.length > 0; },
      set(v) { live.delete(s); s.parts = []; s.goal = v; stop(false); draw(v); },
      to(v, ms, even) { // even: a plain clock, for petals that each have their own path
        if (reduced()) { this.set(v); return Promise.resolve(true); }
        if (v === s.goal) return s.parts.length ? new Promise((r) => { stop(false); s.done = r; }) : Promise.resolve(true);
        stop(false); s.parts.push({ d: s.goal - v, t: 0, ms, even }); s.goal = v; live.add(s);
        if (!raf) { last = performance.now(); raf = requestAnimationFrame(tick); }
        return new Promise((r) => { s.done = r; }); // false when interrupted
      },
    };
  }
  return { make, ease, MS, CSS: "cubic-bezier(.65,0,.35,1)", set rate(r) { rate = r; }, get resting() { return !live.size; } };
})();
if (typeof module !== "undefined") module.exports = floeCurve;
