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
  x: '<svg class="i" viewBox="0 0 24 24"><path d="M6 6L18 18M6 18L18 6"/></svg>',
  plus: '<svg class="i" viewBox="0 0 24 24"><path d="M5 12H19M12 5V19"/></svg>',
  pin: '<svg class="i" viewBox="0 0 24 24"><path d="M9 3H15L14.5 10L18 14H6L9.5 10ZM12 14V21"/></svg>',
  find: '<svg class="i" viewBox="0 0 24 24"><path d="M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10ZM15 15L21 21"/></svg>',
};
$("vec").innerHTML =
  `<path fill="var(--mark)" d="${P.floeS}"/><path fill="var(--wave)" d="${P.waveS}"/>`;
const radio = (k, v, body, cls = "opt", label = "") =>
  `<button class="${cls}" role="radio" data-k="${k}" data-v="${v}" aria-checked="false" tabindex="-1"${label ? ` aria-label="${label}"` : ""}>${body}</button>`;
const group = (cls, label, ...r) =>
  `<div class="${cls}" role="radiogroup" aria-label="${label}" style="--n:${r.length}">${r.join("")}</div>`;
// A swatch and its name in kanji. Screen readers get the reading and the color.
const inkTiles = () =>
  Object.entries(THEMES).map(([k, t]) =>
    radio(
      "theme",
      k,
      `<i class="sw" style="background:light-dark(${t.light.mark},${t.dark.mark})"></i><span class="k" lang="ja">${t.kanji}</span>`,
      "opt",
      `${t.name}, ${t.gloss}`,
    ),
  );
