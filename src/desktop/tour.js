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
    open = false, // what lies under the painting can be seen, or is about to be
    turning = 0,
    leave = null, // takes the painting away at once, while it is still coming apart
    // what was picked
    source = -1, // the browser to bring things from, or none
    brought = null, // the one that has been brought
    asked = null, // the one that is being brought
    sides = [], // the containers on offer: name, color, whether it is there or wanted
    demo = "", // "", asked, safari, sheet or done
    way = "now", // on a Mac: bring a sign-in over now, make floe the main browser, or later
    main = null, // whether floe is the main browser of this Mac, once that is known
    site = "", // the one to sign in to, as it was picked
    typed = "", // the one that is in the field
    walk = "", // how the way back from Safari stands: "", away, look, busy, again or restart
    came = [], // the sites whose sign-in is here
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
  // Who asks for the passkey here, and how it goes.
  const native = () => !state.mac || (!state.guide && state.passkeys === "authorized");
  const who = () => (state.mac ? "your Mac" : "Windows Hello");
  const ways = () => [
    ["Press the passkey button", "On any site that has one"],
    [state.mac ? "Your Mac asks" : "Windows Hello asks", state.mac ? "The way you unlock it" : "For your face, finger or PIN"],
    ["You’re back on the page", "Signed in, no password typed"],
  ];
  // The walk through a sign-in with Safari has these steps. Next leads into it.
  const WALK = ["site", "back", "folder", "came"];
  const steps = (list, id = "") =>
    `<ol class="rows ways none"${id && ` id="tells-${id}"`} style="--n:3">${list.map(([name, more], i) => `<li class="opt">${cells(`<i class="no">${i + 1}</i>`, name, more)}</li>`).join("")}</ol>`;
  // In a small window the picture has no place beside the words, so it is asked for.
  const SEE = '<button type="button" class="txt play see" aria-expanded="false"><span>Show the picture</span></button>';
  const NOTE = "Some sites need Safari to let you in. floe can bring that over. Nothing is uploaded.";
  const walkthrough = () => [
    {
      id: "signin",
      say: ["Bring your sign-ins over.", "They stay on this Mac."],
      pick: () =>
        `<div class="rows one which-way" role="radiogroup" aria-labelledby="say-signin"></div>
        <div class="try"><button type="button" class="txt play"><span>Try the demo</span></button><span class="heard" role="status" id="about-walk">${NOTE}</span></div>`,
    },
    {
      id: "site",
      say: ["Sign in with Safari.", "Which site is first?"],
      pick: () =>
        `<div class="rows one which-site" role="radiogroup" aria-labelledby="say-site"></div>
        <label class="opt other"><span class="pic">${glyph("globe").outerHTML}</span><input type="text" inputmode="url" autocomplete="off" autocapitalize="off" spellcheck="false" aria-label="Another site" placeholder="Another site, like example.com">${I.check}</label>
        <p class="heard" role="status"></p>`,
    },
    {
      id: "back",
      say: ["Come back to floe.", "Safari is open for you."],
      tells: true,
      pick: () =>
        steps([
          ["Sign in with Safari", "The way you always do"],
          ["Find the small floe card", "It stays on top of Safari"],
          ["Press its button", "It says: Bring sign-in back to floe"],
        ], "back") + SEE + '<p class="heard" role="status"></p>',
    },
    {
      id: "folder",
      say: ["Say yes to one folder.", "It is picked for you."],
      tells: true,
      pick: () =>
        steps([
          ["Your Mac opens a window", "Safari keeps your sign-ins there"],
          ["Leave it as it is", "The right folder is open"],
          ["Press Allow", "The blue button at the bottom"],
        ], "folder") + SEE + '<p class="heard" role="status"></p>',
    },
    {
      id: "came",
      say: ["It came over.", "Now open the site."],
      tells: true,
      pick: () =>
        `<ul class="rows came" id="tells-came"></ul><div class="try"><button type="button" class="txt play another"><span>Bring another</span></button><span class="heard">If a site still asks, use your password there.</span></div>`,
    },
  ];
  const guided = () => state.mac && !native();
  const questions = () => (state.guide ? walkthrough() : [...opening(), ...(guided() ? walkthrough() : [passkeys()])]);
  // Where the walk is left out, this is the last step.
  const final = () => (guided() && way !== "now" ? PAGES.findIndex((p) => p.id === "signin") : pages.length - 1);
  const passkeys = () => ({
    id: "signin",
    say: ["Sign in without a password.", `Ask ${who()}.`],
    tells: true,
    pick: () =>
      `${steps(ways())}<div class="try"><button type="button" class="txt play"><span>Try the demo</span></button><span class="heard" role="status"></span></div>`,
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
  // The page in Safari, and the card of floe that floats over it.
  const safariPicture = () => `<div class="mini shot" role="img" aria-label="Picture: a site in Safari. On top of it floats the small floe card with its button, Bring sign-in back to floe.">
      <div class="crumb"><i></i><span><span class="where">example.com</span> in Safari</span></div><div class="shot-page"><b>You’re signed in</b><i></i><i></i></div>
      <div class="shot-card"><b>Bring sign-in back to floe</b><small>Copies only your <span class="where">example.com</span> sign-in.</small></div>${HAND}</div>`;
  /* What macOS will show, before it does. It is only a picture, and says so. The
     name of the folder is the one that stands in the window. */
  const folderPicture = () => `<div class="mini shot panel" role="img" aria-label="Picture of the window that your Mac will open. The right folder is already open. Press Allow, the blue button at the bottom.">
      <p>This is the right folder. Press Allow.</p>
      <div class="panel-bar"><i></i><i></i><span>${glyph("folder-open").outerHTML}Cookies</span><i class="long"></i></div>
      <div class="panel-in"><div>${"<i></i>".repeat(5)}</div><div>${"<i></i>".repeat(4)}</div></div>
      <div class="panel-foot"><span>Cancel</span><span class="allow">Allow</span></div>${HAND}</div>`;
  const CAPTION = '<p class="hint" aria-hidden="true">Just a picture. The real one comes next.</p>';
  const stage = () => `<div class="stand" data-for="containers" inert><div class="mini" aria-label="Demo: two containers side by side" role="group">
      <div class="names" role="tablist" aria-label="Containers"></div><div class="lane"></div></div>
      <p class="hint" aria-hidden="true">Swipe it</p></div>
    ${guided() ? `<div class="stand" data-for="back" inert>${safariPicture()}${CAPTION.replace("The real one comes next", "Look for the real one in Safari")}</div><div class="stand" data-for="folder" inert>${folderPicture()}${CAPTION}</div>` : ""}
    <div class="stand" data-for="signin site" inert><div class="mini visit" aria-hidden="true"><div class="crumb"><i></i><span class="where">example.com</span></div>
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
    node = el(`<div id="tour" role="dialog" aria-modal="true" aria-label="${state.guide ? "Bring sign-ins from Safari" : "Welcome to floe"}" aria-describedby="${state.guide ? "about-walk" : "about-floe"}" tabindex="-1">
      <canvas aria-hidden="true"></canvas><svg class="streak" aria-hidden="true" viewBox="0 0 100 20" preserveAspectRatio="none"><path d="M0 11C20 6 34 13 52 10S82 7 100 11L100 13C80 10 66 14 50 13S18 11 0 14Z"/></svg>
      <div class="hold"></div>
      <div class="col">${PAGES.map(
        // The answers carry the question already. Where there are none, the step does.
        (p, i) => `<section class="pg" data-page="${p.id}" role="group" aria-label="Step ${i + 1} of ${guided() && !state.guide && !WALK.includes(p.id) ? PAGES.length - WALK.length : PAGES.length}${p.tells ? `. ${p.say.join(" ")}` : ""}"${p.tells && WALK.includes(p.id) ? ` aria-describedby="tells-${p.id}" tabindex="-1"` : ""}>${say(p.id, ...p.say)}<div class="pick">${p.pick()}</div></section>`,
      ).join("")}
        <footer><button type="button" class="txt back"><span></span></button><span class="steps" role="img">${PAGES.map(
          () => `<svg viewBox="0 0 30 12" aria-hidden="true"><path d="${DASH}"/></svg>`,
        ).join("")}</span><button type="button" class="btn next"><span></span><kbd>Enter</kbd></button></footer></div>
      ${stage()}</div>`);
    node.classList.toggle("guided", guided()); // more steps in the same place
    canvas = one("canvas");
    col = one(".col");
    pages = [...node.querySelectorAll(".pg")];
    one(".hold").onmousedown = $("top-drag").onmousedown;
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
    if (guided()) wireWalk();
    wireSwipe();
    wireSheet();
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
  /* On a Mac the window is the real one of Safari, on a page that floe keeps for
     this (demo.rs), so nothing of the system has to be drawn. Elsewhere, and where
     macOS has none to give, it is a sheet of floe that says it is a demo. floe
     never draws anything that asks for a face, a finger or a PIN. */
  const sheet = () => one(".sheet");
  function wireSheet() {
    one(".play").onclick = play;
    one(".press").onclick = () => (on("site") ? forward() : play());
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
    const list = page("signin").querySelector(".ways");
    if (!list) return; // on a Mac that is a choice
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
    if (!shown || going || demo === "asked" || demo === "sheet" || demo === "safari") return;
    ring.set(0);
    one(".visit").classList.remove("done");
    demo = "asked";
    mark(1);
    told("signin", "");
    if (guided()) return send("signInDemo");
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
    told("signin", through ? "That’s all there is to it." : guided() ? NOTE : "");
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

  /* ---------- the walk through a sign-in with Safari ---------- */
  /* The host opens Safari, asks for the folder and copies (macos_guide.rs). It says
     how far that is, and every word below is for somebody who has never done it. */
  const SITES = [["google.com", "Google"], ["amazon.com", "Amazon"], ["github.com", "GitHub"]];
  const hostOf = (url) => (/^https:/.test(url) ? new URL(url).hostname.replace(/^www\./, "") : "");
  function wireWalk() {
    const ways_ = page("signin").querySelector(".which-way"),
      sites = page("site").querySelector(".which-site"),
      field = page("site").querySelector("input");
    choices(ways_, (v) => {
      way = v;
      showWays();
      label();
    });
    choices(sites, (v) => {
      site = v;
      showSites();
      label();
    });
    const taken = () => {
      typed = field.value.trim();
      site = "";
      showSites();
      label();
    };
    // Whoever only passes through the field keeps the site that is picked.
    field.onclick = () => field.value.trim() && taken();
    field.oninput = () => {
      told("site", "");
      taken();
    };
    for (const b of node.querySelectorAll(".see")) b.onclick = () => peek(true);
    node.addEventListener("click", (e) => e.target.closest(".see") || peek(false));
    page("came").querySelector(".another").onclick = () => {
      typed = field.value = "";
      // The next one that is not here yet is picked, so that Enter goes on.
      const all = [...sites.children].map((b) => b.dataset.from);
      site = all.find((h) => !came.some((c) => c === h || h.endsWith("." + c))) || all[0];
      showSites();
      turn(PAGES.findIndex((p) => p.id === "site"));
    };
  }
  function showWays() {
    const list = page("signin").querySelector(".which-way"),
      all = [
        ["now", glyph("key-round").outerHTML, "Bring one over now", "It takes about a minute"],
        ...(main ? [] : [["main", glyph("globe").outerHTML, "Make floe my main browser", "Then Safari only opens a small window"]]),
        ["later", glyph("history").outerHTML, "Not now", "You can find this in Settings"],
      ];
    if (list.children.length !== all.length) {
      const held = list.contains(document.activeElement);
      list.replaceChildren(...all.map((r) => row(...r)));
      if (held) list.children[0].focus({ preventScroll: true });
    }
    ticked(list, all.findIndex(([v]) => v === way));
    if (demo) return;
    told("signin", way === "main" ? "Links from other apps will open in floe too. Your Mac asks you first. You can change it back." : NOTE);
  }
  function showSites() {
    const list = page("site").querySelector(".which-site");
    if (!list.children.length) {
      const open = [...new Set(state.tabs.map((t) => hostOf(t.url)).filter(Boolean))].map((h) => [h, h]),
        all = [...open, ...SITES.filter(([h]) => !open.some(([o]) => o === h || o.endsWith("." + h)))].slice(0, 3);
      list.append(...all.map(([host, name]) => row(host, glyph("globe").outerHTML, name, name === host ? "It is open in floe" : host)));
      site ||= all[0][0];
    }
    ticked(list, [...list.children].findIndex((b) => b.dataset.from === site));
    page("site").querySelector(".other").classList.toggle("on", !site);
    dress();
  }
  // The pictures show the site that it is about.
  let visited = ""; // the site that Safari has, as the host calls it
  function dress() {
    // Of an address only the name of the site, whatever else was pasted with it.
    const typed_ = typed.replace(/^\w+:\/\//, "").split(/[/?#]/)[0].split("@").at(-1),
      name = on("signin") ? "" : (!on("site") && visited) || site || typed_;
    for (const n of node.querySelectorAll(".where")) n.textContent = name || "example.com";
  }
  function peek(yes) {
    if (node.classList.contains("peeking") === yes) return;
    node.classList.toggle("peeking", yes);
    for (const b of node.querySelectorAll(".see")) b.setAttribute("aria-expanded", yes);
  }
  // The hand in the picture shows it once more, from the start.
  const again = () => node.querySelectorAll(".stand.on .shot, .stand.on .shot *").forEach((n) => n.getAnimations().forEach((a) => (a.currentTime = 0)));
  function openSafari() {
    const to = site || typed;
    if (!to) {
      told("site", "Type the name of a site first, like example.com.");
      return page("site").querySelector("input").focus();
    }
    walk = "away";
    send({ guide: { open: to } });
  }
  // The answer of macOS about the main browser. It comes without a question too.
  function browser(current, finished) {
    if (main === current && !finished) return;
    main = current;
    if (!shown || !guided()) return;
    const asked_ = way === "main" && finished;
    if (current && way === "main") way = "now";
    showWays();
    label();
    if (asked_ && on("signin")) {
      told("signin", current ? "Done. floe is your main browser now." : "Nothing has changed. You can still bring a sign-in over now.");
      if (!current) way = "now";
      ticked(page("signin").querySelector(".which-way"), 0);
      label();
      first(pages[at])?.focus({ preventScroll: true });
    }
  }
  const go = (id) => turn(PAGES.findIndex((p) => p.id === id));
  window.safariGuide = (now, name) => {
    if (!shown || !guided() || !page("site")) return;
    const here = PAGES[at].id,
      tell = (words, next) => {
        walk = next;
        if (next === "again") again();
        // It is said where they are. Safari may have been left behind already.
        told(WALK.includes(here) ? here : "back", words);
      };
    if (now === "open") {
      walk = "away";
      visited = name;
      dress();
      told("back", "");
      if (here === "site") go("back");
    } else if (now === "unknown") {
      walk = "";
      told("site", "That is not a site floe knows how to open. Try one like example.com.");
      if (here !== "site") go("site");
      page("site").querySelector("input").focus();
    } else if (now === "folder") {
      walk = "look";
      told("folder", "");
      if (here !== "folder") go("folder");
    } else if (now === "busy") tell(`Bringing ${name} over…`, "busy");
    else if (now === "shut") told("back", "Are you signed in? Then press the button below.");
    else if (now === "cancelled") tell("That’s fine. Nothing was changed. Press Try again, then press Allow.", "again");
    else if (now === "wrong") tell("That was a different folder. Press Try again. Then only press Allow.", "again");
    else if (now === "refused") tell("Your Mac kept the folder closed. Press Try again, then press Allow.", "again");
    else if (now === "empty") tell(`Safari has no saved sign-in for ${name} yet. Press Try again and sign in there.`, "restart");
    else if (now === "unread") tell("That didn’t work this time. Press Try again, or use your password on the site.", "restart");
    else if (now === "failed") tell("Safari didn’t open. Press Try again.", "restart");
    else if (now === "stopped" && walk) {
      walk = "";
      told("site", "You can start again whenever you like.");
      if (here === "back" || here === "folder") go("site");
    } else if (now === "done") {
      walk = "";
      if (!came.includes(name)) came.push(name);
      page("came").querySelector(".came").replaceChildren(
        ...came.slice(-3).map((host) => named(el(`<li class="opt">${cells(glyph("globe").outerHTML, "", "")}</li>`), host, "Copied from Safari")),
      );
      page("came").querySelector(".came").style.setProperty("--n", Math.min(3, came.length));
      go("came");
    }
    label();
  };
  // Next, while the walk is on. Says whether it had something to do.
  function step() {
    if (!guided()) return false;
    if (on("signin")) {
      if (way !== "main") return false;
      told("signin", "Your Mac is asking you now.");
      send("setDefaultBrowser");
    } else if (on("site")) openSafari();
    else if (on("back") || on("folder")) {
      if (walk === "busy") return true;
      if (walk === "restart") {
        told(PAGES[at].id, "");
        openSafari();
        go("back");
      } else send({ guide: walk === "again" || on("folder") ? "folder" : "back" });
    } else return false;
    label();
    return true;
  }
  const nextWord = () =>
    !guided() ? ""
    : on("signin") ? (way === "main" ? "Ask my Mac" : "")
    : on("site") ? "Open Safari"
    : on("back") || on("folder") ? (walk === "busy" ? "One moment" : walk === "again" || walk === "restart" ? "Try again" : on("back") ? "I’m signed in" : "Open window")
    : "";

  /* ---------- from one page to the next ---------- */
  function back() {
    if (!at) return finish(!state.guide);
    if (walk === "busy") return;
    if (on("back") || on("folder")) {
      walk = "";
      send({ guide: "stop" });
      return go("site");
    }
    on("came") ? go("site") : turn(at - 1);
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
    at === final() ? finish() : turn(at + 1);
  }
  function label() {
    if (!node || going) return;
    const next = one(".next"),
      first = next.firstChild,
      busy = (on("import") && importPanel.busy) || walk === "busy",
      word = nextWord() || (at === 0 && !state.guide) ? nextWord() || "Begin" : on("import") && busy ? "Importing" : on("import") && source >= 0 && brought !== source ? "Import" : at === final() ? (state.guide ? "Done" : "Open floe") : "Next";
    change(first, word);
    node.classList.toggle("walking", guided() && (state.guide || scene_(at) > 4));
    next.setAttribute("aria-disabled", busy);
    change(one(".back").firstChild, at ? "Back" : state.guide ? "Close" : "Skip the tour");
    const steps = one(".steps"),
      asks = PAGES.findIndex((p) => p.id === "signin"),
      // The walk isn't counted before somebody was asked about it.
      last = at < asks ? asks : final();
    steps.setAttribute("aria-label", `Step ${at + 1} of ${last + 1}`);
    [...steps.children].forEach((d, i) => {
      d.classList.toggle("on", i <= at);
      d.classList.toggle("off", i > last);
    });
  }
  // How far the brush gets while page i is open.
  const reach = (i) => scene_(i) * strokeArt.STEP + (["signin", "came"].includes(PAGES[i].id) ? -0.12 : 0.44);
  // The painting has five places, also when a page is left out, and goes on behind the walk.
  const scene_ = (i) => ["welcome", "import", "containers", "light", "signin", ...WALK].indexOf(PAGES[i].id);
  // Where there is only something to read, that is read first.
  const first = (p) => (p.tabIndex === -1 && p.hasAttribute("tabindex") ? p : null) || p.querySelector("[aria-checked=true][role=radio],[role=radio][tabindex='0'],[role=checkbox],.play:not(.which-way + .try *, .another)");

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
    if (on("signin") && guided()) send("browserStatus");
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
    if (guided()) dress();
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
    // At the end of the walk the stroke closes around the sun, for a sign-in that is here.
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
    going = open = false;
    at = 0;
    source = -1;
    brought = asked = null;
    demo = walk = site = typed = visited = "";
    way = "now";
    came = [];
    hang();
    gather();
    showSources();
    showSides();
    if (guided()) {
      showWays();
      showSites();
      if (on("signin")) send("browserStatus");
    }
    updateChoices();
    mark(0);
    label();
    pages.forEach((p, i) => {
      p.inert = !!i;
      p.style.visibility = i ? "hidden" : "visible";
    });
    stand();
    // What stands on the painting waits until there is one.
    if (state.guide && !reduced()) one(".stand.on")?.animate({ opacity: [0, 1] }, { duration: 700, delay: 1500, easing: floeCurve.CSS, fill: "backwards" });
    dusk.set(+isNight());
    gone.set(0);
    ring.set(0);
    swipe.set(0);
    cam.set(scene_(0) * strokeArt.STEP);
    measure();
    if (reduced() || !art) {
      tip.set(reach(0));
      bloom.set(1);
    } else {
      tip.set(cam.value - 0.62);
      bloom.set(0);
      tip.to(reach(0), OPENING);
      setTimeout(() => shown && bloom.to(1, OPENING), 500);
    }
    if (!state.guide) importPanel.setup(heard);
    drift();
    // A typeface that arrives late would drop into the middle of the first line.
    const mine = node;
    col.style.opacity = 0;
    (first(pages[0]) || one(".next")).focus({ preventScroll: true });
    typefaces().then(() => {
      if (node !== mine) return;
      col.style.opacity = "";
      col.animate({ opacity: [0, 1] }, reduced() ? FADE : { duration: 700, delay: 350, easing: floeCurve.CSS, fill: "backwards" });
    });
  }
  function finish(skipped) {
    if (going || !shown) return;
    going = true;
    // At once, because the first new tab may hold up the next frames.
    if (!state.guide) one(skipped ? ".back" : ".next").firstChild.textContent = "Opening";
    const fresh = skipped ? [] : sides.filter((s) => s.wanted && !s.there).map((s) => [s.name, s.color]);
    if (fresh.length) send({ seedContainers: fresh });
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
      whole = art && !reduced() && going && active().url === "about:blank";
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
      for (const n of old.querySelectorAll(".col,.stand,.hold")) n.animate({ opacity: 0 }, { duration: 300, easing: floeCurve.CSS, fill: "forwards" });
      gone.to(1, PARTING).then(away);
    });
  }

  addEventListener("resize", () => shown && measure());
  addEventListener("focus", drift);
  document.addEventListener("visibilitychange", drift);

  return {
    show,
    hide,
    turn,
    light,
    browser,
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
