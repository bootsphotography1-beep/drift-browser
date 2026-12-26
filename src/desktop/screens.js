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
/* ---------- onboarding ---------- */
const foot = (label = "Continue") =>
  `<div class="foot"><button class="btn" data-next>${label}</button><button class="txt" data-back>Back</button></div>`;
const lines = `<i class="pg"><b style="width:80%"></b><b></b><b style="width:92%"></b><b style="width:60%"></b></i>`;
const miniSide = `<div class="mini" data-loop="tabs"><i class="bar" style="width:74px"></i><i class="th" style="left:7px;top:13px;width:60px;height:18px"><b>${[40, 32, 38, 28].map((w, i) => `<i style="left:7px;top:${6 + i * 22}px;width:${w}px"></i>`).join("")}</b></i>${[0, 1, 2, 3].map((i) => `<i class="tl" style="left:14px;top:${19 + i * 22}px;width:${[40, 32, 38, 28][i]}px"></i>`).join("")}<i class="pg" style="left:92px"><b style="width:80%"></b><b></b><b style="width:92%"></b><b style="width:60%"></b></i></div>`;
const miniTop = `<div class="mini" data-loop="bar"><i class="bar" style="width:auto;inset:0 0 auto 0;height:32px;border-right:0;border-bottom:1px solid var(--line)"></i><i class="th" style="left:9px;top:7px;width:46px;height:18px"><b>${[0, 1, 2, 3].map((i) => `<i style="left:${8 + i * 50}px;top:6px;width:30px"></i>`).join("")}</b></i>${[0, 1, 2, 3].map((i) => `<i class="tl" style="left:${17 + i * 50}px;top:13px;width:30px"></i>`).join("")}<i class="pg" style="inset:48px 14px 0 14px"><b style="width:80%"></b><b></b><b style="width:60%"></b></i></div>`;
const stage = el(`<div class="stage"><div class="col">
<section class="beat center"><p class="disp" style="font-size:26px;margin-bottom:24px">A calm place to browse.</p><div class="foot"><button class="btn" data-next>Set up floe</button></div><div class="foot more"><button class="txt" data-skip>Use the defaults</button><button class="txt" data-film>Replay intro</button></div></section>
<section class="beat"><h1 tabindex="-1" id="hq">How did you hear about floe?</h1><p>The answer stays on this device.</p><div class="opts sel" id="heard"><button class="trig" role="combobox" aria-haspopup="listbox" aria-expanded="false" aria-labelledby="hq hv"><span id="hv" class="ph">Choose one</span>${I.chev}</button></div><div class="foot"><div class="swap"><button class="btn off" data-next>Continue</button><button class="btn quiet" data-next data-skipq>Skip</button></div><button class="txt" data-back>Back</button></div></section>
<section class="beat"><h1 tabindex="-1">Choose your ink</h1><p>Six Japanese inks and pigments. Each colors the whole window.</p>${group("opts inks", "Ink", ...inkTiles())}${foot()}</section>
<section class="beat"><h1 tabindex="-1">Side or top?</h1><p>Your tabs move as you choose.</p>${group("opts two", "Tab position", radio("tabs", "side", miniSide + "Side tabs<small>A calm list that tucks away</small>"), radio("tabs", "top", miniTop + "Top tabs<small>The familiar bar</small>"))}${foot()}</section>
<section class="beat"><h1 tabindex="-1">Frosted or solid?</h1><p id="look"></p>${group("opts two", "Material", radio("glass", "1", `<div class="mini frost"><i class="bar"></i><i class="sheen"></i></div>Frosted glass<small>Lets a little color through</small>`), radio("glass", "0", `<div class="mini plain"><i class="bar"></i>${lines}</div>Solid paper<small>Quiet and opaque</small>`))}${foot()}</section>
<section class="beat"><h1 tabindex="-1">When the sidebar opens</h1><p>Rest your pointer on the left edge to try it.</p>${group("opts two", "Sidebar behavior", radio("side", "overlay", `<div class="mini" data-loop="overlay"><i class="bar"></i>${lines}</div>Float over the page<small>The page stays still</small>`), radio("side", "push", `<div class="mini" data-loop="push"><i class="bar"></i>${lines}</div>Make room<small>The page moves aside</small>`))}${foot("Start browsing")}</section>
</div><div class="anch"><div class="prog"><svg viewBox="0 0 200 26" fill="none"><path class="pw" stroke="var(--line)" stroke-width="2.5" stroke-linecap="round"/><path class="pf" stroke="var(--wave)" stroke-width="2.5" stroke-linecap="round"/><g class="pb"><g class="bob"><path fill="var(--mark)" transform="scale(.1) translate(-276 -96)" d="${P.floeS}"/></g></g></svg></div><div class="sign"></div></div></div>`);
const settings = el(`<div class="set"><div class="in"><header><h1>Settings</h1><span></span></header>
<div class="sr"><div><b>Ink</b><small>Colors the whole window</small></div>${group("inks", "Ink", ...inkTiles(1))}</div>
<div class="sr"><div><b>Tabs</b><small>Side list or top bar</small></div>${group("seg", "Tab position", radio("tabs", "side", "Side", "s"), radio("tabs", "top", "Top", "s"))}</div>
<div class="sr"><div><b>Material</b><small>Sidebar and tab bar</small></div>${group("seg", "Material", radio("glass", "1", "Frosted glass", "s"), radio("glass", "0", "Solid paper", "s"))}</div>
<div class="fold"><div><div class="sr"><div><b>Sidebar opens</b><small>When you point at the edge</small></div>${group("seg", "Sidebar behavior", radio("side", "overlay", "Over the page", "s"), radio("side", "push", "Makes room", "s"))}</div></div></div>
<div class="sr"><div><b>Containers</b><small>Separate sign-ins</small></div><div class="bx" id="bx"></div></div>
<div class="sr"><div><b>Setup</b><small>With the intro. Your choices are kept</small></div><div><button class="btn" id="replay">Replay setup</button></div></div></div></div>`);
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
const welcome = wordmark(),
  art = el('<div class="art"></div>');
