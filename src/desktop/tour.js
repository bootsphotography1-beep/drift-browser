/* The tour of a first start. One painting (stroke.js) lies behind all of it, and
   the frame never moves: a heading, one choice, and the way back and on, always
   in the same place. Next lets the brush run ahead and the view follows it.

   What is asked is what has no good answer yet: what to bring along, which sides
   of a life to keep apart, and the light. Everything else waits in Settings. */
const FONTS = {
  work: { face: "Work Sans" },
  book: { face: "Literata" },
  pencil: { face: "Klee One" },
};

/* The faces of the headings are in the page, but WebKit reads one only when words
   first need it. They are asked for early and waited for, though never for long. */
let faces;
function typefaces() {
  const wanted = [["40px Junicode", "floe"], ["italic 40px Junicode", "floe"]];
  faces ||= Promise.all(wanted.map(([font, words]) => document.fonts.load(font, words))).catch(() => {});
  return Promise.race([faces, new Promise((done) => setTimeout(done, 600))]);
}

const tour = (() => {
  // Milliseconds. The brush is ahead of the view, and words are there long before both.
  const LEAD = 1400,
    FOLLOW = 1750,
    LIGHT = 1500,
    OPENING = 2600,
    RING = 1500,
    PARTING = 1700,
    OUT = 200,
    IN = 420;
  const NARROW = "(max-width: 900px)"; // as in tour.css
  const FRAME_MS = 33; // while only the ice drifts
  const MIDDLE = 1.08; // where the painting has its middle, in a window of 16:10
  const boxes = ["rust", "moss", "indigo", "amber", "teal", "plum"];
  const ideas = ["Work", "School"];

  let node = null,
    col,
    canvas,
    art = null,
    pages = [],
    PAGES = [],
    at = 0,
    shown = false,
    going = false,
    leave = null, // takes the painting away at once, while it is still coming apart
    // what was picked
    source = -1, // the browser to bring things from, or none
    brought = null, // the one that has been brought
    asked = null, // the one that is being brought
    sides = [], // the containers on offer: name, color, whether it is there or wanted
    demo = "", // "", asked, safari, sheet or done
    turned = 0;

  /* ---------- the painting ---------- */
  const paint = batch(draw),
    curve = (v) => floeCurve.make(v, paint),
    [cam, tip, dusk, ring, gone, bloom, parted] = [0, -0.4, 0, 0, 0, 0, 0].map(curve),
    lines = [1, 1, 1].map(curve);
  let place = { view: [0, 0, 1], focus: [MIDDLE, 0.78], quiet: [0, 0, 0.5, 1] },
    detail = 1, // less on a computer that cannot keep up
    clock = 0,
    last = 0,
    timer = 0,
    raf = 0,
    slow = 0;

  const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  // A color on its way from the one of the day to the one of the night.
  const between = (light, dark) => rgb(light).map((v, i) => mix(v, rgb(dark)[i], dusk.value));
  const boxColor = (i) => {
    const { light, dark } = COLORS[sides[i]?.color] || COLORS.indigo;
    return between(light, dark);
  };
  function draw() {
    if (!art || !shown) return;
    const { light, dark } = THEMES[prefs.theme];
    art.paint({
      ...place,
      cam: cam.value + MIDDLE - place.focus[0],
      tip: tip.value + MIDDLE,
      time: clock,
      dusk: dusk.value,
      ring: ring.value,
      gone: gone.value,
      bloom: bloom.value,
      parted: parted.value - 1,
      shown: lines.map((l) => l.value),
      paper: between(light.canvas, dark.canvas),
      ink: between(light.ink, dark.mark),
      first: boxColor(0),
      second: boxColor(1),
      third: boxColor(2),
      seed: 4,
    });
  }
  const moving = () => [cam, tip, dusk, ring, gone, bloom, parted, ...lines].some((s) => s.moving);
  // The ice drifts while somebody looks at it. In between the page sleeps.
  function drift() {
    clearTimeout(timer);
    cancelAnimationFrame(raf);
    timer = raf = 0;
    last = performance.now();
    if (!art || !shown || reduced() || document.hidden || !document.hasFocus()) return;
    timer = setTimeout(() => (raf = requestAnimationFrame(tick)), FRAME_MS - 10);
  }
  function tick(now) {
    const dt = now - last;
    clock += Math.min(80, dt) / 1000;
    // Several late frames in a row, and the painting gets by with fewer pixels.
    slow = dt > 58 ? slow + 1 : Math.max(0, slow - 0.25);
    if (slow > 8 && detail > 0.5) {
      detail *= 0.75;
      slow = 0;
      measure();
    }
    if (!moving()) paint();
    drift();
  }
  /* The words stand on bare paper and the painting begins where they end: beside
     them, or above them where a window is narrow. */
  function measure() {
    if (!node) return;
    const W = innerWidth,
      H = innerHeight,
      r = col.getBoundingClientRect(),
      narrow = matchMedia(NARROW).matches,
      dpr = Math.min(devicePixelRatio || 1, 2, Math.sqrt(3.4e6 / (W * H))) * detail,
      tall = narrow ? Math.max(200, r.top + 60) : H,
      base = H - tall;
    if (canvas.width !== Math.round(W * dpr) || canvas.height !== Math.round(H * dpr)) {
      canvas.width = Math.round(W * dpr);
      canvas.height = Math.round(H * dpr);
    }
    const from = narrow ? 0 : r.right,
      middle = (from + W) / 2 / tall;
    place = {
      view: [0, base * dpr, tall * dpr],
      focus: narrow ? [middle, W / tall] : [middle, Math.max(0.3, (W - from) / 2 / tall + 0.16)],
      quiet: narrow ? [-9, -1, W / tall + 1, 0.1] : [r.right / tall, (H - r.bottom) / tall + 0.03, r.right / tall, (H - r.top) / tall],
    };
    node.style.setProperty("--art-x", middle * tall + "px");
    node.style.setProperty("--art-h", tall + "px");
    paint();
  }
  function hang() {
    art = strokeArt.make(canvas);
    node.classList.toggle("plain", !art);
  }
  const light = () => {
    const to = +isNight();
    if (!shown) return;
    reduced() ? dusk.set(to) : dusk.to(to, LIGHT);
    paint();
  };

  // Words that are there change as all words of floe do. The first ones just stand there.
  const change = (n, words) => (n.textContent ? reword(n, words) : n.textContent !== words && (n.textContent = words));

  /* ---------- the pages ---------- */
  const say = (id, one, two) =>
    `<h1 id="say-${id}"><span>${one}</span> <span class="two">${two}</span></h1>`;
  const about = (words) => `<p class="about">${words}</p>`;
  // Every row has three columns: a picture, the words, and a mark.
  const cells = (pic, name, more) =>
    `<span class="pic">${pic}</span><span class="says"><b></b><small></small></span>${I.check}`
      .replace("<b></b>", `<b>${name}</b>`)
      .replace("<small></small>", `<small>${more}</small>`);
  // Names come from other programs, so they are put in as text.
  const named = (row, name, more) => {
    row.querySelector("b").textContent = name;
    row.querySelector("small").textContent = more;
    return row;
  };
  const sun = (kind) => `<i class="sun ${kind}"></i>`;
  const LIGHTS = [
    ["light", "Dawn", "Light, all day"],
    ["dark", "Sunset", "Dark, all day"],
    ["system", "With the day", "Follows this computer"],
  ];
  // Who asks for the passkey here, and how it goes.
  const native = () => !state.mac || state.passkeys === "authorized";
  const who = () => (state.mac ? "your Mac" : "Windows Hello");
  const ways = () =>
    native()
      ? [
          ["Press the passkey button", "On any site that has one"],
          [state.mac ? "Your Mac asks" : "Windows Hello asks", state.mac ? "The way you unlock it" : "For your face, finger or PIN"],
          ["You’re back on the page", "Signed in, no password typed"],
        ]
      : [
          ["Press Sign in with Safari", "It hangs under the sign-in field"],
          ["Safari opens a small window", "Your passkeys are in there"],
          ["Bring the sign-in back", "Only that one site comes along"],
        ];
  const questions = () => [
    {
      id: "welcome",
      say: ["Welcome to floe.", "A calm place to browse."],
      pick: () => `<div id="about-floe">${about("Four short steps. Follow the stroke.")} ${about("You can change every answer later in Settings.")}</div>`,
    },
    {
      id: "import",
      say: ["Bring your things.", "Or start on blank paper."],
      pick: () => '<div class="rows from" role="radiogroup" aria-labelledby="say-import"></div><p class="heard" role="status"></p>',
    },
    ...(state.containers
      ? [
          {
            id: "containers",
            say: ["Keep your lives apart.", "Tabs and sign-ins never mix."],
            pick: () => '<div class="rows sides" role="group" aria-labelledby="say-containers"></div>',
          },
        ]
      : []),
    {
      id: "light",
      say: ["Pick your light.", "Dawn, or sunset."],
      pick: () =>
        `<div class="rows one" role="radiogroup" aria-labelledby="say-light" style="--n:3">${LIGHTS.map(([v, name, more]) =>
          radio("appearance", v, cells(sun(v), name, more), "opt", `${name}. ${more}`),
        ).join("")}</div>`,
    },
    {
      id: "signin",
      say: native() ? ["Sign in without a password.", `Ask ${who()}.`] : ["Sign in with Safari.", "Then come straight back."],
      pick: () =>
        `<ol class="rows ways">${ways()
          .map(([name, more], i) => `<li class="opt">${cells(`<i class="no">${i + 1}</i>`, name, more)}</li>`)
          .join("")}</ol><div class="try"><button type="button" class="txt play"><span>Try the demo</span></button><span class="heard" role="status"></span></div>`,
    },
  ];
  const DASH = "M2 7.4C9 4.6 19 4.2 28 5.6C29.6 5.9 29.4 7.6 27.8 7.8C19 8.8 10 8.6 3 9.4C1 9.6 .6 8 2 7.4Z";
  const stage = () => `<div class="stand" data-for="containers" inert><div class="mini" aria-label="Demo: two containers side by side" role="group">
      <div class="names" role="tablist" aria-label="Containers"></div><div class="lane"></div></div>
      <p class="hint" aria-hidden="true">Swipe it</p></div>
    <div class="stand" data-for="signin" inert><div class="mini visit" aria-hidden="true"><div class="crumb"><i></i><span>example.com</span></div>
      <div class="door"><b class="hello">Welcome back</b><span class="box">ada@example.com</span><span class="press"></span></div>
      <div class="inside"><svg viewBox="0 0 24 24"><path pathLength="1" d="M4.6 12.8C6.4 14.2 8 16 9.4 18.2C11.8 12.6 15.2 8.2 20 4.8"/></svg><b>You’re in</b></div></div>
      <div class="dim"></div>
      <div class="sheet" role="dialog" aria-modal="true" aria-labelledby="sheet-demo sheet-name" aria-describedby="sheet-about" hidden>
        <span class="demo" id="sheet-demo">Demo</span>${glyph("key-round").outerHTML}<b id="sheet-name"></b><p id="sheet-about"></p>
        <div class="acts"><button type="button" class="no">Cancel</button><button type="button" class="yes">Continue</button></div></div></div>`;

  const one = (s) => node.querySelector(s);
  const page = (id) => pages[PAGES.findIndex((p) => p.id === id)];
  const on = (id) => PAGES[at]?.id === id;

  function build() {
    PAGES = questions();
    node = el(`<div id="tour" role="dialog" aria-modal="true" aria-label="Welcome to floe" aria-describedby="about-floe" tabindex="-1">
      <canvas aria-hidden="true"></canvas><svg class="streak" aria-hidden="true" viewBox="0 0 100 20" preserveAspectRatio="none"><path d="M0 11C20 6 34 13 52 10S82 7 100 11L100 13C80 10 66 14 50 13S18 11 0 14Z"/></svg>
      <div class="hold"></div>
      <div class="col">${PAGES.map(
        // The answers carry the question already. Where there are none, the step does.
        (p, i) => `<section class="pg" data-page="${p.id}" role="group" aria-label="Step ${i + 1} of ${PAGES.length}${p.id === "signin" ? `. ${p.say.join(" ")}` : ""}">${say(p.id, ...p.say)}<div class="pick">${p.pick()}</div></section>`,
      ).join("")}
        <footer><button type="button" class="txt back"><span></span></button><span class="steps" role="img">${PAGES.map(
          () => `<svg viewBox="0 0 30 12" aria-hidden="true"><path d="${DASH}"/></svg>`,
        ).join("")}</span><button type="button" class="btn next"><span></span><kbd>Enter</kbd></button></footer></div>
      ${stage()}</div>`);
    canvas = one("canvas");
    col = one(".col");
    pages = [...node.querySelectorAll(".pg")];
    one(".hold").onmousedown = $("top-drag").onmousedown;
    one(".back").onclick = () => (at ? turn(at - 1) : finish(true));
    one(".next").onclick = forward;
    const own = canvas; // a tour that is over hears of its context later
    own.addEventListener("webglcontextlost", (e) => {
      if (own !== canvas) return;
      e.preventDefault();
      art = null;
      node.classList.add("plain");
    });
    own.addEventListener("webglcontextrestored", () => own === canvas && (hang(), measure(), drift()));
    wireChoices(node);
    wireRows();
    wireSwipe();
    wireSheet();
    // A press beside the open sheet doesn't take the keyboard out of it.
    node.addEventListener("pointerdown", () => node.classList.remove("keys"));
    node.addEventListener("mousedown", (e) => demo === "sheet" && !sheet().contains(e.target) && e.preventDefault());
    node.addEventListener("keydown", (e) => {
      if (e.isComposing || e.altKey || e.ctrlKey || e.metaKey) return;
      node.classList.add("keys");
      if (e.key === "Tab") return trap(e);
      // Enter goes on from an answer. On any other button it presses that.
      if (e.key === "Enter" && (!e.target.closest("button") || e.target.closest(".rows"))) {
        e.preventDefault();
        if (!sheet().contains(e.target)) forward();
      }
    });
  }
  // The keyboard stays in the tour, and in the sheet while that is open.
  function trap(e) {
    const within = demo === "sheet" ? sheet() : node,
      all = [...within.querySelectorAll("button:not(:disabled),input")].filter((b) => b.tabIndex >= 0 && !b.closest("[inert],[hidden]") && b.checkVisibility({ visibilityProperty: true })),
      i = all.indexOf(document.activeElement),
      to = e.shiftKey ? (i <= 0 ? all.at(-1) : null) : i === all.length - 1 || !within.contains(document.activeElement) ? all[0] : null;
    if (!to) return;
    e.preventDefault();
    to.focus();
  }

  /* ---------- rows ---------- */
  function wireRows() {
    const from = one(".from"),
      box = one(".sides");
    from.addEventListener("click", (e) => {
      const b = e.target.closest("[data-from]");
      if (b) pickSource(+b.dataset.from);
    });
    from.addEventListener("keydown", (e) => {
      if (!e.key.startsWith("Arrow")) return;
      e.preventDefault();
      const all = [...from.children].filter((b) => !b.disabled),
        next = (all.findIndex((b) => +b.dataset.from === source) + (/Right|Down/.test(e.key) ? 1 : -1) + all.length) % all.length;
      pickSource(+all[next].dataset.from);
      const to = from.querySelector("[aria-checked=true]");
      to.focus({ preventScroll: true });
      to.scrollIntoView({ block: "nearest" });
    });
    box?.addEventListener("click", (e) => {
      const i = [...box.children].indexOf(e.target.closest("[role=checkbox]"));
      if (i < 0 || sides[i].there) return;
      settle();
      const seen = wanted[Math.round(swipe.target)];
      sides[i].wanted = !sides[i].wanted;
      showSides();
      // The same window stays in view, though it may have another number now.
      swipe.set(Math.max(0, wanted.indexOf(seen)));
      if (sides[i].wanted) show_(i);
    });
    box?.addEventListener("keydown", (e) => {
      if (!/^Arrow(Up|Down)$/.test(e.key)) return;
      e.preventDefault();
      const all = [...box.children],
        i = all.indexOf(document.activeElement);
      all[(i + (e.key === "ArrowDown" ? 1 : -1) + all.length) % all.length].focus();
    });
  }
  function pickSource(i) {
    if (importPanel.busy) return;
    source = i;
    told("import", "");
    showSources();
    label();
  }
  function showSources() {
    const list = one(".from");
    if (!list) return;
    const profiles = importPanel.profiles;
    if (list.of !== profiles) fillSources(list, profiles);
    if (source >= profiles.length) source = -1;
    [...list.children].forEach((b, i) => {
      b.setAttribute("aria-checked", i === source + 1);
      b.tabIndex = i === source + 1 ? 0 : -1;
      b.disabled = i > 0 && !(profiles[i - 1].bookmarks || profiles[i - 1].history);
    });
    list.style.setProperty("--n", list.children.length);
    list.style.setProperty("--i", source + 1);
  }
  function fillSources(list, profiles) {
    list.of = profiles;
    const row = (i, pic, name, more) =>
      named(el(`<button type="button" role="radio" class="opt" data-from="${i}">${cells(pic, "", "")}</button>`), name, more);
    const many = (n, word, words) => `${n.toLocaleString()} ${n === 1 ? word : words}`;
    const held = list.contains(document.activeElement);
    list.replaceChildren(
      row(-1, glyph("pencil").outerHTML, "Start fresh", "Nothing is brought along"),
      ...profiles.map((p, i) => {
        const has = [
          p.bookmarks && many(p.bookmark_count, "bookmark", "bookmarks"),
          p.history && many(p.history_count, "visit", "visits"),
        ].filter(Boolean);
        return row(i, glyph("globe").outerHTML, p.label, has.join(", ") || "Can’t be read right now");
      }),
    );
    if (held) (list.children[source + 1] || list.firstChild).focus({ preventScroll: true });
  }
  // What the panel in Settings hears about the other browsers, the tour hears too.
  function heard(kind, message, well) {
    if (!node) return;
    if (kind === "profiles") showSources();
    if (kind === "done" && asked !== null) {
      if (well) brought = asked;
      asked = null;
      told("import", message || "That didn’t work. Try again, or start fresh.");
    }
    label();
  }
  const told = (id, words) => {
    const n = page(id)?.querySelector(".heard");
    if (n) reword(n, words);
  };

  /* Up to three sides, one for each line of the stroke. Those that exist already
     come first and stay. */
  function gather() {
    sides = state.spaces.slice(0, 3).map(([, name, color]) => ({ name, color, there: true, wanted: true }));
    // Who plays the tour again has had this question, and only what they pick is added.
    const first = !state.prefs.onboarded && state.spaces.length === 1;
    for (const name of ideas) {
      if (sides.length > 2 || state.spaces.some((s) => s[1].toLowerCase() === name.toLowerCase())) continue;
      const color = boxes.find((c) => !sides.some((s) => s.color === c));
      sides.push({ name, color, there: false, wanted: first && name === "Work" });
    }
  }
  function showSides() {
    const box = one(".sides");
    if (!box) return;
    if (!box.children.length)
      box.append(
        ...sides.map((s) =>
          named(
            el(`<button type="button" role="checkbox" class="opt"${s.there ? ' aria-disabled="true"' : ""}>${cells(dab(`var(--box-${s.color})`), "", "")}</button>`),
            s.name,
            { Personal: "Home, friends, everything else", Work: "Its own tabs, its own sign-ins", School: "Courses, notes and deadlines" }[s.name] || "Already yours",
          ),
        ),
      );
    [...box.children].forEach((b, i) => {
      b.setAttribute("aria-checked", sides[i].wanted);
      lines[i][reduced() ? "set" : "to"](+sides[i].wanted, 700);
    });
    fillMini();
  }

  /* ---------- the small window that is swiped ---------- */
  const TABS = {
    Personal: ["Morning paper", "Miso soup, two ways", "Trains on Friday"],
    Work: ["Team notes", "Plan for spring", "Invoices"],
    School: ["Reading list", "Lab report", "Timetable"],
  };
  let wanted = []; // the numbers of the sides it shows
  function fillMini() {
    const names = one(".names"),
      lane = one(".lane");
    wanted = sides.map((s, i) => (s.wanted ? i : -1)).filter((i) => i >= 0);
    names.replaceChildren(
      ...wanted.map((i) => {
        const b = el(`<button type="button" role="tab">${dab(`var(--box-${sides[i].color})`)}<span></span></button>`);
        b.lastChild.textContent = sides[i].name;
        b.onclick = () => (settle(), show_(i));
        return b;
      }),
    );
    lane.replaceChildren(
      ...wanted.map((i) => {
        const n = el(`<div class="space" style="--box:var(--box-${sides[i].color})"><div class="tabs">${'<span><i></i><em></em></span>'.repeat(3)}</div><div class="sheet_"><b></b><i></i><i></i><i></i></div></div>`),
          tabs = TABS[sides[i].name] || ["New tab", "Somewhere nice", "One for later"];
        n.querySelectorAll("em").forEach((e, k) => (e.textContent = tabs[k]));
        n.querySelector("b").textContent = tabs[0];
        return n;
      }),
    );
    one(".hint").style.visibility = wanted.length > 1 ? "" : "hidden";
    slide();
  }
  const swipe = floeCurve.make(0, () => slide());
  function slide() {
    if (!node) return;
    const lane = one(".lane");
    if (!wanted.length || !lane) return;
    lane.style.transform = `translateX(${(-100 * swipe.value).toFixed(3)}%)`;
    const now = Math.round(clamp(swipe.target, 0, wanted.length - 1));
    [...one(".names").children].forEach((b, k) => {
      b.setAttribute("aria-selected", k === now);
      b.tabIndex = k === now ? 0 : -1;
    });
    [...lane.children].forEach((n, k) => (n.inert = k !== now));
    // The line of this side thickens as its window comes in.
    const a = clamp(Math.floor(swipe.value), 0, wanted.length - 1),
      b = Math.min(a + 1, wanted.length - 1);
    parted.set(mix(wanted[a], wanted[b], clamp(swipe.value - a)));
  }
  function show_(i) {
    const k = wanted.indexOf(i);
    if (k >= 0) swipe.to(k, 420);
  }
  let shows = 0; // once by itself, until a hand takes over
  function settle() {
    clearTimeout(shows);
    shows = 0;
  }
  function present() {
    settle();
    if (reduced() || wanted.length < 2) return;
    shows = setTimeout(() => {
      swipe.to(1, 620);
      shows = setTimeout(() => swipe.to(0, 620), 1700);
    }, FOLLOW - 300);
  }
  function wireSwipe() {
    const mini = one(".mini"),
      lane = one(".lane");
    let grip = null,
      wheel = 0,
      quiet = 0;
    const wide = () => lane.offsetWidth || 1,
      held = (p) => {
        const end = wanted.length - 1;
        return p < 0 ? -floeMotion.rubber(-p * wide(), wide()) / wide() : p > end ? end + floeMotion.rubber((p - end) * wide(), wide()) / wide() : p;
      };
    mini.addEventListener("pointerdown", (e) => {
      if (e.button || wanted.length < 2) return;
      settle();
      grip = { id: e.pointerId, x: e.clientX, from: swipe.value, was: [[e.timeStamp, e.clientX]], on: false };
    });
    mini.addEventListener("pointermove", (e) => {
      if (!grip || e.pointerId !== grip.id) return;
      if (!grip.on && Math.abs(e.clientX - grip.x) < 6) return;
      if (!grip.on) {
        grip.on = true;
        grip.x = e.clientX;
        mini.setPointerCapture(e.pointerId);
        mini.classList.add("held");
      }
      grip.was = [...grip.was, [e.timeStamp, e.clientX]].slice(-5);
      swipe.set(held(grip.from - (e.clientX - grip.x) / wide()));
    });
    const drop = (e) => {
      if (!grip || e.pointerId !== grip.id) return;
      const { was, on: moved } = grip;
      grip = null;
      mini.classList.remove("held");
      if (!moved) return;
      const [[t0, x0], [t1, x1]] = [was[0], was.at(-1)],
        speed = e.timeStamp - t1 > 80 ? 0 : (-(x1 - x0) / Math.max(1, t1 - t0)) * 1000;
      swipe.to(clamp(Math.round(swipe.value + clamp(floeMotion.project(speed) / wide(), -0.6, 0.6)), 0, wanted.length - 1), 320);
    };
    for (const kind of ["pointerup", "pointercancel"]) mini.addEventListener(kind, drop);
    mini.addEventListener(
      "wheel",
      (e) => {
        if (Math.abs(e.deltaX) <= Math.abs(e.deltaY) || wanted.length < 2) return;
        e.preventDefault();
        settle();
        clearTimeout(quiet);
        quiet = setTimeout(() => (wheel = 0), 140);
        // One stroke of the trackpad is one side, however long it coasts.
        if (wheel === Infinity) return;
        wheel += e.deltaX;
        if (Math.abs(wheel) < 40) return;
        swipe.to(clamp(Math.round(swipe.target) + Math.sign(wheel), 0, wanted.length - 1), 420);
        wheel = Infinity;
      },
      { passive: false },
    );
    one(".names").addEventListener("keydown", (e) => {
      if (!/^Arrow(Left|Right)$/.test(e.key)) return;
      e.preventDefault();
      settle();
      const k = clamp(Math.round(swipe.target) + (e.key === "ArrowRight" ? 1 : -1), 0, wanted.length - 1);
      swipe.to(k, 420);
      one(".names").children[k].focus();
    });
  }

  /* ---------- the sign-in ---------- */
  /* On a Mac the window is the real one of Safari, on a page that floe keeps for
     this (demo.rs), so nothing of the system has to be drawn. Elsewhere, and where
     macOS has none to give, it is a sheet of floe that says it is a demo. floe
     never draws anything that asks for a face, a finger or a PIN. */
  const sheet = () => one(".sheet");
  function wireSheet() {
    one(".play").onclick = play;
    one(".press").onclick = play;
    one(".press").textContent = native() ? "Sign in with a passkey" : "Sign in with Safari";
    sheet().classList.toggle("mac", state.mac);
    one("#sheet-name").textContent = native() ? (state.mac ? "Sign in with a passkey" : "Sign in with Windows Hello") : "Sign in with Safari";
    one("#sheet-about").textContent = native()
      ? `Here ${who()} would ask for you, and example.com would let you in. Nobody is asked and nothing is signed in.`
      : "Here Safari would open example.com in a small window. Nothing is opened and nothing is signed in.";
    sheet().querySelector(".yes").onclick = () => close(true);
    sheet().querySelector(".no").onclick = () => close(false);
    sheet().addEventListener("keydown", (e) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      close(false);
    });
  }
  function mark(step) {
    const list = one(".ways");
    [...list.children].forEach((li, i) => {
      li.classList.toggle("on", i === step);
      li.classList.toggle("been", step > i || demo === "done");
      i === step ? li.setAttribute("aria-current", "step") : li.removeAttribute("aria-current");
    });
    list.style.setProperty("--n", 3);
    list.style.setProperty("--i", step);
  }
  function play() {
    if (!shown || going || demo === "asked" || demo === "sheet" || demo === "safari") return;
    ring.set(0);
    one(".visit").classList.remove("done");
    demo = "asked";
    mark(1);
    told("signin", "");
    if (state.mac && !native()) return send("signInDemo");
    lift();
  }
  // The page goes dim, and the sheet rises where the button was pressed.
  function lift() {
    demo = "sheet";
    const n = sheet();
    n.hidden = false;
    n.closest(".stand").classList.add("now");
    col.inert = true;
    one(".dim").classList.add("on");
    n.getAnimations().forEach((a) => a.cancel());
    n.animate(
      reduced() ? { opacity: [0, 1] } : [{ opacity: 0, transform: "translate(-50%,-44%) scale(.96)" }, { opacity: 1, transform: "translate(-50%,-50%)" }],
      reduced() ? FADE : { duration: 320, easing: floeCurve.CSS },
    );
    n.querySelector(".yes").focus({ preventScroll: true });
  }
  function close(through) {
    if (demo !== "sheet") return;
    const n = sheet();
    one(".dim").classList.remove("on");
    n.animate(
      reduced() ? { opacity: [1, 0] } : [{ opacity: 1 }, { opacity: 0, transform: "translate(-50%,-47%) scale(.98)" }],
      { ...(reduced() ? FADE : { duration: 200, easing: floeCurve.CSS }), fill: "forwards" },
    ).onfinish = () => demo !== "sheet" && (n.hidden = true);
    home(through);
  }
  function home(through) {
    demo = through ? "done" : "";
    col.inert = false;
    mark(through ? 2 : 0);
    one(".visit").classList.toggle("done", through);
    told("signin", through ? "That’s all there is to it." : "");
    change(one(".play").firstChild, through ? "Play it again" : "Try the demo");
    if (through) reduced() ? ring.set(1) : ring.to(1, RING);
    if (on("signin") && shown) (through ? one(".next") : one(".play")).focus({ preventScroll: true });
  }
  // The host says what became of the window: it opened, it has closed, or there is none.
  window.signInDemo = (now) => {
    if (!node || !shown) return;
    if (now === "open" && demo === "asked") {
      demo = "safari";
      told("signin", "Finish in Safari’s window, or close it.");
    } else if (now === "none" && demo === "asked") lift();
    else if (now === "shut" && (demo === "safari" || demo === "asked")) home(true);
  };

  /* ---------- from one page to the next ---------- */
  function forward() {
    if (going || !shown || demo === "sheet") return;
    if (on("import") && source >= 0 && brought !== source) {
      if (importPanel.busy) return;
      if (!importPanel.bring(source)) return;
      asked = source;
      told("import", "Bringing your things over…");
      return label();
    }
    at === pages.length - 1 ? finish() : turn(at + 1);
  }
  function label() {
    if (!node) return;
    const next = one(".next"),
      first = next.firstChild,
      busy = on("import") && importPanel.busy,
      word = at === 0 ? "Begin" : on("import") && busy ? "Importing" : on("import") && source >= 0 && brought !== source ? "Import" : at === pages.length - 1 ? "Open floe" : "Next";
    change(first, word);
    next.setAttribute("aria-disabled", busy);
    change(one(".back").firstChild, at ? "Back" : "Skip the tour");
    const steps = one(".steps");
    steps.setAttribute("aria-label", `Step ${at + 1} of ${pages.length}`);
    [...steps.children].forEach((d, i) => d.classList.toggle("on", i <= at));
  }
  // How far the brush gets while page i is open.
  const reach = (i) => scene_(i) * strokeArt.STEP + (PAGES[i].id === "signin" ? -0.12 : 0.44);
  // The painting has five places, also when a page is left out.
  const scene_ = (i) => ["welcome", "import", "containers", "light", "signin"].indexOf(PAGES[i].id);
  const first = (p) => p.querySelector("[aria-checked=true][role=radio],[role=radio][tabindex='0'],[role=checkbox],.play");

  function turn(to) {
    if (going || to < 0 || to >= pages.length || to === at) return;
    if (demo === "sheet") close(false);
    const mine = ++turned,
      from = pages[at],
      next = pages[to],
      calm = reduced();
    at = to;
    settle();
    if (on("import") && !importPanel.profiles.length) importPanel.detect();
    if (on("containers")) present();
    // The words change first. Nobody waits for the painting.
    for (const p of pages) p.inert = p !== next;
    const seen = +getComputedStyle(from).opacity,
      out = calm ? 0 : OUT;
    for (const p of pages) {
      for (const a of p.getAnimations()) a.cancel();
      p.style.visibility = p === next || p === from ? "visible" : "hidden";
    }
    if (from !== next)
      from.animate({ opacity: [seen, 0] }, { duration: out, easing: floeCurve.CSS, fill: "forwards" }).onfinish = () => {
        if (mine === turned) from.style.visibility = "hidden";
      };
    next.animate({ opacity: [0, 1] }, { duration: calm ? FADE.duration : IN, delay: out, easing: floeCurve.CSS, fill: "backwards" });
    stand();
    label();
    travel(calm);
    (first(next) || one(".next")).focus({ preventScroll: true });
  }
  function travel(calm) {
    const x = scene_(at) * strokeArt.STEP;
    if (calm) {
      cam.set(x);
      tip.set(reach(at));
      canvas.animate({ opacity: [0, 1] }, FADE);
    } else {
      tip.to(reach(at), LEAD);
      cam.to(x, FOLLOW);
    }
    if (!on("signin") && ring.target) calm ? ring.set(0) : ring.to(0, 500);
  }
  function stand() {
    for (const n of node.querySelectorAll(".stand")) {
      const here = n.dataset.for === PAGES[at].id;
      n.inert = !here;
      n.classList.toggle("on", here);
      n.classList.remove("now");
    }
  }

  /* ---------- coming and going ---------- */
  function show() {
    leave?.();
    if (shown) return;
    if (!node) build();
    document.body.append(node);
    shown = true;
    going = false;
    at = 0;
    source = -1;
    brought = asked = null;
    demo = "";
    hang();
    gather();
    showSources();
    showSides();
    updateChoices();
    mark(0);
    label();
    pages.forEach((p, i) => {
      p.inert = !!i;
      p.style.visibility = i ? "hidden" : "visible";
    });
    stand();
    dusk.set(+isNight());
    gone.set(0);
    ring.set(0);
    swipe.set(0);
    cam.set(0);
    measure();
    if (reduced() || !art) {
      tip.set(reach(0));
      bloom.set(1);
    } else {
      tip.set(-0.62);
      bloom.set(0);
      tip.to(reach(0), OPENING);
      setTimeout(() => shown && bloom.to(1, OPENING), 500);
    }
    importPanel.setup(heard);
    drift();
    // A typeface that arrives late would drop into the middle of the first line.
    const mine = node;
    col.style.opacity = 0;
    one(".next").focus({ preventScroll: true });
    typefaces().then(() => {
      if (node !== mine) return;
      col.style.opacity = "";
      col.animate({ opacity: [0, 1] }, reduced() ? FADE : { duration: 700, delay: 350, easing: floeCurve.CSS, fill: "backwards" });
    });
  }
  function finish(skipped) {
    if (going || !shown) return;
    going = true;
    const fresh = skipped ? [] : sides.filter((s) => s.wanted && !s.there).map((s) => [s.name, s.color]);
    if (fresh.length) send({ seedContainers: fresh });
    send({ preferences: { ...prefs, appearance: prefs.appearance || "system", onboarded: true } });
  }
  // The new tab is there already. The painting over it comes apart like dry ink.
  function hide() {
    if (!shown || !node || leave) return;
    importPanel.leaveSetup();
    settle();
    const old = node,
      canvas_ = canvas,
      painting = art,
      // A page that was open is back at once, and nothing can lie over it.
      whole = art && !reduced() && going && active().url === "about:blank";
    old.inert = true;
    old.classList.add("leaving");
    if (old.contains(document.activeElement)) document.activeElement.blur();
    const away = (leave = () => {
      if (leave !== away) return;
      leave = null;
      shown = false;
      cancelAnimationFrame(raf);
      clearTimeout(timer);
      node = canvas = col = art = null;
      pages = [];
      painting?.drop();
      canvas_.width = canvas_.height = 0;
      old.remove();
    });
    if (!whole) return void (old.animate({ opacity: [1, 0] }, { ...FADE, fill: "forwards" }).onfinish = away);
    for (const n of old.querySelectorAll(".col,.stand,.hold")) n.animate({ opacity: 0 }, { duration: 240, easing: floeCurve.CSS, fill: "forwards" });
    gone.to(1, PARTING).then(away);
  }

  addEventListener("resize", () => shown && measure());
  addEventListener("focus", drift);
  document.addEventListener("visibilitychange", drift);

  return {
    show,
    hide,
    turn,
    light,
    get node() {
      return node;
    },
    get at() {
      return at;
    },
    get page() {
      return PAGES[at]?.id;
    },
    // Tests wait until neither the words nor the painting are on their way.
    get resting() {
      return !!node && !moving() && !swipe.moving && !node.getAnimations({ subtree: true }).some((a) => a.playState === "running" && a.effect.getTiming().iterations === 1);
    },
    // Nothing behind the painting can be seen, so nothing there has to move.
    get covers() {
      return shown && !!art && !gone.value;
    },
    get demo() {
      return demo;
    },
    set clock(seconds) {
      clock = seconds;
      paint();
    },
  };
})();
