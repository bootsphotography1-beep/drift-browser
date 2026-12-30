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
    PARTING = 1100,
    PATIENCE = 1400, // for a first new tab that is slow to draw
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
    bound = false, // for an address, so the painting does not keep the page waiting
    open = false, // what lies under the painting can be seen, or is about to be
    turning = 0,
    leave = null, // takes the painting away at once, while it is still coming apart
    // what was picked
    source = -1, // the browser to bring things from, or none
    brought = null, // the one that has been brought
    asked = null, // the one that is being brought
    sides = [], // the containers on offer: name, color, whether it is there or wanted
    demo = "", // "", asked, sheet or done
    walk = "", // how the import from Safari stands: "", busy, waiting or again
    allowed = false, // whether macOS had to be asked first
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
    if (!art || !shown || leave || reduced() || document.hidden || !document.hasFocus()) return;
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
    if (reduced()) dusk.set(to);
    else {
      // The rows and buttons go with the paper. None follows at a pace of its own.
      node.classList.add("turning");
      clearTimeout(turning);
      const mine = node;
      turning = setTimeout(() => mine.classList.remove("turning"), LIGHT);
      dusk.to(to, LIGHT);
    }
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
  // How a passkey goes on Windows.
  const WAYS = [
    ["Press the passkey button", "On any site that has one"],
    ["Windows Hello asks", "For your face, finger or PIN"],
    ["You’re back on the page", "Signed in, no password typed"],
  ];
  const steps = (list) =>
    `<ol class="rows ways none" style="--n:3">${list.map(([name, more], i) => `<li class="opt">${cells(`<i class="no">${i + 1}</i>`, name, more)}</li>`).join("")}</ol>`;
  // In a small window the picture has no place beside the words, so it is asked for.
  const SEE = '<button type="button" class="txt play see" aria-expanded="false"><span>Show the picture</span></button>';
  const HEARD = '<p class="heard" role="status"></p>';
  /* On a Mac the sign-ins of Safari come over with one button. The host does it
     (macos_safari.rs). Only if macOS keeps them closed is there one screen more. */
  const WALK = ["allow", "came"];
  const fromSafari = () => [
    {
      id: "allow",
      say: ["macOS asks you to", "allow this once."],
      tells: true,
      pick: () =>
        `<div id="tells-allow">${about("Your Mac keeps Safari’s sign-ins locked. Turn on the floe switch, and they come over by themselves.")}${about("The switch opens more than Safari, but floe looks at nothing else. You can turn it off again after.")}</div>${SEE}${HEARD}`,
    },
    {
      id: "came",
      say: ["Brought over sign-ins", "from Safari."],
      tells: true,
      pick: () => `<ul class="rows came none" id="tells-came"></ul>${HEARD}`,
    },
  ];
  const bringing = () => ({
    id: "signin",
    say: ["Bring your sign-ins over.", "They stay on this Mac."],
    pick: () =>
      `<div id="about-signin">${about("You are signed in to sites in Safari. floe can bring that along with one press.")}</div>
      <div class="try"><button type="button" class="txt play later"><span>Not now</span></button></div>${HEARD}`,
  });
  const guided = () => state.mac;
  const alone = () => !!state.safari?.alone;
  const questions = () => (alone() ? fromSafari() : [...opening(), ...(guided() ? [bringing(), ...fromSafari()] : [passkeys()])]);
  const passkeys = () => ({
    id: "signin",
    say: ["Sign in without a password.", "Ask Windows Hello."],
    tells: true,
    pick: () =>
      `${steps(WAYS)}<div class="try"><button type="button" class="txt play"><span>Try the demo</span></button><span class="heard" role="status"></span></div>`,
  });
  const opening = () => [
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
  ];
  const DASH = "M2 7.4C9 4.6 19 4.2 28 5.6C29.6 5.9 29.4 7.6 27.8 7.8C19 8.8 10 8.6 3 9.4C1 9.6 .6 8 2 7.4Z";
  const HAND = '<svg class="hand" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 3l13 8.2-6 1.2-3 5.6z"/></svg>';
  // The switch of the system as one stroke of the brush. It is dry until it is on.
  const TRACK = "M13 3.4C21 2.4 31 2.6 36 4.4C43 7 43.4 18.6 36.4 21.6C30 23.8 18 23.8 11.4 22.4C2.4 20.4 1.4 6.2 13 3.4Z";
  const toggle = (on) => `<svg class="toggle${on ? " on" : ""}" viewBox="0 0 45 26" aria-hidden="true"><path d="${TRACK}"/>${on ? `<path class="wet" d="${TRACK}"/>` : ""}<circle cx="${on ? 32 : 13.4}" cy="13" r="8.2"/></svg>`;
  /* What macOS will show, before it does. It is only a picture, and says so. */
  const accessPicture = () => `<div class="mini shot access" role="img" aria-label="Picture of the list that opens. The switch beside floe is turned on.">
      <p>Full Disk Access</p><div class="apps"><div><i></i><u></u>${toggle(false)}</div><div class="ours"><i><svg viewBox="0 0 30 12"><path d="${DASH}"/></svg></i><b>floe</b>${toggle(true)}</div><div><i></i><u class="long"></u>${toggle(false)}</div></div>${HAND}</div>
    <p class="hint" aria-hidden="true">Just a picture. The real one opens next.</p>`;
  const stage = () => `<div class="stand" data-for="containers" inert><div class="mini" aria-label="Demo: two containers side by side" role="group">
      <div class="names" role="tablist" aria-label="Containers"></div><div class="lane"></div></div>
      <p class="hint" aria-hidden="true">Swipe it</p></div>
    ${
      guided()
        ? `<div class="stand" data-for="allow" inert>${accessPicture()}</div>`
        : `<div class="stand" data-for="signin" inert><div class="mini visit" aria-hidden="true"><div class="crumb"><i></i><span>example.com</span></div>
      <div class="door"><b class="hello">Welcome back</b><span class="box">ada@example.com</span><span class="press">Sign in with a passkey</span></div>
      <div class="inside"><svg viewBox="0 0 24 24"><path pathLength="1" d="M4.6 12.8C6.4 14.2 8 16 9.4 18.2C11.8 12.6 15.2 8.2 20 4.8"/></svg><b>You’re in</b></div></div>
      <div class="dim"></div>
      <div class="sheet" role="dialog" aria-modal="true" aria-labelledby="sheet-demo sheet-name" aria-describedby="sheet-about" hidden>
        <span class="demo" id="sheet-demo">Demo</span>${glyph("key-round").outerHTML}<b id="sheet-name">Sign in with Windows Hello</b><p id="sheet-about">Here Windows Hello would ask for you, and example.com would let you in. Nobody is asked and nothing is signed in.</p>
        <div class="acts"><button type="button" class="no">Cancel</button><button type="button" class="yes">Continue</button></div></div></div>`
    }`;

  const one = (s) => node.querySelector(s);
  // The address field over the painting. It is there from the first frame to the last.
  const field = () => node?.querySelector(".ask input");
  const page = (id) => pages[PAGES.findIndex((p) => p.id === id)];
  const on = (id) => PAGES[at]?.id === id;

  function build() {
    PAGES = questions();
    node = el(`<div id="tour" role="dialog" aria-modal="true" aria-label="${alone() ? "Import from Safari" : "Welcome to floe"}" aria-describedby="${alone() ? "tells-allow" : "about-floe"}" tabindex="-1">
      <canvas aria-hidden="true"></canvas><svg class="streak" aria-hidden="true" viewBox="0 0 100 20" preserveAspectRatio="none"><path d="M0 11C20 6 34 13 52 10S82 7 100 11L100 13C80 10 66 14 50 13S18 11 0 14Z"/></svg>
      <div class="hold"></div>
      ${
        alone()
          ? ""
          : `<form class="ask">${glyph("search").outerHTML}<input aria-label="Search or enter address" placeholder="Search or enter address" autocomplete="off" autocapitalize="off" spellcheck="false" enterkeyhint="go"><svg class="wet" aria-hidden="true" viewBox="1 3 28 8" preserveAspectRatio="none"><path d="${DASH}"/></svg></form>`
      }
      <div class="col">${PAGES.map(
        (p) => `<section class="pg" data-page="${p.id}" role="group"${p.tells && WALK.includes(p.id) ? ` aria-describedby="tells-${p.id}" tabindex="-1"` : ""}>${say(p.id, ...p.say)}<div class="pick">${p.pick()}</div></section>`,
      ).join("")}
        <footer><button type="button" class="txt back"><span></span></button><span class="steps" role="img">${PAGES.map(
          () => `<svg viewBox="0 0 30 12" aria-hidden="true"><path d="${DASH}"/></svg>`,
        ).join("")}</span><button type="button" class="btn next"><span></span><kbd>Enter</kbd></button></footer></div>
      ${stage()}</div>`);
    canvas = one("canvas");
    col = one(".col");
    pages = [...node.querySelectorAll(".pg")];
    one(".hold").onmousedown = $("top-drag").onmousedown;
    if (field()) {
      one(".ask").onsubmit = (e) => (e.preventDefault(), visit());
      field().oninput = field().onblur = () => node?.classList.toggle("asking", document.activeElement === field() && !!field().value.trim());
      // The strip around the words belongs to them.
      one(".ask").onmousedown = (e) => e.target !== field() && (e.preventDefault(), field().focus());
    }
    one(".back").onclick = back;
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
    guided() ? wireWalk() : wireSheet();
    // A press beside the open sheet doesn't take the keyboard out of it.
    node.addEventListener("pointerdown", () => node.classList.remove("keys"));
    node.addEventListener("mousedown", (e) => demo === "sheet" && !sheet().contains(e.target) && e.preventDefault());
    node.addEventListener("keydown", (e) => {
      if (e.isComposing || e.altKey || e.ctrlKey || e.metaKey) return;
      node.classList.add("keys");
      if (node.classList.contains("peeking") && /^(Escape|Enter| |Tab)$/.test(e.key)) {
        e.preventDefault();
        return peek(false);
      }
      if (e.key === "Tab") return trap(e);
      if (e.target === field()) {
        // Without an address, Enter begins the tour as it says on the button.
        if (e.key === "Enter" && field().value.trim()) return;
      } else if (e.key.length === 1 && e.key !== " " && demo !== "sheet") field()?.focus({ preventScroll: true });
      // Enter goes on from an answer. On any other button it presses that.
      if (e.key === "Enter" && (!e.target.closest("button") || e.target.closest(".rows"))) {
        e.preventDefault();
        if (!sheet()?.contains(e.target)) forward();
      }
    });
  }
  // The keyboard stays in the tour, and in the sheet while that is open.
  function trap(e) {
    const within = demo === "sheet" ? sheet() : node,
      all = [...within.querySelectorAll("button:not(:disabled),input:not(:disabled)")].filter((b) => b.tabIndex >= 0 && !b.closest("[inert],[hidden]") && b.checkVisibility({ visibilityProperty: true })),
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
    if (from) choices(from, (v) => pickSource(+v));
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
  // A click or an arrow picks a row, and the keyboard goes along.
  function choices(list, pick) {
    list.addEventListener("click", (e) => {
      const b = e.target.closest("[data-from]");
      if (b) pick(b.dataset.from);
    });
    list.addEventListener("keydown", (e) => {
      if (!e.key.startsWith("Arrow")) return;
      e.preventDefault();
      const all = [...list.children].filter((b) => !b.disabled),
        now = all.findIndex((b) => b.getAttribute("aria-checked") === "true"),
        next = now < 0 ? 0 : (now + (/Right|Down/.test(e.key) ? 1 : -1) + all.length) % all.length;
      pick(all[next].dataset.from);
      const to = list.querySelector("[aria-checked=true]");
      to.focus({ preventScroll: true });
      to.scrollIntoView({ block: "nearest" });
    });
  }
  const row = (value, pic, name, more) =>
    named(el(`<button type="button" role="radio" class="opt" data-from="${value}">${cells(pic, "", "")}</button>`), name, more);
  // Shows which of the rows is picked, or that none is.
  function ticked(list, i) {
    [...list.children].forEach((b, k) => {
      b.setAttribute("aria-checked", k === i);
      b.tabIndex = k === Math.max(0, i) ? 0 : -1;
    });
    list.style.setProperty("--n", list.children.length);
    list.style.setProperty("--i", i);
    list.classList.toggle("none", i < 0);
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
    ticked(list, source + 1);
    [...list.children].forEach((b, i) => (b.disabled = i > 0 && !(profiles[i - 1].bookmarks || profiles[i - 1].history)));
  }
  function fillSources(list, profiles) {
    list.of = profiles;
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
    if (!n) return;
    reword(n, words);
    // In a very low window it stands below what can be seen.
    if (words) n.scrollIntoView({ block: "nearest" });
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
  /* A sheet of floe that says it is a demo. floe never draws anything that asks for
     a face, a finger or a PIN. */
  const sheet = () => one(".sheet");
  function wireSheet() {
    one(".play").onclick = play;
    one(".press").onclick = play;
    sheet().querySelector(".yes").onclick = () => close(true);
    sheet().querySelector(".no").onclick = () => close(false);
    sheet().addEventListener("keydown", (e) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      close(false);
    });
  }
  function mark(step) {
    const list = page("signin")?.querySelector(".ways");
    if (!list) return; // on a Mac there is a button
    [...list.children].forEach((li, i) => {
      li.classList.toggle("on", i === step);
      li.classList.toggle("been", step > i || demo === "done");
      i === step ? li.setAttribute("aria-current", "step") : li.removeAttribute("aria-current");
    });
    list.classList.remove("none");
    list.style.setProperty("--n", 3);
    list.style.setProperty("--i", step);
  }
  function play() {
    if (!shown || going || demo === "asked" || demo === "sheet") return;
    ring.set(0);
    one(".visit").classList.remove("done");
    demo = "asked";
    mark(1);
    told("signin", "");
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
    // The words of the page behind it come once those of the sheet are gone.
    const visit = one(".visit");
    visit.classList.add("swap");
    n.animate(
      reduced() ? { opacity: [1, 0] } : [{ opacity: 1 }, { opacity: 0, transform: "translate(-50%,-47%) scale(.98)" }],
      { ...(reduced() ? FADE : { duration: 200, easing: floeCurve.CSS }), fill: "forwards" },
    ).onfinish = () => {
      if (demo !== "sheet") n.hidden = true;
      visit.classList.remove("swap");
    };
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

  /* ---------- the import from Safari ---------- */
  function wireWalk() {
    const later = one(".later"); // not where the button was in Settings
    if (later) later.onclick = () => walk !== "busy" && finish();
    one(".see").onclick = () => peek(true);
    node.addEventListener("click", (e) => e.target.closest(".see") || peek(false));
  }
  function peek(yes) {
    if (node.classList.contains("peeking") === yes) return;
    node.classList.toggle("peeking", yes);
    one(".see")?.setAttribute("aria-expanded", yes);
  }
  const go = (id) => turn(PAGES.findIndex((p) => p.id === id));
  const LOOK = "Turn on floe in the list. If your Mac asks, press Quit & Reopen. floe goes on from here.";
  // The host says how far it is: a word, how many sites there are and a few names.
  function safari(now, info = {}) {
    if (!shown || going || !page("came")) return;
    const here = PAGES[at].id,
      tell = (words, next) => {
        walk = next;
        told(here, words);
      };
    if (now === "over") {
      walk = "";
      told("signin", "");
      told("allow", "");
      return label();
    }
    // They went back, and this was on its way.
    if (!(on("signin") || on("allow") || (on("came") && now === "done"))) return;
    if (now === "busy") tell("Bringing your sign-ins over…", "busy");
    else if (now === "waiting") tell(LOOK, "waiting");
    else if (now === "closed") {
      walk = "";
      told("signin", "");
      told("allow", "");
      if (here !== "allow") go("allow");
    } else if (now === "none") tell(info.site ? `floe found no saved sign-in for ${info.site} in Safari.` : "floe found no saved sign-ins in Safari.", "again");
    else if (now === "unread") tell("That didn’t work. Nothing in Safari was changed. Try once more.", "again");
    else if (now === "done") {
      walk = "";
      arrive(info);
      go("came");
    }
    label();
  }
  function arrive({ count, names, into }) {
    const p = page("came"),
      list = p.querySelector(".came"),
      more = count - names.length;
    PAGES.find((q) => q.id === "came").say[1] = p.querySelector("h1 .two").textContent = `for ${count.toLocaleString()} ${count === 1 ? "site" : "sites"}.`;
    list.replaceChildren(...names.map((name) => named(el(`<li class="opt">${cells(glyph("globe").outerHTML, "", "")}</li>`), name, into ? `In ${into}` : "From Safari")));
    list.style.setProperty("--n", names.length);
    p.querySelector(".heard").textContent = `${more ? `And ${more.toLocaleString()} more. ` : ""}If a site still asks, sign in there once.`;
  }
  // They are back, and macOS still says no. After a moment there is more to say.
  addEventListener("focus", () =>
    setTimeout(() => {
      if (shown && walk === "waiting" && on("allow") && document.hasFocus())
        told("allow", "Is floe not in the list? Press + and pick it. Is the switch on? Then quit floe and open it again.");
    }, 2500),
  );
  // Next, while the import is on. Says whether it had something to do.
  function step() {
    if (!guided() || !(on("signin") || on("allow"))) return false;
    if (walk === "busy") return true;
    // At once, and not when the host answers: Back may be the next thing pressed.
    if (on("signin") || walk === "again") {
      walk = "busy";
      send({ fromSafari: "import" });
      label();
    } else {
      walk = "waiting";
      // macOS may close floe for this. What was picked so far is safe then.
      if (!alone()) keepSides();
      send({ fromSafari: "allow" });
    }
    return true;
  }
  const nextWord = () =>
    !guided() || !(on("signin") || on("allow")) ? ""
    : walk === "busy" ? "One moment"
    : walk === "again" ? "Try again"
    : on("signin") ? "Import from Safari"
    : "Open System Settings";

  /* ---------- from one page to the next ---------- */
  function back() {
    if (!at || alone()) return finish(true);
    if (walk) {
      walk = "";
      told("signin", "");
      send({ fromSafari: "stop" });
    }
    on("came") ? go("signin") : turn(at - 1);
  }
  function forward() {
    if (going || !shown || demo === "sheet") return;
    if (step()) return;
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
    if (!node || going) return;
    const next = one(".next"),
      first = next.firstChild,
      busy = (on("import") && importPanel.busy) || walk === "busy",
      word =
        nextWord() ||
        (at === pages.length - 1 ? (alone() ? "Done" : "Open floe")
        : !at ? "Begin"
        : on("import") && busy ? "Importing"
        : on("import") && source >= 0 && brought !== source ? "Import"
        : "Next");
    change(first, word);
    node.classList.toggle("walking", guided() && (alone() || scene_(at) > 3));
    node.classList.toggle("over", alone() && on("came")); // there is nothing to go back to
    next.setAttribute("aria-disabled", busy);
    change(one(".back").firstChild, alone() ? "Close" : at ? "Back" : "Skip the tour");
    // Nobody is told of a step before it is known that there is one.
    if (on("allow")) allowed = true;
    const steps = one(".steps"),
      counts = PAGES.map((p) => (p.id === "allow" ? allowed : p.id === "came" ? alone() || at > PAGES.findIndex((q) => q.id === "signin") : true)),
      nth = counts.filter((c, i) => c && i <= at).length,
      words = `Step ${nth} of ${counts.filter(Boolean).length}`;
    steps.setAttribute("aria-label", words);
    [...steps.children].forEach((d, i) => {
      d.classList.toggle("on", i <= at);
      d.classList.toggle("off", !counts[i]);
    });
    // The answers carry the question already. Where there are none, the step does.
    pages[at].setAttribute("aria-label", words + (PAGES[at].tells ? `. ${PAGES[at].say.join(" ")}` : ""));
  }
  // How far the brush gets while page i is open.
  const reach = (i) => scene_(i) * strokeArt.STEP + (["signin", "came"].includes(PAGES[i].id) ? -0.12 : 0.44);
  // The painting has five places, also when a page is left out, and goes on behind the walk.
  const scene_ = (i) => ["welcome", "import", "containers", "light", "signin", ...WALK].indexOf(PAGES[i].id);
  // Where there is only something to read, that is read first.
  const first = (p) => (p.tabIndex === -1 && p.hasAttribute("tabindex") ? p : null) || p.querySelector("[aria-checked=true][role=radio],[role=radio][tabindex='0'],[role=checkbox],.play:not(.later, .see)");

  function turn(to) {
    if (going || to < 0 || to >= pages.length || to === at) return;
    if (demo === "sheet") close(false);
    peek(false);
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
    // The page can turn by itself, when an import is done. Somebody who is typing an
    // address goes on with that.
    if (!(document.activeElement === field() && field().value.trim())) (first(next) || one(".next")).focus({ preventScroll: true });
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
    // At the end of the import the stroke closes around the sun, for a sign-in that is here.
    if (on("came")) calm ? ring.set(1) : ring.to(1, RING);
    else if (!on("signin") && ring.target) calm ? ring.set(0) : ring.to(0, 500);
  }
  function stand() {
    for (const n of node.querySelectorAll(".stand")) {
      const here = n.dataset.for.split(" ").includes(PAGES[at].id);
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
    going = open = bound = false;
    // macOS closed floe to turn the switch on. They are where they were.
    walk = state.safari?.waits ? "waiting" : "";
    at = Math.max(0, walk ? PAGES.findIndex((p) => p.id === "allow") : 0);
    source = -1;
    brought = asked = null;
    demo = "";
    allowed = alone();
    hang();
    gather();
    showSources();
    showSides();
    if (walk) told("allow", LOOK);
    updateChoices();
    mark(0);
    label();
    pages.forEach((p, i) => {
      p.inert = i !== at;
      p.style.visibility = i === at ? "visible" : "hidden";
    });
    stand();
    // What stands on the painting waits until there is one.
    if (alone() && !reduced()) one(".stand.on")?.animate({ opacity: [0, 1] }, { duration: 700, delay: 1500, easing: floeCurve.CSS, fill: "backwards" });
    dusk.set(+isNight());
    gone.set(0);
    ring.set(0);
    swipe.set(0);
    cam.set(scene_(at) * strokeArt.STEP);
    measure();
    if (reduced() || !art) {
      tip.set(reach(at));
      bloom.set(1);
    } else {
      tip.set(cam.value - 0.62);
      bloom.set(0);
      tip.to(reach(at), OPENING);
      setTimeout(() => shown && bloom.to(1, OPENING), 500);
    }
    if (!alone()) importPanel.setup(heard);
    drift();
    // A typeface that arrives late would drop into the middle of the first line.
    const mine = node;
    col.style.opacity = 0;
    ((!at && field()) || first(pages[at]) || one(".next")).focus({ preventScroll: true });
    typefaces().then(() => {
      if (node !== mine) return;
      col.style.opacity = "";
      col.animate({ opacity: [0, 1] }, reduced() ? FADE : { duration: 700, delay: 350, easing: floeCurve.CSS, fill: "backwards" });
    });
  }
  // For Ctrl or Cmd+L, which means the same here as everywhere.
  function address() {
    if (going || demo === "sheet" || !field()) return;
    peek(false);
    field().focus({ preventScroll: true });
    field().select();
  }
  // An address ends the tour at once, as "Skip the tour" does, and goes there.
  function visit() {
    const to = field().value.trim();
    if (going || !shown || !to) return;
    tried = to;
    bound = true;
    finish(true);
    send({ go: to });
  }
  // The containers that were picked are there from now on.
  function keepSides() {
    const fresh = sides.filter((s) => s.wanted && !s.there);
    if (!fresh.length) return;
    send({ seedContainers: fresh.map((s) => [s.name, s.color]) });
    for (const s of fresh) s.there = true;
    one(".sides")?.replaceChildren();
    showSides();
  }
  function finish(skipped) {
    if (going || !shown) return;
    going = true;
    // At once, because the first new tab may hold up the next frames.
    if (!alone()) one(skipped ? ".back" : ".next").firstChild.textContent = "Opening";
    if (!skipped && !alone()) keepSides();
    send({ preferences: { ...prefs, appearance: prefs.appearance || "system", onboarded: true } });
  }
  /* Drawn for the first time, the new tab holds up the window for most of a second:
     its glass and its scenery are all new to the graphics card. That happens under
     the painting, which hangs still with its words until the frames come one after
     another. */
  const steady = () =>
    new Promise((done) => {
      const from = performance.now(),
        late = setTimeout(done, PATIENCE);
      let before = from,
        good = 0;
      const look = () =>
        requestAnimationFrame((now) => {
          good = now - before < 40 ? good + 1 : 0;
          before = now;
          if (now - from > PATIENCE) return;
          if (good < 5) return look();
          clearTimeout(late);
          done();
        });
      look();
    });
  // The new tab is there already. The painting over it is washed away.
  function hide() {
    if (!shown || !node || leave) return;
    importPanel.leaveSetup();
    settle();
    const old = node,
      canvas_ = canvas,
      painting = art,
      // A page that was open is back at once, and nothing can lie over it.
      whole = art && !reduced() && going && !bound && active().url === "about:blank";
    old.inert = true;
    if (old.contains(document.activeElement)) document.activeElement.blur();
    const away = (leave = () => {
      if (leave !== away) return;
      leave = null;
      shown = open = false;
      cancelAnimationFrame(raf);
      clearTimeout(timer);
      node = canvas = col = art = null;
      pages = [];
      painting?.drop();
      canvas_.width = canvas_.height = 0;
      old.remove();
    });
    if (!whole) {
      old.classList.add("leaving");
      return void (old.animate({ opacity: [1, 0] }, { ...FADE, fill: "forwards" }).onfinish = away);
    }
    clearTimeout(timer);
    cancelAnimationFrame(raf);
    open = true;
    old.classList.add("leaving");
    steady().then(() => {
      if (leave !== away) return;
      for (const n of old.querySelectorAll(".col,.stand,.hold,.ask")) n.animate({ opacity: 0 }, { duration: 300, easing: floeCurve.CSS, fill: "forwards" });
      gone.to(1, PARTING).then(away);
    });
  }

  addEventListener("resize", () => shown && measure());
  addEventListener("focus", drift);
  document.addEventListener("visibilitychange", drift);

  return {
    show,
    hide,
    address,
    turn,
    light,
    safari,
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
      return shown && !!art && !open;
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