beats[0].prepend(art, welcome.n);
for (const b of beats) b.hidden = true;
$("panes").append(stage);
// The logo's wave, with a small floe riding it. One spring moves both.
let covered = 0; // by the open dropdown
const along = S(8, (x) => {
    part(".pf").setAttribute("d", wave(0, x));
    part(".pb").setAttribute("transform", `translate(${x.toFixed(2)} ${(wy(x) - 3).toFixed(2)})`);
  }),
  afloat = S(0, () => drawProgress(), "ratio");
part(".pw").setAttribute("d", wave(0, 200));
function drawProgress() {
  const o = afloat.value * (1 - covered);
  put(part(".prog"), { opacity: o, visibility: o > 0.002 ? "visible" : "hidden" });
}
const trig = part(".trig");
const heard = dropdown({
  trigger: trig,
  items: () => HEARD.map(([v, t]) => ({ v, html: t })),
  current: () => prefs.heard_from,
  chev: trig.querySelector(".chev"),
  room: () => stage.getBoundingClientRect().bottom - trig.getBoundingClientRect().bottom - 14,
  paint: (open) => {
    covered = open;
    drawProgress();
  },
  pick: (v) => {
    choose("heard", v);
    enter(part("#hv"), 6, "menu");
  },
});
part("#heard").append(heard.n);
function steps() {
  return [0, 1, 2, 3, ...(state.material ? [4] : []), ...(TOP() ? [] : [5]), 6];
}
function updateProgress() {
  const order = steps(),
    x = 8 + (184 * Math.max(0, order.indexOf(beat))) / (order.length - 1);
  if (along.target !== x) along.to(x, "step");
  const show = beat > 0 && beat < 6 ? 1 : 0;
  if (afloat.target !== show) afloat.to(show, "step");
  beats[3].querySelector("[data-next]").textContent =
    TOP() && !state.material ? "Start browsing" : "Continue";
  beats[4].querySelector("[data-next]").textContent = TOP() ? "Start browsing" : "Continue";
  part("#look").textContent = TOP()
    ? "Look up. The tab bar changes as you choose."
    : "Look left. The sidebar changes as you choose.";
}
// Act the choice out: open that way, hold, close. A new choice starts over.
let demoTimer,
  demonstrating = false;
