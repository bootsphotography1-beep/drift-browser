const $ = (id) => document.getElementById(id);
const send = (value) => window.ipc.postMessage(JSON.stringify(value));
const floating = document.body.classList.contains("palette");
const primary = navigator.platform.includes("Mac") ? "⌘" : "Ctrl+";
let state, prefs = {};
const TOP = () => prefs.tab_position === "top";
const DAB =
    "M12.4 2.6C17.6 2.2 21.6 6.3 21.4 11.6C21.3 17.4 17.5 21.6 11.9 21.4C6.4 21.3 2.5 17.6 2.7 12.1C2.8 6.8 6.8 3 12.4 2.6Z",
  dab = (c) =>
    `<svg class="dab" viewBox="0 0 24 24" aria-hidden="true"><path fill="${c}" d="${DAB}"/></svg>`;
const I = {
  chev: '<svg class="i chev" viewBox="0 0 24 24"><path d="M5 9L12 16L19 9"/></svg>',
  check: '<svg data-i="check" class="i ck" viewBox="0 0 24 24">'+LUCIDE.check+'</svg>',
  plus: '<svg data-i="plus" class="i" viewBox="0 0 24 24">'+LUCIDE.plus+'</svg>',
};
const radio = (k, v, body, cls = "opt", label = "") =>
  `<button class="${cls}" role="radio" data-k="${k}" data-v="${v}" aria-checked="false" tabindex="-1"${label ? ` aria-label="${label}"` : ""}>${body}</button>`;
const group = (cls, label, ...r) =>
  `<div class="${cls}" role="radiogroup" aria-label="${label}" style="--n:${r.length}">${r.join("")}</div>`;
// A drop of ink and its name in kanji. Screen readers get the reading and the color.
const swatch = (t, inside = "") =>
  `<i class="sw" style="--c:light-dark(${t.light.mark},${t.dark.mark})">${inside}</i>`;
const inkTiles = () =>
  Object.entries(THEMES).map(([k, t]) =>
    radio(
      "theme",
      k,
      `${swatch(t, I.check)}<span class="k" lang="ja">${t.kanji}</span>`,
      "opt",
      `${t.name}, ${t.gloss}`,
    ),
  );
