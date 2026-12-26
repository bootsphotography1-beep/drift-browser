// Shared by the trusted chrome and transient views. Keep animation policy
// here and layout targets in layout.js.
const root = document.documentElement;
const mix = (a, b, t) => a + (b - a) * t,
  clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x));
const reduced = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
const S = floeMotion.spring;
const el = (html) => {
  const t = document.createElement("template");
  t.innerHTML = html.trim();
  return t.content.firstElementChild;
};
function enter(node, offset = 12, token = "step") {
  if (reduced()) return;
  const css = getComputedStyle(root);
  node.animate(
    [
      { opacity: 0, transform: "translateY(" + offset + "px)" },
      { opacity: 1, transform: "none" },
    ],
    {
      duration: parseFloat(css.getPropertyValue("--spring-" + token + "-ms")) || 220,
      easing: css.getPropertyValue("--spring-" + token).trim() || "ease",
    },
  );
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
      soft = Math.sin(Math.PI * c) * 1.6;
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
    play(times = Infinity, wait = 0) {
      clearTimeout(timer);
      if (reduced() || document.hidden) return;
      left = times;
      timer = setTimeout(wash, wait);
    },
    stop() {
      clearTimeout(timer);
      left = 0;
      k = 0;
      c.set(0);
    },
  };
}
