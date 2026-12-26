// Shared by the trusted chrome and transient views. Keep animation policy
// here, tab geometry in tabs.js and window geometry in layout.js.
const root = document.documentElement;
const mix = (a, b, t) => a + (b - a) * t,
  clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x));
const reduced = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
const S = floeMotion.spring;
const still = (...springs) => springs.every((s) => s.value === s.target && !s.velocity);
const el = (html) => {
  const t = document.createElement("template");
  t.innerHTML = html.trim();
  return t.content.firstElementChild;
};
// Several springs share one frame. Draw their combined result once.
const batch = (draw) => {
  let queued = false;
  return () => {
    if (queued) return;
    queued = true;
    queueMicrotask(() => {
      queued = false;
      draw();
    });
  };
};
// Skip writes that would not change anything.
const written = new WeakMap();
function put(node, styles) {
  let last = written.get(node);
  if (!last) written.set(node, (last = {}));
  for (const key in styles) {
    if (last[key] === styles[key]) continue;
    last[key] = styles[key];
    node.style[key] = styles[key];
  }
}
const at2 = (x, y) => `translate(${+x.toFixed(2)}px,${+y.toFixed(2)}px)`;

/* ---------- one-shot entrances and exits, on the compositor ---------- */
const FADE = { duration: 160, easing: "ease" };
function timing(token) {
  const css = getComputedStyle(root);
  return {
    duration: parseFloat(css.getPropertyValue("--spring-" + token + "-ms")) || 220,
    easing: css.getPropertyValue("--spring-" + token).trim() || "ease",
  };
}
function enter(node, offset = 12, token = "step") {
  if (!node) return;
  if (reduced()) return node.animate([{ opacity: 0 }, { opacity: 1 }], FADE);
  return node.animate(
    [
      { opacity: 0, transform: "translateY(" + offset + "px)" },
      { opacity: 1, transform: "none" },
    ],
    timing(token),
  );
}
// Fade a node away, then remove it unless it was reused in the meantime.
function leave(node, token = "menu") {
  const host = node.parentNode;
  node.inert = true;
  const gone = node.animate([{ opacity: 1 }, { opacity: 0 }], reduced() ? FADE : timing(token));
  const end = () => {
    node.inert = false;
    if (node.parentNode === host && node.leaving === gone) node.remove();
  };
  node.leaving = gone;
  gone.onfinish = gone.oncancel = end;
}
function stay(node) {
  const gone = node.leaving;
  node.leaving = null;
  gone?.cancel();
}

/* ---------- quiet loops: one per setup page, at most 2.4 px of travel ----------
   They run as Web Animations, so the spring clock sleeps between changes. */
function bob(node, px) {
  return node.animate([{ transform: `translateY(${-px}px)` }, { transform: `translateY(${px}px)` }], {
    duration: 1900,
    delay: -950,
    direction: "alternate",
    iterations: Infinity,
    easing: "cubic-bezier(.37,0,.63,1)",
  });
}
// Stop a loop without a jump: glide from the current pose back to rest.
function unloop(node, animation) {
  const pose = getComputedStyle(node).transform;
  animation.cancel();
  if (pose !== "none" && !reduced())
    node.animate([{ transform: pose }, { transform: "none" }], timing("menu"));
}

/* ---------- wordmark: floe and 流氷, one ink wash ---------- */
function wordmark(cls = "") {
  const n = el(
      `<div class="wm ${cls}" role="img" aria-label="floe"><svg aria-hidden="true" viewBox="46 184 412 182" fill-rule="evenodd"><path d="${P.word}"/></svg><svg aria-hidden="true" viewBox="46 184 412 182"><path d="${P.kanji}"/></svg></div>`,
    ),
    L = [...n.children];
  let k = 0,
    timer,
    left = 0;
  const paint = (c) => {
    const out = L[k],
      inn = L[1 - k],
      soft = Math.sin(Math.PI * clamp(c)) * 1.6;
    out.setAttribute("class", "out");
    inn.setAttribute("class", "in");
    out.style.maskPosition = inn.style.maskPosition = `${(1 - c) * 100}% 50%`;
    out.style.filter = inn.style.filter = soft > 0.05 ? `blur(${soft.toFixed(2)}px)` : "";
    inn.style.visibility = c > 0 ? "visible" : "hidden";
  };
  const c = S(0, paint, "ratio");
  const wash = async () => {
    if (document.hidden) {
      timer = setTimeout(wash, 1000);
      return;
    }
    if (await c.to(1, "wash")) {
      k = 1 - k;
      c.set(0);
      if (--left > 0) timer = setTimeout(wash, k ? 2600 : 4200);
    }
  };
  paint(0);
  return {
    n,
    c,
    get kanji() {
      return k === 1;
    },
    get idle() {
      return left <= 0;
    },
    // An even count always ends on "floe", wherever the cycle is now.
    play(times = Infinity, wait = 0) {
      clearTimeout(timer);
      if (reduced() || document.hidden) return;
      left = times - k;
      if (left > 0) timer = setTimeout(wash, wait);
    },
    // Settle on "floe". A visible 流氷 washes back instead of snapping.
    stop() {
      clearTimeout(timer);
      left = 0;
      if (document.hidden || reduced() || !n.isConnected) {
        k = 0;
        c.set(0);
      } else if (k) wash();
      else if (c.value) c.to(0, "wash");
    },
  };
}
