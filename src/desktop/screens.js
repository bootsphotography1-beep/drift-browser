const $ = (id) => document.getElementById(id);
const send = (value) => window.ipc.postMessage(JSON.stringify(value));
const floating = document.body.classList.contains("palette");
const primary = navigator.platform.includes("Mac") ? "⌘" : "Ctrl+";
let state,
  prefs = {},
  beat = -1;
const TOP = () => prefs.tab_position === "top";
const sites = [
  ["Google", "https://www.google.com/"],
  ["Wikipedia", "https://www.wikipedia.org/"],
  ["YouTube", "https://www.youtube.com/"],
];
const DAB =
    "M12.4 2.6C17.6 2.2 21.6 6.3 21.4 11.6C21.3 17.4 17.5 21.6 11.9 21.4C6.4 21.3 2.5 17.6 2.7 12.1C2.8 6.8 6.8 3 12.4 2.6Z",
  dab = (c) =>
    `<svg class="dab" viewBox="0 0 24 24" aria-hidden="true"><path fill="${c}" d="${DAB}"/></svg>`;
const I = {
  chev: '<svg class="i chev" viewBox="0 0 24 24"><path d="M5 9L12 16L19 9"/></svg>',
  check: '<svg class="i ck" viewBox="0 0 24 24"><path d="M4 12.5L9.5 18L20 6.5"/></svg>',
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
  `<div class="${cls}" role="radiogroup" aria-label="${label}">${r.join("")}</div>`;
const inkTiles = (small) =>
  Object.entries(THEMES).map(([k, t]) =>
    radio(
      "theme",
      k,
      `<span class="k" lang="ja" style="--sw:light-dark(${t.light.mark},${t.dark.mark})">${t.kanji}</span><small>${small ? t.name : t.name + ", " + t.gloss}</small>`,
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
      paint?.();
    },
    "ratio",
  );
  const d = {
    n,
    p,
    on: false,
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
      // Short onboarding windows often have more room above the field.
      const above = trigger.getBoundingClientRect().top - stage.getBoundingClientRect().top - 14;
      const upward = trigger === trig && below < 140 && above > below;
      n.classList.toggle("upward", upward);
      panel.style.maxHeight = Math.max(54, upward ? above : below) + "px";
      trigger.setAttribute("aria-expanded", true);
      n.style.visibility = "visible";
      d.move(
        Math.max(
          0,
          o.findIndex((x) => x.v === cur),
        ),
        true,
      );
      p.to(1, "unfold");
    },
    close() {
      if (!d.on) return;
      d.on = false;
      trigger.setAttribute("aria-expanded", false);
      trigger.removeAttribute("aria-activedescendant");
      p.to(0, "fold");
      if (trigger.id === "space") {
        if (floating) setTimeout(() => finish(), 220);
        else updateWidth();
      }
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
/* ---------- onboarding ---------- */
const foot = (label = "Continue") =>
  `<div class="foot"><button class="btn" data-next>${label}</button><button class="txt" data-back>Back</button></div>`;
const lines = `<i class="pg"><b style="width:80%"></b><b></b><b style="width:92%"></b><b style="width:60%"></b></i>`;
const miniSide = `<div class="mini" data-loop="tabs"><i class="bar" style="width:74px"></i><i class="th" style="left:7px;top:13px;width:60px;height:18px"></i>${[0, 1, 2, 3].map((i) => `<i class="tl" style="left:14px;top:${19 + i * 22}px;width:${[40, 32, 38, 28][i]}px"></i>`).join("")}<i class="pg" style="left:92px"><b style="width:80%"></b><b></b><b style="width:92%"></b><b style="width:60%"></b></i></div>`;
const miniTop = `<div class="mini" data-loop="bar"><i class="bar" style="width:auto;inset:0 0 auto 0;height:32px;border-right:0;border-bottom:1px solid var(--line)"></i><i class="th" style="left:9px;top:7px;width:46px;height:18px"></i>${[0, 1, 2, 3].map((i) => `<i class="tl" style="left:${17 + i * 50}px;top:13px;width:30px"></i>`).join("")}<i class="pg" style="inset:48px 14px 0 14px"><b style="width:80%"></b><b></b><b style="width:60%"></b></i></div>`;
const stage = el(`<div class="stage"><div class="col">
<section class="beat center"><p class="disp" style="font-size:26px;margin-bottom:24px">A calm place to browse.</p><div class="foot"><button class="btn" data-next>Set up floe</button></div><button class="txt" data-skip style="margin-top:6px">Use the defaults</button></section>
<section class="beat"><h1 tabindex="-1" id="hq">How did you hear about floe?</h1><p>The answer stays on this device.</p><div class="opts sel" id="heard"><button class="trig" role="combobox" aria-haspopup="listbox" aria-expanded="false" aria-labelledby="hq hv"><span id="hv" class="ph">Choose one</span>${I.chev}</button></div><div class="foot"><div class="swap"><button class="btn off" data-next>Continue</button><button class="btn quiet" data-next data-skipq>Skip</button></div><button class="txt" data-back>Back</button></div></section>
<section class="beat"><h1 tabindex="-1">Choose your ink</h1><p>Six Japanese inks and pigments. Each colors the whole window.</p>${group("opts inks", "Ink", ...inkTiles())}${foot()}</section>
<section class="beat"><h1 tabindex="-1">Side or top?</h1><p>Your tabs move as you choose.</p>${group("opts two", "Tab position", radio("tabs", "side", miniSide + "Side tabs<small>A calm list that tucks away</small>"), radio("tabs", "top", miniTop + "Top tabs<small>The familiar bar</small>"))}${foot()}</section>
<section class="beat"><h1 tabindex="-1">Frosted or solid?</h1><p id="look"></p>${group("opts two", "Material", radio("glass", "1", `<div class="mini frost"><i class="bar"></i><i class="sheen"></i></div>Frosted glass<small>Lets a little color through</small>`), radio("glass", "0", `<div class="mini plain"><i class="bar"></i>${lines}</div>Solid paper<small>Quiet and opaque</small>`))}${foot()}</section>
<section class="beat"><h1 tabindex="-1">When the sidebar opens</h1><p>Rest your pointer on the left edge to try it.</p>${group("opts two", "Sidebar behavior", radio("side", "overlay", `<div class="mini" data-loop="overlay"><i class="bar"></i>${lines}</div>Float over the page<small>The page stays still</small>`), radio("side", "push", `<div class="mini" data-loop="push"><i class="bar"></i>${lines}</div>Make room<small>The page moves aside</small>`))}${foot("Start browsing")}</section>
</div><div class="anch"><div class="prog"><svg viewBox="0 0 200 26" fill="none"><path class="pw" stroke="var(--line)" stroke-width="2.5" stroke-linecap="round"/><path class="pf" stroke="var(--wave)" stroke-width="2.5" stroke-linecap="round"/><g class="pb"><path fill="var(--mark)" transform="scale(.1) translate(-276 -96)" d="${P.floeS}"/></g></svg></div><div class="sign"></div></div></div>`);
const settings = el(`<div class="set"><header><h1>Settings</h1><span></span></header>
<div class="sr"><div><b>Ink</b><small>Colors the whole window</small></div>${group("inks", "Ink", ...inkTiles(1))}</div>
<div class="sr"><div><b>Tabs</b><small>Side list or top bar</small></div>${group("seg", "Tab position", radio("tabs", "side", "Side", "s"), radio("tabs", "top", "Top", "s"))}</div>
<div class="sr"><div><b>Material</b><small>Sidebar and tab bar</small></div>${group("seg", "Material", radio("glass", "1", "Frosted glass", "s"), radio("glass", "0", "Solid paper", "s"))}</div>
<div class="fold"><div><div class="sr"><div><b>Sidebar opens</b><small>When you point at the edge</small></div>${group("seg", "Sidebar behavior", radio("side", "overlay", "Over the page", "s"), radio("side", "push", "Makes room", "s"))}</div></div></div>
<div class="sr"><div><b>Containers</b><small>Separate sign-ins</small></div><div class="bx" id="bx"></div></div>
<div class="sr"><div><b>Setup</b><small>Your choices are kept</small></div><div><button class="btn" id="replay">Replay setup</button></div></div></div>`);
const sign2 = wordmark();
settings.querySelector("header span").append(sign2.n);
const wy = (x) => 17 + 3.2 * Math.sin((x / 200) * Math.PI * 2),
  wave = (a, b) => {
    let d = "";
    for (let x = a; x <= b; x += 4) d += (d ? "L" : "M") + x + " " + wy(x).toFixed(2);
    return d || "M0 17";
  };
const HEARD = [
  ["friend", "A friend"],
  ["x", "X"],
  ["youtube", "YouTube"],
  ["reddit", "Reddit"],
  ["search", "Search"],
  ["other", "Somewhere else"],
];

const beats = [...stage.querySelectorAll(".beat")],
  part = (selector) => stage.querySelector(selector);
const welcome = wordmark();
beats[0].prepend($("welcome-art"), welcome.n);
$("panes").append(stage);
const trig = part(".trig");
const heard = dropdown({
  trigger: trig,
  items: () => HEARD.map(([v, t]) => ({ v, html: t })),
  current: () => prefs.heard_from,
  chev: trig.querySelector(".chev"),
  room: () => stage.getBoundingClientRect().bottom - trig.getBoundingClientRect().bottom - 14,
  pick: (v) => choose("heard", v),
});
part("#heard").append(heard.n);
function steps() {
  return [0, 1, 2, 3, ...(state.material ? [4] : []), ...(TOP() ? [] : [5]), 6];
}
function updateProgress() {
  const order = steps(),
    x = 8 + (184 * order.indexOf(beat)) / (order.length - 1);
  part(".pw").setAttribute("d", wave(0, 200));
  part(".pf").setAttribute("d", wave(0, x));
  part(".pb").setAttribute("transform", "translate(" + x + " " + (wy(x) - 3) + ")");
  part(".prog").hidden = beat < 1 || beat === 6;
  beats[3].querySelector("[data-next]").textContent =
    TOP() && !state.material ? "Start browsing" : "Continue";
  beats[4].querySelector("[data-next]").textContent = TOP() ? "Start browsing" : "Continue";
  part("#look").textContent = TOP()
    ? "Look up. The tab bar changes as you choose."
    : "Look left. The sidebar changes as you choose.";
}
let demoTimer,
  demonstrating = false;
function demo() {
  clearTimeout(demoTimer);
  demonstrating = beat === 5;
  updateWidth();
  if (demonstrating)
    demoTimer = setTimeout(() => {
      demonstrating = false;
      updateWidth();
    }, 1450);
}
function updateChoices() {
  const selected = {
    theme: prefs.theme,
    tabs: prefs.tab_position,
    glass: prefs.glass ? "1" : "0",
    side: prefs.sidebar_mode,
  };
  for (const view of [stage, settings]) {
    for (const r of view.querySelectorAll("[role=radio]")) {
      const chosen = selected[r.dataset.k] === r.dataset.v;
      r.setAttribute("aria-checked", chosen);
      r.tabIndex = chosen ? 0 : -1;
    }
  }
  settings.querySelector(".fold").classList.toggle("shut", TOP());
  settings.querySelector('[data-k="glass"]').closest(".sr").hidden = !state.material;
  const has = !!prefs.heard_from;
  part("#hv").textContent = HEARD.find(([v]) => v === prefs.heard_from)?.[1] || "Choose one";
  part("#hv").classList.toggle("ph", !has);
  part(".swap .btn").classList.toggle("off", !has);
  part("[data-skipq]").classList.toggle("off", has);
  updateProgress();
}
function goBeat(n) {
  const old = beat;
  beat = n;
  if (old === 5) hovering = false;
  heard.close();
  stage.hidden = n === 6;
  document.body.classList.toggle("top", TOP() && n > 1);
  document.body.classList.toggle("welcome", n === 0);
  document.body.classList.toggle("setting-up", n !== 6);
  $("bar").inert = n !== 6;
  sidebar.inert = n !== 6;
  for (const [i, b] of beats.entries()) {
    b.inert = n !== i;
    b.classList.toggle("cur", i === n);
  }
  welcome.stop();
  if (!n) welcome.play(Infinity, 2600);
  if (old === 0) {
    enter($("bar"), -8);
    enter(sidebar, -8);
    enter($("logo-slot"), -8);
  }
  if (n !== 6) {
    const heading = beats[n].querySelector("h1") || beats[n].querySelector("button");
    heading.focus({ preventScroll: true });
    part(".col").scrollTop = 0;
    enter(beats[n], n > old ? 24 : -24);
  }
  updateProgress();
  demo();
}
function step(dir) {
  const order = steps(),
    next = order[order.indexOf(beat) + dir];
  if (next === 6) finishSetup(false);
  else if (next !== undefined) goBeat(next);
}
const defaults = {
  version: 1,
  onboarded: true,
  heard_from: null,
  theme: "gunjo",
  tab_position: "side",
  glass: true,
  sidebar_mode: "overlay",
};
function finishSetup(reset) {
  prefs = reset ? { ...defaults } : { ...prefs, onboarded: true };
  send({ preferences: prefs });
}
function change(key, value) {
  const field = { tabs: "tab_position", side: "sidebar_mode", heard: "heard_from" }[key] || key;
  return { ...prefs, [field]: key === "glass" ? value === "1" : value };
}
function choose(k, v) {
  prefs = change(k, v);
  if (k === "theme") ink();
  applyPreferences();
  if (k === "side" && beat === 5) demo();
  send({ preferences: prefs });
}
stage.addEventListener("click", (e) => {
  const b = e.target.closest("button");
  if (!b) return;
  if (b.hasAttribute("data-next")) step(1);
  if (b.hasAttribute("data-back")) step(-1);
  if (b.hasAttribute("data-skip")) finishSetup(true);
});
for (const view of [stage, settings]) {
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
    } else if (e.key === "Enter" && view === stage) {
      e.preventDefault();
      step(1);
    }
  });
}
settings.querySelector("#replay").onclick = () => send("replay");
function startPage(id) {
  const page = el(
    '<div class="stage"><div class="col"><section class="beat cur start"><h1>Where to?</h1><form class="big">' +
      I.find +
      '<input aria-label="Search or enter address" placeholder="Search or enter address"></form><div class="sites"></div><div class="keys"></div></section></div><div class="sign"></div></div>',
  );
  const input = page.querySelector("input");
  const activate = () => {
    if (state.active !== id) send({ select: id });
  };
  page.addEventListener("pointerdown", activate);
  input.onfocus = activate;
  page.querySelector("form").onsubmit = (e) => {
    e.preventDefault();
    activate();
    send({ go: input.value });
  };
  for (const [name, url] of sites) {
    const b = button(name, () => {
      const tab = state.tabs.find((t) => t.url === url);
      if (tab) send({ select: tab.id });
      else {
        activate();
        send({ go: url });
      }
    });
    b.className = "opt";
    b.append(text("span", name[0]), name);
    b.firstChild.className = "g";
    page.querySelector(".sites").append(b);
  }
  for (const [key, label] of [
    ["K", "Find anything"],
    ["T", "New tab"],
    ["S", "Sidebar"],
  ]) {
    const row = text("span", label);
    row.prepend(text("kbd", primary + key));
    if (key === "S") row.className = "ks";
    page.querySelector(".keys").append(row);
  }
  const sign = wordmark();
  page.querySelector(".sign").append(sign.n);
  page.querySelector(".sign").onpointerenter = () => sign.play(2);
  page.stop = () => sign.stop();
  sign.play(2, 1400);
  return page;
}
function syncMotion() {
  if (document.hidden || reduced()) {
    welcome.stop();
    sign2.stop();
    for (const section of sections) section.firstChild?.stop?.();
  } else if (!beat) welcome.play(Infinity, 2600);
}
document.addEventListener("visibilitychange", syncMotion);
matchMedia("(prefers-reduced-motion: reduce)").addEventListener("change", syncMotion);
// The setup preview is inert, so read the rail hit area from the window.
document.addEventListener("pointermove", (e) => {
  if (beat !== 5) return;
  const rect = sidebar.getBoundingClientRect();
  const inside = e.clientY >= rect.top && e.clientX <= rect.right;
  if (inside !== hovering) {
    hovering = inside;
    updateWidth();
  }
});