/* ---------- dropdown ---------- */
let did = 0;
function dropdown({ trigger, items: list, current, pick, room = () => 400, chev, paint }) {
  const id = "dd" + ++did,
    n = el(
      `<div class="drop"><div class="panel" role="listbox" id="${id}"><i class="hl"></i><div class="ls"></div></div></div>`,
    ),
    panel = n.firstChild,
    ls = panel.lastChild,
    hl = S(0, (y) => {
      panel.firstChild.style.transform = `translateY(${y}px)`;
    });
  let rows = [],
    act = 0;
  const p = S(
    0,
    (v) => {
      n.style.visibility = v > 0.004 ? "visible" : "hidden";
      n.style.opacity = clamp(v * 2.4);
      panel.style.clipPath = v < 1 ? `inset(0 0 ${(1 - v) * 100}% 0 round 13px)` : "";
      if (reduced()) {
        n.style.transform = ls.style.transform = "";
      } else {
        n.style.transform = `scale(${mix(0.965, 1, v)})`;
        ls.style.transform = `translateY(${mix(-12, 0, v)}px)`;
      }
      if (chev) chev.style.transform = `rotate(${v * 180}deg)`;
      paint?.(v);
    },
    "ratio",
  );
  const d = {
    n,
    p,
    on: false,
    done: Promise.resolve(true),
    move(i, jump) {
      act = clamp(i, 0, rows.length - 1);
      const r = rows[act];
      trigger.setAttribute("aria-activedescendant", r.id);
      jump ? hl.set(r.offsetTop) : hl.to(r.offsetTop, "press");
      if (d.on) r.scrollIntoView({ block: "nearest" });
    },
    open() {
      if (d.on) return;
      d.on = true;
      if (trigger.id === "space") updateWidth();
      const o = list(),
        cur = current();
      ls.innerHTML = o
        .map(
          (x, i) =>
            `<div class="o ${x.sep ? "sep" : ""}" role="option" id="${id}-${i}" aria-selected="${x.v === cur}">${x.html}${I.check}</div>`,
        )
        .join("");
      rows = [...ls.children];
      const below = room();
      panel.style.maxHeight = Math.max(54, below) + "px";
      trigger.setAttribute("aria-expanded", true);
      n.style.visibility = "visible";
      d.move(
        Math.max(
          0,
          o.findIndex((x) => x.v === cur),
        ),
        true,
      );
      d.done = p.to(1, "unfold");
    },
    close() {
      if (!d.on) return;
      d.on = false;
      trigger.setAttribute("aria-expanded", false);
      trigger.removeAttribute("aria-activedescendant");
      d.done = p.to(0, "fold");
      if (trigger.id === "space") {
        if (floating) queueMicrotask(() => finish()); // a pick in this turn goes first
        else updateWidth();
      }
    },
    reset() {
      d.on = false;
      p.set(0);
    },
    take() {
      const x = list()[act];
      for (const r of rows) r.setAttribute("aria-selected", r === rows[act]);
      d.close();
      pick(x.v);
    },
  };
  trigger.setAttribute("aria-controls", id);
  let typed = "",
    tt;
  trigger.addEventListener("click", () => (d.on ? d.close() : d.open()));
  trigger.addEventListener("keydown", (e) => {
    const k = e.key;
    if (!d.on) {
      if (k === "ArrowDown" || k === "ArrowUp") {
        e.preventDefault();
        d.open();
      }
      return;
    }
    if (k === "ArrowDown" || k === "ArrowUp") {
      e.preventDefault();
      d.move((act + (k === "ArrowDown" ? 1 : -1) + rows.length) % rows.length);
    } else if (k === "Home" || k === "End") {
      e.preventDefault();
      d.move(k === "Home" ? 0 : rows.length - 1);
    } else if (k === "Enter" || k === " ") {
      e.preventDefault();
      d.take();
    } else if (k === "Escape") {
      e.stopPropagation();
      d.close();
    } else if (k === "Tab") d.take();
    else if (k.length === 1) {
      typed += k.toLowerCase();
      clearTimeout(tt);
      tt = setTimeout(() => (typed = ""), 600);
      const i = rows.findIndex((r) => r.textContent.trim().toLowerCase().startsWith(typed));
      if (i >= 0) d.move(i);
    }
  });
  panel.addEventListener("pointermove", (e) => {
    const i = rows.indexOf(e.target.closest(".o"));
    if (i >= 0 && i !== act) d.move(i);
  });
  panel.addEventListener("pointerdown", (e) => e.preventDefault());
  panel.addEventListener("click", (e) => {
    const i = rows.indexOf(e.target.closest(".o"));
    if (i >= 0) {
      act = i;
      d.take();
    }
  });
  document.addEventListener("pointerdown", (e) => {
    if (d.on && !n.contains(e.target) && !trigger.contains(e.target)) d.close();
  });
  p.set(0);
  return d;
}
/* ---------- settings ---------- */
const ENGINES = { google: "Google", bing: "Bing", duckduckgo: "DuckDuckGo", brave: "Brave" };
const settings = el(`<div class="set"><div class="in"><header><h1>Settings</h1><span></span></header>
<div class="sr"><div><b>Appearance</b></div>${group("seg", "Appearance", ...["system","light","dark"].map(v => radio("appearance", v, v[0].toUpperCase()+v.slice(1), "s")))}</div>
<div class="sr"><div><b>Ink</b><small>Colors the whole window</small></div>${group("inks", "Ink", ...inkTiles())}</div>
<div class="sr"><div><b>Font</b><small>Tabs, menus and address bar</small></div>${group("seg faces", "Font", ...[["plain","Work Sans"],["book","Literata"],["pencil","Klee One"]].map(([v,t]) => radio("font", v, `<span data-face="${v}">${t}</span>`, "s", t)))}</div>
<div class="sr"><div><b>Search engine</b><small>For words, not addresses</small></div>${group("seg", "Search engine", ...Object.entries(ENGINES).map(([v,t]) => radio("search", v, t, "s")))}</div>
<div class="sr"><div><b>Tabs</b><small>Side list or top bar</small></div>${group("seg", "Tab position", radio("tabs", "side", "Side", "s"), radio("tabs", "top", "Top", "s"))}</div>
<div class="sr"><div><b>Material</b><small>Sidebar and tab bar</small></div>${group("seg", "Material", radio("glass", "1", "Frosted glass", "s"), radio("glass", "0", "Solid paper", "s"))}</div>
<div class="fold"><div><div class="sr"><div><b>Sidebar opens</b><small>When you point at the edge</small></div>${group("seg", "Sidebar behavior", radio("side", "overlay", "Over the page", "s"), radio("side", "push", "Makes room", "s"))}</div></div></div>
<div class="sr"><div><b>Containers</b><small>Separate sign-ins</small></div><div class="bx" id="bx"></div></div>
<div class="sr"><div><b>Setup</b><small>With the intro. Your choices are kept</small></div><div><button class="btn" id="replay">Replay setup</button></div></div></div></div>`);
const HEARD = [
  ["friend", "A friend"],
  ["x", "X"],
  ["youtube", "YouTube"],
  ["reddit", "Reddit"],
  ["search", "Search"],
  ["other", "Somewhere else"],
];