const ENGINES = { google: "Google", bing: "Bing", duckduckgo: "DuckDuckGo", brave: "Brave" };
// The original film hands off directly to the interactive letter.
let run = 0;
async function setup(on) {
  const generation = ++run;
  document.body.classList.toggle("setting-up",on);
  $("bar").inert = sidebar.inert = on;
  if (!on) {
    hideLetter();
    film.fade();
    return;
  }
  clearViews();
  if (reduced()) film.still();
  else await film.play();
  if (generation !== run || !state.setup) return;
  film.veil.to(0,"brush");
  showLetter();
}
function claritySlider() {
  return `<div class="clarity"><input type="range" min="0" max="100" aria-label="Glass clarity">
    <span>Clear</span><span>Frosted</span></div>`;
}
function clarityLabel(value) {
  return ({ 0: "Clear", 50: "Balanced", 100: "Frosted" })[value] || value + "% frosted";
}
// Keep pointer tracking local. Only commit to the host on change.
let previewClarity = null;
// Solid paper paints balanced glass under borders that are fully solid.
function paintClarity(value, surface = root, solid = value / 100) {
  const own = surface.matches(".pane,.row") ? "--drag" : "--solid";
  if (value === null) surface.style.removeProperty(own);
  else surface.style.setProperty(own, solid);
  if (surface.matches(".row,.lit,.slide,#field")) return;
  const amount = (value - 50) / 50;
  // Clear glass over a sky of the other tone would leave its words unreadable.
  const shift = sky.clash ? mix(.1, .18, value / 100) : amount * (amount < 0 ? .4 : .18);
  // A non-inherited color leaves the settings rows out of style recalculation.
  if (surface.classList.contains("pane")) {
    surface.style.backgroundColor = value === null ? "" :
      `color-mix(in srgb, var(--raised) calc(var(--sheet-opacity) + ${shift * 100}%), transparent)`;
    return;
  }
  if (value === null) {
    for (const name of ["--fog-scale", "--alpha-shift", "--tint-shift"]) surface.style.removeProperty(name);
    return;
  }
  surface.style.setProperty("--fog-scale", 1 + amount * .85);
  surface.style.setProperty("--alpha-shift", shift);
  surface.style.setProperty("--tint-shift", shift * 100 + "%");
}
function updateChoices() {
  const clarity = previewClarity ?? prefs.clarity;
  paintClarity(glass ? prefs.clarity : 50, root, glass ? prefs.clarity / 100 : 1);
  const selected = {
    clarity,
    appearance: prefs.appearance,
    theme: prefs.theme,
    tabs: prefs.tab_position,
    glass: prefs.glass ? "1" : "0",
    side: prefs.sidebar_mode,
    font: prefs.font,
    search: prefs.search,
    heard: prefs.heard_from,
  };
  for (const view of [settings, letterUI.node]) {
    const slider = view?.querySelector(".clarity input");
    if (slider) {
      slider.value = clarity;
      slider.disabled = !glass;
      slider.setAttribute("aria-valuetext", clarityLabel(clarity));
    }
    for (const g of view?.querySelectorAll("[role=radiogroup]:not(.hues)") || []) {
      const all = [...g.children],
        on = all.findIndex((r) => selected[r.dataset.k] === r.dataset.v);
      all.forEach((r, i) => {
        r.setAttribute("aria-checked", i === on);
        r.tabIndex = i === Math.max(0, on) ? 0 : -1;
      });
      g.style.setProperty("--i", on);
    }
  }
  letterUI.sync();
  showValues(selected);
}
function change(key, value) {
  const field = { tabs: "tab_position", side: "sidebar_mode", heard: "heard_from" }[key] || key;
  return { ...prefs, [field]: key === "glass" ? value === "1" : value };
}
/* A choice made by hand. New colors spread from the control that was used, as
   ink does from the point of a brush. */
