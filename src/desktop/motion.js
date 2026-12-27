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
/* WebKit draws a blur that changes with every frame in software, and leaves a
   magenta line along its layer. On macOS nothing is animated through a blur:
   opacity and transform do the same work on the compositor. */
const softens = !navigator.platform.includes("Mac");
const blurred = (px) => (softens ? { filter: `blur(${px}px)` } : {});
// Skip writes that would not change anything.
const written = new WeakMap();
function put(node, styles) {
  let last = written.get(node);
  if (!last) written.set(node, (last = {}));
  for (const key in styles) {
    if (last[key] === styles[key] || (key === "filter" && !softens)) continue;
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
/* Words that change in place. The new ones are there at once, for a screen reader
   and for the next change, and rise in while a copy of the old ones goes. */
function reword(node, value) {
  if (node.textContent === value) return;
  const host = node.parentNode,
    seen = node.textContent && node.offsetParent && !document.hidden;
  if (!seen || reduced()) {
    node.textContent = value;
    if (value && node.isConnected) node.animate({ opacity: [0, 1] }, reduced() ? FADE : { duration: SWAP.in, easing: floeCurve.CSS });
    return;
  }
  const from = node.getBoundingClientRect(),
    at = host.getBoundingClientRect(),
    // A quick second change starts from however much of the word has arrived.
    now = +getComputedStyle(node).opacity,
    old = node.cloneNode(true);
  node.textContent = value;
  old.removeAttribute("id");
  old.removeAttribute("role");
  old.setAttribute("aria-hidden", "true");
  old.classList.add("ghosted");
  Object.assign(old.style, { left: from.x - at.x - host.clientLeft + "px", top: from.y - at.y - host.clientTop + "px", width: Math.ceil(from.width) + "px" });
  host.append(old);
  old.animate([{ opacity: now, transform: "none" }, { opacity: 0, transform: "translateY(-6px)" }], { duration: SWAP.out, easing: floeCurve.CSS, fill: "forwards" })
    .finished.catch(() => {}).then(() => old.remove());
  if (value) node.animate([{ opacity: 0, transform: "translateY(6px)" }, { opacity: 1, transform: "none" }], { duration: SWAP.in, delay: SWAP.lag, easing: floeCurve.CSS, fill: "backwards" });
}
const SWAP = { out: 200, in: 320, lag: 80 };
function stay(node) {
  const gone = node.leaving;
  node.leaving = null;
  gone?.cancel();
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
    if (softens) out.style.filter = inn.style.filter = soft > 0.05 ? `blur(${soft.toFixed(2)}px)` : "";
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