// The original film hands off directly to the interactive letter.
let run = 0;
async function setup(on) {
  const generation = ++run;
  document.body.classList.toggle("setting-up",on);
  $("bar").inert = sidebar.inert = on;
  if (!on) {
    hideLetter();
    if (film.on) film.close();
    return;
  }
  clearViews();
  if (reduced()) film.still();
  else await film.play();
  if (generation !== run || !state.setup) return;
  film.veil.to(0,"brush");
  showLetter();
}
function updateChoices() {
  const selected = {
    appearance: prefs.appearance,
    theme: prefs.theme,
    tabs: prefs.tab_position,
    glass: prefs.glass ? "1" : "0",
    side: prefs.sidebar_mode,
    layout: TOP() ? "top" : prefs.sidebar_mode,
    font: prefs.font,
    search: prefs.search,
    heard: prefs.heard_from,
  };
  for (const view of [settings, letterUI.node]) {
    for (const g of view?.querySelectorAll("[role=radiogroup]") || []) {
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
  settings.querySelector(".fold").classList.toggle("shut", TOP());
  settings.querySelector('[data-k="glass"]').closest(".sr").hidden = false;
}
function change(key, value) {
  if (key === "layout")
    return value === "top"
      ? { ...prefs, tab_position: "top" }
      : { ...prefs, tab_position: "side", sidebar_mode: value };
  const field = { tabs: "tab_position", side: "sidebar_mode", heard: "heard_from" }[key] || key;
  return { ...prefs, [field]: key === "glass" ? value === "1" : value };
}
function choose(k, v) {
  prefs = change(k, v);
  if (k === "theme") ink();
  applyPreferences();
  send({ preferences: prefs });
}
function wireChoices(view) {
  view.addEventListener("click", (e) => {
    const b = e.target.closest("[role=radio]");
    if (b) choose(b.dataset.k, b.dataset.v);
  });
  view.addEventListener("keydown", (e) => {
    const b = e.target.closest("[role=radio]");
    if (!b) return;
    if (e.key.startsWith("Arrow")) {
      e.preventDefault();
      const rows = [...b.parentElement.children];
      const next =
        rows[(rows.indexOf(b) + (/Right|Down/.test(e.key) ? 1 : -1) + rows.length) % rows.length];
      next.focus();
      choose(next.dataset.k, next.dataset.v);
    }
  });
}
wireChoices(settings);
settings.querySelector("#replay").onclick = () => send("replay");
function startPage(id) {
  const page = el(`<div class="start"><div class="col"><form><input aria-label="Search or enter address" placeholder="Search ${ENGINES[prefs.search]} or enter address" autocomplete="off" spellcheck="false"></form></div></div>`);
  const input = page.querySelector("input");
  const form = page.querySelector("form");
  form.prepend(glyph("search"));
  input.onfocus = () => { if (state.active !== id) send({select:id}); };
  form.onsubmit = e => {
    e.preventDefault();
    if (input.value.trim()) send({go:input.value});
  };
  return page;
}
function syncMotion() { film.breathe(); }
document.addEventListener("visibilitychange", syncMotion);
addEventListener("focus", syncMotion);
addEventListener("blur", syncMotion);
matchMedia("(prefers-reduced-motion: reduce)").addEventListener("change",syncMotion);