function demo() {
  clearTimeout(demoTimer);
  const show = (on, wait, then) => {
    demonstrating = on;
    updateWidth();
    demoTimer = then && setTimeout(then, wait);
  };
  if (beat !== 5) return show(false);
  const act = () => show(true, 1390, () => show(false));
  if (demonstrating) show(false, 240, act);
  else act();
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
/* One journey carries every page of the setup. A page sits at its number and is
   drawn by its distance from the journey, so the page that leaves and the page
   that arrives move as one and can turn around at any moment. */
const journey = S(0, () => drawBeats(), "ratio"),
  brush = S(1, () => drawLater(), "ratio"),
  greeting = S(1, () => drawBeats(), "ratio"),
  inPlay = new Set(),
  seat = new Map(), // stand-in positions while a jump skips pages
  lift = new Map(); // scroll the leaving page had
const seatOf = (n) => seat.get(n) ?? n;
const beatAt = (n) => seatOf(n) - journey.value;
const seen = (distance) => clamp(1 - Math.abs(distance) * 1.7);
function drawBeats() {
  for (const [i, b] of beats.entries()) {
    if (!inPlay.has(i)) continue;
    const d = beatAt(i),
      o = seen(d);
    put(b, {
      opacity: o,
      visibility: o > 0.01 || i === beat ? "visible" : "hidden",
      transform: reduced() ? "" : at2(d * 88, lift.get(i) || 0),
    });
  }
  // The words of the first page follow one another.
  greeters.forEach((n, i) => {
    const g = clamp(greeting.value * 1.36 - i * 0.12);
    put(n, { opacity: g, transform: g < 1 ? `translateY(${((1 - g) * 12).toFixed(2)}px)` : "" });
  });
  drawLater(); // the first page and the start page also move with the window
}
const greeters = [...beats[0].children].slice(1);
function landed() {
  for (const n of [...inPlay]) if (n !== beat) inPlay.delete(n);
  for (const [i, b] of beats.entries()) if (!inPlay.has(i)) b.hidden = true;
  seat.clear();
  lift.clear();
  journey.set(beat);
  stage.hidden = beat === 6;
  if (beat === 6) film.close();
  if (beat !== 6) clearViews();
  quiet();
}
function goBeat(n) {
  const old = beat,
    first = old < 0,
    col = part(".col");
  beat = n;
  if (old === 5) hovering = false;
  heard.close();
  // Going further than one page: the two pages involved become neighbors.
  if (first) journey.set(n);
  else if (Math.abs(n - seatOf(old)) > 1) {
    const by = n - Math.sign(n - old) - seatOf(old),
      speed = journey.velocity;
    for (const b of inPlay) seat.set(b, seatOf(b) + by);
    journey.set(journey.value + by);
    journey.to(journey.value, "step", speed);
  }
  seat.delete(n);
  for (const b of inPlay) if (b !== n && b !== old && seatOf(b) === n) inPlay.delete(b);
  inPlay.add(n);
  lift.delete(n);
  if (beats[old]) lift.set(old, -col.scrollTop);
  if (stage.hidden && n !== 6) {
    stage.hidden = false;
    stage.offsetWidth; // start its paper from clear
  }
  stage.classList.toggle("over", n === 6);
  document.body.classList.toggle("welcome", n === 0);
  document.body.classList.toggle("setting-up", n !== 6);
  $("bar").inert = n !== 6;
  sidebar.inert = n !== 6;
  for (const [i, b] of beats.entries()) {
    b.inert = n !== i;
    b.hidden = !inPlay.has(i);
    b.classList.toggle("cur", i === n);
  }
  welcome.stop();
  // Setup opens with the film, on the first launch and when it is replayed.
  const opening = !n && (first || old === 6) && !reduced();
  if (opening) greet();
  else if (n !== 6) {
    if (!film.on || film.playing) film.still();
    greeted();
    if (!n) welcome.play(Infinity, 2600);
    film.veil.to(n ? 1 : 0.62, "step");
  }
  const shown = n ? 1 : 0;
  first ? present.set(shown) : present.to(shown, "step");
  if (n !== 6) {
    // Focus needs a visible target, so show the page before its first frame.
    put(beats[n], { visibility: "visible" });
    const heading = beats[n].querySelector("h1") || beats[n].querySelector("button");
    if (!opening) heading.focus({ preventScroll: true });
    col.scrollTop = 0;
    if (reduced()) enter(beats[n]);
  }
  journey.to(n, "step").then((ok) => ok && landed());
  updateProgress();
  quiet();
  demo();
}
// The film, then the brush draws the mark in the evening sky and the words follow.
let settling = false,
  greetings = 0;
async function greet(again) {
  const mine = ++greetings,
    gone = () => mine !== greetings || beat;
  settling = true;
  beats[0].inert = true;
  if (again) {
    welcome.stop();
    brush.to(0, "step");
    greeting.to(0, "pane");
  } else {
    greeting.set(0);
    brush.set(0);
  }
  await film.play(again);
  if (gone()) return;
  film.veil.to(0.62, "brush");
  brush.to(1, "brush");
  while (brush.value < 0.4 && !gone()) await new Promise(requestAnimationFrame);
  if (gone()) return;
  beats[0].inert = false;
  part("[data-next]").focus({ preventScroll: true });
  await greeting.to(1, "arrive");
  if (gone()) return;
  settling = false;
  welcome.play(Infinity, 5000);
  quiet();
}
// Leaving early never leaves half a page behind.
function greeted() {
  greetings++;
  settling = false;
  brush.set(1);
  greeting.set(1);
}

/* What each page does while you read it. */
const loops = new Map();
const HOP = [0, 1, 2, 3, 2, 1, 0];
function hop(node, axis, step) {
  // hold on a tab, then glide to the next
  const frames = [];
  for (let i = 0; i < 6; i++)
    for (const [stop, offset] of [
      [HOP[i], i / 6],
      [HOP[i], (i + 0.58) / 6],
    ])
      frames.push({ transform: `translate${axis}(${stop * step}px)`, offset, easing: "cubic-bezier(.65,0,.35,1)" });
  frames.push({ transform: "none", offset: 1 });
  return node.animate(frames, { duration: 6600, iterations: Infinity });
}
function tuck(node, open, shut) {
  // open, close, rest, open again
  const at = (x, offset) => ({ transform: `translateX(${x}px)`, offset, easing: "cubic-bezier(.65,0,.35,1)" });
  return node.animate([at(open, 0), at(open, 0.34), at(shut, 0.44), at(shut, 0.86), at(open, 1)], {
    duration: 4400,
    iterations: Infinity,
  });
}
const quietly = {
  0: () => [bob($("mark").querySelector("img"), 2.4)],
  3: () =>
    [...beats[3].querySelectorAll(".mini")].flatMap((m) => {
      const side = m.dataset.loop === "tabs",
        step = side ? 22 : 50;
      return [
        hop(m.querySelector(".th"), side ? "Y" : "X", step),
        // The line inside the highlight is a second copy, clipped to it.
        hop(m.querySelector(".th b"), side ? "Y" : "X", -step),
      ];
    }),
  4: () => [
    part(".sheen").animate(
      [
        { transform: "translateX(-190%)", easing: "cubic-bezier(.45,0,.3,1)" },
        { transform: "translateX(190%)", offset: 0.3 },
        { transform: "translateX(190%)" },
      ],
      { duration: 5000, delay: 700, iterations: Infinity },
    ),
  ],
  5: () =>
    [...beats[5].querySelectorAll(".mini")].flatMap((m) => [
      tuck(m.querySelector(".bar"), 0, -46),
      ...(m.dataset.loop === "push" ? [tuck(m.querySelector(".pg"), 46, 0)] : []),
    ]),
};
let inkBob;
function bobInk() {
  const chosen = beat === 2 && !reduced() && beats[2].querySelector('[aria-checked="true"] .k');
  if (inkBob?.node === chosen) return;
  if (inkBob) unloop(inkBob.node, inkBob.run);
  inkBob = chosen ? { node: chosen, run: bob(chosen, 1.6) } : null;
}
// Play the loop of the page in view. Pause all of them when nobody looks.
function quiet() {
  film.breathe();
  if (settling && !beat) return;
  const watching = !document.hidden && document.hasFocus() && !reduced();
  if (!reduced()) {
    if (beat > 0 && beat < 6 && !loops.has("wave")) loops.set("wave", [bob(part(".bob"), 1.2)]);
    if (quietly[beat] && !loops.has(beat)) loops.set(beat, quietly[beat]());
  }
  bobInk();
  if (inkBob) watching ? inkBob.run.play() : inkBob.run.pause();
  for (const [key, list] of loops) {
    const used = key === "wave" ? beat > 0 && beat < 6 : inPlay.has(key);
    if (!used || reduced()) {
      for (const a of list) a.cancel();
      loops.delete(key);
      continue;
    }
    const run = watching && (key === "wave" || key === beat);
    for (const a of list) run ? a.play() : a.pause();
  }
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
  if (k === "theme") bobInk();
  send({ preferences: prefs });
}
stage.addEventListener("click", (e) => {
  const b = e.target.closest("button");
  if (!b) return;
  if (b.hasAttribute("data-next")) step(1);
  if (b.hasAttribute("data-back")) step(-1);
  if (b.hasAttribute("data-skip")) finishSetup(true);
  if (b.hasAttribute("data-film")) greet(true);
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
  page.kind = "start";
  page.stop = () => sign.stop();
  sign.play(2, 1400);
  return page;
}
function syncMotion() {
  if (document.hidden || reduced()) {
    welcome.stop();
    sign2.stop();
    for (const view of views) view.page?.stop?.();
  } else if (!beat && welcome.idle && !settling) welcome.play(Infinity, 2600);
  if (beat >= 0) quiet();
}
document.addEventListener("visibilitychange", syncMotion);
addEventListener("focus", syncMotion);
addEventListener("blur", syncMotion);
matchMedia("(prefers-reduced-motion: reduce)").addEventListener("change", syncMotion);
// The setup preview is inert, so read the rail hit area from the window.
document.addEventListener("pointermove", (e) => {
  if (beat !== 5) return;
  // The demo can slide open under a resting pointer. Only the rail counts then.
  const edge = demonstrating ? RAIL : strip.side,
    inside = e.clientY >= main.y && e.clientX <= edge;
  if (inside !== hovering) {
    hovering = inside;
    updateWidth();
  }
});
