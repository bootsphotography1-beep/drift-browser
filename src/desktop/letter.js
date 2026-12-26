/* The setup, laid over the last frame of the film. A short poem says how floe
   is already set up, one line at a time. Then every line has a page of its own,
   and the wind turns the pages. The last page is a blank that goes somewhere. */
function showLetter() {
  letterUI.show();
}
function hideLetter() {
  letterUI.hide();
}

const FONTS = {
  plain: { label: "Plain", word: "a plain hand", face: "Work Sans" },
  book: { label: "Bookish", word: "a bookish hand", face: "Literata" },
  pencil: { label: "Pencilled", word: "a pencilled hand", face: "Klee One" },
};

const letterUI = (() => {
  /* ---------- the words that follow the choices ---------- */
  const HEARD_WORD = {
    friend: "from a friend",
    x: "on X",
    youtube: "on YouTube",
    reddit: "on Reddit",
    search: "from a search",
    other: "somewhere else",
  };
  const words = {
    theme: () => THEMES[prefs.theme].kanji,
    appearance: () =>
      ({ light: "daylight", dark: "lamplight" })[prefs.appearance] || "the sky outside",
    font: () => (FONTS[prefs.font] || FONTS.plain).word,
    glass: () => (prefs.glass ? "frosted glass" : "solid paper"),
    tabs: () => (TOP() ? "along the top" : "at the side"),
    side: () => (prefs.sidebar_mode === "push" ? "push the page aside" : "float over the page"),
    heard: () => HEARD_WORD[prefs.heard_from] || "somewhere",
  };
  const poem = () => [
    `I write in ${THEMES[prefs.theme].name} ${THEMES[prefs.theme].gloss},`,
    `in ${words.font()},`,
    `on ${words.glass()},`,
    `by ${words.appearance()}.`,
    "It is already true. Change any word.",
  ];

  /* ---------- the pages ---------- */
  const w = (k) => `<span class="w" data-w="${k}"></span>`;
  const shot = (cls) =>
    `<span class="shot ${cls}" aria-hidden="true"><i class="web"></i><i class="rail"><b></b><b></b><b></b></i></span>`;
  const tile = (k, v, art, name, note) =>
    radio(k, v, `${art}<span class="name">${name}<small>${note}</small></span>`, "opt", `${name}, ${note}`);
  const PAGES = [
    {
      id: "ink",
      say: `I write in ${w("theme").replace("><", ' lang="ja"><')},<br>by ${w("appearance")}.`,
      note: "The ink colors the whole window.",
      pick: () =>
        group("inks", "Ink", ...inkTiles()) +
        group(
          "seg",
          "Light",
          radio("appearance", "system", "Like the system", "s"),
          radio("appearance", "light", "Light", "s"),
          radio("appearance", "dark", "Dark", "s"),
        ),
    },
    {
      id: "font",
      say: `I write in<br>${w("font")}.`,
      note: "The font of your tabs, menus and address bar.",
      pick: () =>
        group(
          "three",
          "Font",
          ...Object.entries(FONTS).map(([v, f]) =>
            tile(
              "font",
              v,
              `<span class="hand" data-face="${v}" aria-hidden="true">${f.label}<em>Search or enter address</em></span>`,
              f.face,
              { plain: "Clear and even", book: "Like a printed page", pencil: "Like a note to yourself" }[v],
            ),
          ),
        ),
    },
    {
      id: "glass",
      say: `I write on<br>${w("glass")}.`,
      note: "What the sidebar and the tab bar are made of.",
      pick: () =>
        group(
          "two",
          "Material",
          tile("glass", "1", shot("frosted"), "Frosted glass", "The page shines through"),
          tile("glass", "0", shot("paper"), "Solid paper", "Quiet and opaque"),
        ),
    },
    {
      id: "tabs",
      say: `My tabs sit ${w("tabs")}<span class="when-side"><br>and ${w("side")}</span>.`,
      note: "Hide a sidebar at any time and the page takes its place.",
      pick: () =>
        group(
          "three",
          "Tabs",
          tile("layout", "push", shot("push"), "Side", "Makes room for itself"),
          tile("layout", "overlay", shot("over"), "Side, floating", "Opens at the edge"),
          tile("layout", "top", shot("top"), "Top", "One row of tabs"),
        ),
    },
    {
      id: "heard",
      say: `I heard about floe<br>${w("heard")}.`,
      note: "Only if you like. The answer stays on this computer.",
      pick: () => group("three short", "Where you heard about floe", ...HEARD.map(([v, t]) => radio("heard", v, t))),
    },
    { id: "go" },
  ];

  let node = null,
    sheet,
    foot,
    back,
    next,
    label,
    step,
    lines,
    begin,
    skip,
    input,
    size,
    hint,
    pages = [],
    at = 0, // 0 is the poem
    line = 0,
    verse = [],
    timer,
    unseen = [],
    going = false,
    shown = false;

  function build() {
    node = el(`<div id="letter" role="dialog" aria-label="Set up floe"><div class="sheet"></div>
      <section class="pg poem"><div class="in"><div class="lines disp" aria-live="polite"></div>
        <div class="begin" inert><button type="button" class="btn">Make it yours</button><button type="button" class="txt">Keep it as it is</button></div></div>
        <button type="button" class="txt skip">Skip</button></section>
      ${PAGES.slice(0, -1)
        .map(
          (p) => `<section class="pg" data-page="${p.id}" role="group" aria-labelledby="say-${p.id}"><div class="in">
        <h1 id="say-${p.id}">${p.say}</h1><p>${p.note}</p><div class="pick">${p.pick()}</div></div></section>`,
        )
        .join("")}
      <section class="pg go" data-page="go"><form class="in"><label class="disp"><span>take me to </span><span class="blank"><span class="size" aria-hidden="true"></span><input type="text" aria-label="Take me to" aria-describedby="go-hint" autocomplete="off" spellcheck="false" autocapitalize="off" enterkeyhint="go"></span></label><p id="go-hint" role="status"></p></form></section>
      <footer class="foot"><button type="button" class="txt back">Back</button><span class="steps" role="img">${BLOSSOM}</span><button type="button" class="btn next"><span></span><kbd>Enter</kbd></button></footer></div>`);
    const one = (s) => node.querySelector(s);
    [sheet, foot, back, next, step, lines, begin, skip, input, size, hint] = [
      ".sheet",
      ".foot",
      ".back",
      ".next",
      ".steps",
      ".lines",
      ".begin",
      ".skip",
      ".blank input",
      ".blank .size",
      "#go-hint",
    ].map(one);
    label = next.firstChild;
    pages = [...node.querySelectorAll(".pg")];
    wireChoices(node);
    back.onclick = () => turn(at - 1);
    next.onclick = forward;
    begin.firstChild.onclick = () => turn(1);
    begin.lastChild.onclick = () => turn(PAGES.length);
    skip.onclick = (e) => {
      e.stopPropagation();
      recite(verse.length - 1);
    };
    // A click anywhere turns to the next line of the poem.
    pages[0].onclick = (e) => {
      if (!e.target.closest("button") && line < verse.length - 1) recite(line + 1);
    };
    one("form").onsubmit = (e) => {
      e.preventDefault();
      go();
    };
    // The form fills the window, so its paper is part of the blank.
    pages.at(-1).onpointerdown = (e) => {
      if (e.target === input) return;
      e.preventDefault();
      input.focus({ preventScroll: true });
    };
    input.oninput = () => {
      size.textContent = input.value;
      say();
    };
    node.addEventListener("keydown", (e) => {
      if (e.isComposing || e.altKey || e.ctrlKey || e.metaKey) return;
      const button = e.target.closest("button:not([role=radio])");
      if (at === 0) {
        if (["Enter", " ", "ArrowRight"].includes(e.key) && line < verse.length - 1 && !button) {
          e.preventDefault();
          recite(line + 1);
        }
      } else if (e.key === "Enter" && !button && e.target !== input) {
        e.preventDefault();
        forward();
      }
    });
  }

  /* ---------- the poem ---------- */
  // Each line fades out underneath the one that takes its place.
  function recite(i) {
    clearTimeout(timer);
    const last = i === verse.length - 1,
      calm = reduced(),
      time = { duration: calm ? 160 : 900, easing: calm ? "ease" : floeCurve.CSS, fill: "both" };
    for (const old of lines.children) {
      if (old.gone) continue;
      const now = getComputedStyle(old);
      old.gone = old.animate(
        [
          { opacity: now.opacity, transform: now.transform },
          { opacity: 0, transform: calm ? "none" : "translateY(-14px)" },
        ],
        time,
      );
      old.setAttribute("aria-hidden", "true");
      old.gone.onfinish = () => old.remove();
    }
    line = i;
    const n = text("p", verse[i]);
    lines.append(n);
    n.animate(
      [
        { opacity: 0, transform: calm ? "none" : "translateY(14px)" },
        { opacity: 1, transform: "none" },
      ],
      time,
    );
    if (skip.inert !== last) {
      skip.inert = last;
      skip.animate({ opacity: [last ? 1 : 0, last ? 0 : 1] }, { duration: 300, fill: "forwards" });
    }
    if (begin.inert === last) {
      begin.inert = !last;
      const wait = last && !calm ? 500 : 0;
      begin.animate({ opacity: [last ? 0 : 1, last ? 1 : 0] }, { ...time, duration: 500, delay: wait });
    }
    if (last) begin.firstChild.focus({ preventScroll: true });
    else
      timer = setTimeout(() => {
        prepare();
        timer = setTimeout(() => recite(i + 1), 1150);
      }, 1050);
  }
  /* A new computer compiles its first glass, masks and shadows for up to a
     quarter of a second. That happens here, while a line of the poem rests,
     on pages too faint to see, and not halfway through a turn. */
  async function prepare() {
    const now = unseen.shift() || [],
      frame = () => new Promise(requestAnimationFrame);
    for (const i of now) pages[i].classList.add("ready");
    if (now.includes(1)) {
      sheet.classList.add("ready");
      leaves.ready();
    }
    for (let k = 0; k < 4; k++) await frame();
    if (now.includes(1) && !leaves.blowing) leaves.rest();
    unready();
  }
  function unready() {
    for (const n of node?.querySelectorAll(".ready") || []) n.classList.remove("ready");
  }

  /* ---------- turning ---------- */
  const SOFT = "#000 46%,transparent 54%";
  const paper = (i) => (i > 0 && i < PAGES.length ? 1 : 0); // the poem and the last page have none
  function forward() {
    if (at === PAGES.length) go();
    else turn(at + 1);
  }
  function place(i) {
    pages.forEach((p, k) => {
      p.style.visibility = k === i ? "visible" : "hidden";
      p.style.maskImage = p.style.transform = "";
      p.inert = k !== i;
    });
    sheet.style.opacity = paper(i);
    foot.style.opacity = i ? 1 : 0;
  }
  // Turning again before the wind has settled starts from a finished page.
  function land() {
    if (!leaves.blowing) return;
    leaves.settle();
    place(at);
  }
  async function turn(to) {
    if (!shown || going || to < 0 || to > PAGES.length || to === at) return;
    land();
    clearTimeout(timer);
    unready();
    const from = at,
      away = to < from,
      a = pages[from],
      b = pages[to];
    at = to;
    say();
    sync();
    a.inert = true;
    b.inert = false;
    b.style.visibility = "visible";
    foot.inert = !to;
    film.veil.to(paper(to) ? 0 : 1, "brush");
    if (PAGES[to - 1]?.id === "font") for (const f of ["book", "pencil"]) needFont(f);
    if (to === 0) recite(verse.length - 1);
    const angle = away ? 270 : 90;
    if (!reduced()) {
      a.style.maskImage = `linear-gradient(${angle}deg,transparent 46%,#000 54%)`;
      b.style.maskImage = `linear-gradient(${angle}deg,${SOFT})`;
    }
    // Typing can start before the last petal has left.
    const target = b.querySelector("[aria-checked=true],[role=radio][tabindex='0'],input,.begin .btn");
    target?.focus({ preventScroll: true });
    const done = leaves.blow((front, v) => {
      const p = (1.5 - front) / 2,
        x = `${(100 * (away ? 1 - p : p)).toFixed(2)}% 0`,
        sign = away ? -1 : 1;
      a.style.maskPosition = b.style.maskPosition = x;
      a.style.transform = `translateX(${(26 * v * sign).toFixed(2)}px)`;
      b.style.transform = `translateX(${(-26 * (1 - v) * sign).toFixed(2)}px)`;
      sheet.style.opacity = mix(paper(from), paper(to), v);
      foot.style.opacity = mix(from ? 1 : 0, to ? 1 : 0, v);
    }, away);
    if (reduced()) b.animate({ opacity: [0, 1] }, FADE);
    if ((await done) && shown && at === to) place(to);
  }
  function sync() {
    if (!node) return;
    for (const n of node.querySelectorAll(".w")) {
      const now = words[n.dataset.w]();
      if (n.textContent === now) continue;
      const first = !n.textContent;
      n.textContent = now;
      if (!first && !reduced()) n.animate({ opacity: [0, 1] }, { duration: 320, easing: floeCurve.CSS });
    }
    node.querySelector("[data-w=heard]").classList.toggle("none", !prefs.heard_from);
    node.querySelector("[data-w=font]").dataset.face = prefs.font;
    node.querySelector(".when-side").hidden = TOP();
  }
  function say(problem) {
    const last = at === PAGES.length;
    label.textContent = !last ? "Next" : input.value.trim() ? "Go" : "Open a new tab";
    back.style.visibility = at > 1 ? "visible" : "hidden";
    step.setAttribute("aria-label", `Page ${at} of ${PAGES.length}`);
    // One petal for each choice made. The blossom is whole on the last page.
    [...step.firstChild.children].forEach((d, i) => d.classList.toggle("on", i < at - 1));
    hint.classList.toggle("bad", !!problem);
    hint.textContent = problem || "An address, or anything you want to look up.";
  }

  /* ---------- leaving ---------- */
  // The page starts to load before the setup closes, so nothing blank shows in between.
  function go() {
    if (!shown || going || film.playing) return;
    const value = input.value.trim();
    going = true;
    if (value) send({ go: value });
    else finish();
  }
  function arrived() {
    if (going === true && input.value.trim() && active().url !== "about:blank") finish();
  }
  function refuse() {
    if (going !== true) return false;
    going = false;
    say("That address can’t be opened. Try another, or a few words to search for.");
    input.focus({ preventScroll: true });
    input.select();
    return true;
  }
  function finish() {
    if (going === "away") return;
    going = "away";
    land();
    let sent = false;
    const a = pages[at];
    a.style.maskImage = "linear-gradient(90deg,transparent 46%,#000 54%)";
    leaves
      .blow((front, v) => {
        a.style.maskPosition = `${((100 * (1.5 - front)) / 2).toFixed(2)}% 0`;
        foot.style.opacity = 1 - v;
        // Halfway, behind the thickest part of the wind.
        if (v >= 0.4 && !sent) {
          sent = true;
          send({ preferences: { ...prefs, appearance: prefs.appearance || "system", onboarded: true } });
        }
      })
      .then(() => shown || leaves.clear());
  }

  function show() {
    if (!node) build();
    if (shown) return sync();
    shown = true;
    going = false;
    at = 0;
    input.value = size.textContent = "";
    verse = poem();
    lines.replaceChildren();
    begin.inert = true;
    skip.inert = false;
    for (const n of [begin, skip]) for (const a of n.getAnimations()) a.cancel();
    if (!node.isConnected) document.body.append(node);
    node.style.opacity = "";
    node.inert = false;
    unseen = [[4], [3], [1], [2, 6]];
    place(0);
    foot.inert = true;
    updateChoices();
    say();
    film.veil.to(1, "brush");
    node.tabIndex = -1;
    node.focus({ preventScroll: true });
    recite(0);
  }
  function hide() {
    if (!shown || !node) return;
    shown = false;
    clearTimeout(timer);
    node.inert = true;
    if (node.contains(document.activeElement)) document.activeElement.blur();
    const old = node;
    // It is built again for a replay. Nothing of it stays in memory.
    node = null;
    old.animate({ opacity: [1, 0] }, reduced() ? FADE : { duration: 240, easing: floeCurve.CSS, fill: "forwards" }).onfinish =
      () => old.remove();
    if (!leaves.blowing) leaves.clear();
  }

  return {
    show,
    hide,
    sync,
    turn,
    arrived,
    refuse,
    get node() {
      return node;
    },
    get at() {
      return at;
    },
  };
})();