let wiping = 0;
function choose(k, v, from) {
  const act = () => {
    prefs = change(k, v);
    if (k === "theme") ink();
    applyPreferences();
    send({ preferences: prefs });
  };
  // A root snapshot captures every landscape canvas twice on Retina screens.
  // The swatches and tint already animate without freezing the live scene.
  if (state.setup || state.mac || !from || !["theme", "appearance"].includes(k) || !document.startViewTransition || reduced()) return act();
  const r = (from.querySelector(".sw") || from).getBoundingClientRect(),
    x = r.x + r.width / 2,
    y = r.y + r.height / 2,
    far = Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y)) + 60;
  for (const [name, value] of [["--wx", x], ["--wy", y], ["--wr", far]]) root.style.setProperty(name, value.toFixed(1) + "px");
  wiping++;
  film.puff(x, y);
  document.startViewTransition(act).finished.finally(() => wiping--);
}
function wireChoices(view) {
  const slider = view.querySelector(".clarity input");
  // Avoid invalidating the entire landscape and tab tree on every frame.
  let surfaces;
  function endPreview() {
    for (const surface of surfaces || []) paintClarity(null, surface);
    surfaces = null;
    previewClarity = null;
  }
  slider.oninput = () => {
    surfaces ??= state.setup
      ? view.querySelectorAll(".sheet > .ice")
      : document.querySelectorAll(".mat, #surface, .pane.sheet, .set .row, .start .ice, .slab .ice, .lit, #field, #dock .slide");
    previewClarity = slider.valueAsNumber;
    slider.setAttribute("aria-valuetext", clarityLabel(previewClarity));
    for (const surface of surfaces) paintClarity(previewClarity, surface);
  };
  // A drag returning to its initial value fires no change event.
  slider.addEventListener("pointerup", () => {
    if (slider.valueAsNumber === prefs.clarity) endPreview();
  });
  slider.onpointercancel = () => {
    endPreview();
    updateChoices();
  };
  slider.onchange = () => {
    endPreview();
    choose("clarity", slider.valueAsNumber);
  };
  view.addEventListener("click", (e) => {
    const b = e.target.closest("[role=radio][data-k]");
    if (b && b.getAttribute("aria-checked") !== "true") choose(b.dataset.k, b.dataset.v, b);
  });
  view.addEventListener("keydown", (e) => {
    const b = e.target.closest("[role=radio][data-k]");
    if (!b) return;
    if (e.key.startsWith("Arrow")) {
      e.preventDefault();
      const rows = [...b.parentElement.children];
      const next =
        rows[(rows.indexOf(b) + (/Right|Down/.test(e.key) ? 1 : -1) + rows.length) % rows.length];
      next.focus();
      choose(next.dataset.k, next.dataset.v, next);
    }
  });
}
function startPage(id) {
  const page = el(`<div class="start"><div class="col"><h2 class="disp">take me to</h2><form><input aria-label="Search or enter address" placeholder="${ENGINES[prefs.search]} or address" autocomplete="off" spellcheck="false"></form></div></div>`);
  const input = page.querySelector("input");
  const form = page.querySelector("form");
  form.prepend(glyph("search"));
  ice(form, { band: 17, bend: 30 });
  input.onfocus = () => { if (state.active !== id) send({select:id}); };
  form.onsubmit = e => {
    e.preventDefault();
    if (input.value.trim()) send({go:input.value});
  };
  return page;
}
/* A new tab comes into focus: the words first, then the slab under them. After
   the setup both are already there. Its last line stays where it is, and the
   blank thickens into the field. */
let handoff = null;
function arrive(page, quietly) {
  const words = page.querySelector("h2"),
    form = page.querySelector("form"),
    inside = [...form.children].slice(1),
    from = handoff,
    easing = floeCurve.CSS;
  handoff = null;
  if (reduced()) return page.animate({ opacity: [0, 1] }, FADE);
  if (from) return queueMicrotask(() => { // the pane gets its place later in this turn
    const a = words.getBoundingClientRect(),
      b = form.getBoundingClientRect(),
      time = { duration: 820, easing, fill: "backwards" },
      mid = (r) => [r.x + r.width / 2, r.y + r.height / 2],
      [ax, ay] = mid(a), [bx, by] = mid(b), [fx, fy] = mid(from.words), [lx, ly] = mid(from.line);
    words.animate([{ transform: `translate(${fx - ax}px,${fy - ay}px) scale(${from.words.width / a.width})` }, { transform: "none" }], time);
    form.animate([{ transform: `translate(${lx - bx}px,${ly - by}px) scale(${from.line.width / b.width},.05)` }, { transform: "none" }], time);
    for (const n of inside) n.animate({ opacity: [0, 0, 1] }, time);
  });
  const time = { duration: quietly ? 760 : 420, easing, fill: "backwards" };
  words.animate([{ opacity: 0, filter: "blur(12px)", transform: "translateY(8px)" }, { opacity: 1, filter: "blur(0)", transform: "none" }], time);
  form.animate([{ "--on": 0, transform: "translateY(10px) scale(.955,.9)" }, { "--on": 1, transform: "none" }], { ...time, delay: quietly ? 120 : 50 });
  for (const n of inside) n.animate({ opacity: [0, 0, 1] }, { ...time, delay: quietly ? 120 : 50 });
}
function syncMotion() { film.breathe(); }
document.addEventListener("visibilitychange", syncMotion);
addEventListener("focus", syncMotion);
addEventListener("blur", syncMotion);
matchMedia("(prefers-reduced-motion: reduce)").addEventListener("change",syncMotion);
