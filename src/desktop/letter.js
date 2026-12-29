/* The setup, a quiet card beside the country it is about. It asks only what is
   worth a question: where to look out on, the ink, where the tabs go, how clear
   the glass is, and where to go first. Everything else has a good answer already
   and waits in Settings. Whatever is picked is seen in the country at once.

   One question goes before the next one comes. Nothing moves, nothing flies: a
   page fades out slowly, and after a breath the next fades in. */
function showLetter() {
  letterUI.show();
}
function hideLetter() {
  letterUI.hide();
}

const FONTS = {
  work: { face: "Work Sans" },
  book: { face: "Literata" },
  pencil: { face: "Klee One" },
};

/* The faces of the setup are in the page, but WebKit reads one only when words
   first need it. They are asked for early and waited for, though never for long. */
let faces;
function typefaces() {
  const wanted = [["40px Junicode", "floe"], ["italic 40px Junicode", "floe"], ['40px "Shippori Mincho"', "流氷"]];
  faces ||= Promise.all(wanted.map(([font, words]) => document.fonts.load(font, words))).catch(() => {});
  return Promise.race([faces, new Promise((done) => setTimeout(done, 600))]);
}

const letterUI = (() => {
  /* ---------- the words that follow the choices ---------- */
  // Read the row just marked by updateChoices, including local clicks that the
  // host hasn't acknowledged yet. Keep a single live sentence.
  const marked = (list, part) => node.querySelector(`.${list} [aria-checked="true"] ${part}`)?.textContent;
  const words = {
    scene: () => marked("scenes", "b") || "my own picture",
    theme: () => marked("inks", ".k"),
    tabs: () => (TOP() ? "along the top" : "at the side"),
    clarity: () => clarityLabel(prefs.clarity).toLowerCase(),
  };

  /* ---------- the pages ---------- */
  // The word, and the full stop that follows it when its width changes.
  const w = (k) => `<br><span class="phrase"><span class="w" data-w="${k}"${k === "theme" ? ' lang="ja"' : ""}></span><span class="tail">.</span></span>`;
  // Every choice is a row: a picture of it, its name, and a mark on the one in use.
  const row = (k, v, art, name, about) =>
    radio(k, v, `${art}<span class="says"><b>${name}</b><small>${about}</small></span>${I.check}`, "opt", `${name}, ${about}`);
  // The window in small: four tabs and a page, on the same evening.
  const shot = (cls) =>
    `<span class="shot ${cls}" aria-hidden="true"><i class="web"><b></b><b></b><b></b><b></b></i><i class="rail"><b></b><b></b><b></b><b></b></i></span>`;
  const VIEWS = {
    sakura: "cherry blossom over a still lake",
    bamboo: "a lantern path through the grove",
    alpine: "slow snow and high peaks",
    coast: "harbor lights and long waves",
  };
  // Built with the letter, because only a Mac has the page about passkeys.
  const questions = () => [
    {
      id: "place",
      say: `I look out on${w("scene")}`,
      pick: () =>
        group("rows scenes", "Background", ...Object.entries(VIEWS).map(([k, about]) => row("scene", k, '<canvas aria-hidden="true"></canvas>', PLACES[k].name, about))),
    },
    { id: "ink", say: `I write in${w("theme")}`, pick: () => group("rows inks", "Ink", ...inkTiles()) },
    {
      id: "tabs",
      say: `My tabs sit${w("tabs")}`,
      pick: () =>
        group("rows two", "Tabs", row("tabs", "side", shot("push"), "Side", "a list that can fold away"), row("tabs", "top", shot("top"), "Top", "one strip above the page")),
    },
    {
      id: "clarity",
      say: `My glass is${w("clarity")}`,
      pick: () => `${claritySlider()}<p>This card is made of it. Drag, and look at the view behind.</p>`,
    },
    // Nothing to pick. It says where a passkey sign-in goes until floe can do it.
    ...(state.mac && state.passkeys !== "authorized"
      ? [
          {
            id: "passkeys",
            say: `I use passkeys<br><span class="phrase">in <span class="w">Safari</span><span class="tail">.</span></span>`,
            pick: () => `${passkeyDemo}<p>floe can’t use passkeys on a Mac yet, so it offers Sign in with Safari when a page wants one. Passwords, your password manager and other 2FA still work right here.</p>`,
          },
        ]
      : []),
    { id: "go" },
  ];
  // An address field in small: the chip becomes the offer, and goes back.
  const passkeyDemo = `<div class="asks" aria-hidden="true"><i class="site">${glyph("lock").outerHTML}</i><i class="chip">${glyph("key-round").outerHTML}Passkey help</i><i class="offer">Sign in with Safari</i></div>`;
  let PAGES = [],
    LAST = 0;
  // One petal lights with every page, and the blossom is whole on the last.
  const petals = (page, count) => Math.round((5 * page) / count);

  let node = null,
    sheet,
    foot,
    back,
    next,
    label,
    step,
    slip,
    input,
    hint,
    pages = [],
    at = 0,
    turning = 0, // the number of the turn that is under way
    turns = 0,
    going = false,
    shown = false,
    open = false; // the first page is in

  function build() {
    PAGES = questions();
    LAST = PAGES.length - 1;
    node = el(`<div id="letter" role="dialog" aria-label="Set up floe"><div class="sheet"></div><div class="slip"></div>
      ${PAGES.slice(0, -1)
        .map(
          (p) => `<section class="pg ask" data-page="${p.id}" role="group" aria-labelledby="say-${p.id}">
        <h1 id="say-${p.id}" aria-live="polite" aria-atomic="true">${p.say}</h1><div class="pick">${p.pick()}</div></section>`,
        )
        .join("")}
      <section class="pg go" data-page="go"><form><input type="text" aria-label="Search or enter address" aria-describedby="go-hint" placeholder="${ENGINES[prefs.search]} or address" autocomplete="off" spellcheck="false" autocapitalize="off" enterkeyhint="go"></form><p id="go-hint" role="status"></p></section>
      <footer class="foot"><button type="button" class="txt back">Back</button><span class="steps" role="img">${BLOSSOM}</span><button type="button" class="btn next"><span></span><kbd>Enter</kbd></button></footer></div>`);
    const one = (s) => node.querySelector(s);
    [sheet, slip, foot, back, next, step, input, hint] = [
      ".sheet",
      ".slip",
      ".foot",
      ".back",
      ".next",
      ".steps",
      ".go input",
      "#go-hint",
    ].map(one);
    label = next.firstChild;
    pages = [...node.querySelectorAll(".pg")];
    ice(sheet, { lens: false });
    ice(slip, { band: 17, bend: 30, touch: false });
    input.before(glyph("search"));
    // The sheet lies under the pages, so the light on it is moved from here.
    let lit = 0,
      moved = null;
    node.addEventListener("pointermove", (e) => {
      if (e.target.matches(".clarity input")) return;
      moved = { clientX: e.clientX, clientY: e.clientY };
      lit ||= requestAnimationFrame(() => {
        lit = 0;
        if (shown) sheet?.dispatchEvent(new PointerEvent("pointermove", moved));
      });
    });
    wireChoices(node);
    back.onclick = () => turn(at - 1);
    next.onclick = forward;
    one("form").onsubmit = (e) => {
      e.preventDefault();
      go();
    };
    importPanel.setup(pages[LAST]);
    pages[LAST].onpointerdown = (e) => {
      if (e.target === input || e.target.closest(".setup-import")) return;
      e.preventDefault();
      input.focus({ preventScroll: true });
    };
    input.oninput = () => say();
    node.addEventListener("keydown", (e) => {
      if (e.target.closest(".setup-import") || e.isComposing || e.altKey || e.ctrlKey || e.metaKey) return;
      if (e.key === "Tab" || e.key.startsWith("Arrow")) node.classList.add("keys");
      const button = e.target.closest("button:not([role=radio])");
      if (e.key === "Enter" && !button && e.target !== input) {
        e.preventDefault();
        forward();
      }
    });
    for (const k of Object.keys(VIEWS)) send({ sky: k + "/small" });
  }

  /* A new computer compiles its first glass and shadows for up to a quarter of a
     second. That happens here, on pages too faint to see and before the first of
     them comes in, and not halfway through a turn. */
  async function prepare(mine) {
    const frame = () => new Promise(requestAnimationFrame);
    // The country comes first. It is still being painted for whoever skipped the film.
    await Promise.race([sky.ready(), new Promise((done) => setTimeout(done, 1500))]);
    if (!mine()) return;
    foot.style.opacity = 0;
    for (const n of [sheet, slip, ...pages]) n.classList.add("ready");
    for (let k = 0; k < 8 && mine(); k++) await frame();
    if (!mine()) return;
    for (const n of node.querySelectorAll(".ready")) n.classList.remove("ready");
    place(at);
  }
  // The first page comes in on its glass, over a country that is already there.
  function welcome() {
    open = true;
    const time = reduced() ? FADE : { duration: 760, easing: floeCurve.CSS, fill: "backwards" };
    if (!reduced()) sheet.animate({ "--on": [0, 1] }, time);
    for (const n of [pages[at], foot]) n.animate({ opacity: [0, 1] }, { ...time, delay: reduced() ? 0 : 160 });
    first(pages[at])?.focus({ preventScroll: true });
  }
  const first = (page) => page.querySelector("[aria-checked=true],[role=radio][tabindex='0'],input");

  /* ---------- from one question to the next ---------- */
  // Milliseconds: the question goes, nothing for a breath, the next one comes.
  const OUT = 460,
    BREATH = 70,
    IN = 640;
  const paper = (i) => (i < LAST ? 1 : 0); // the last page has only its field
  function forward() {
    if (at === LAST) go();
    else turn(at + 1);
  }
  // How everything stands when page i is there and nothing is under way.
  function place(i) {
    turning = 0;
    for (const n of [sheet, slip, foot, ...pages]) for (const a of n.getAnimations()) if (a.id === "turn") a.cancel();
    pages.forEach((p, k) => {
      p.style.visibility = k === i ? "visible" : "hidden";
      p.inert = k !== i;
    });
    sheet.style.setProperty("--on", paper(i));
    slip.style.setProperty("--on", 1 - paper(i));
    sheet.style.visibility = paper(i) ? "" : "hidden"; // glass costs the same when it is clear
    slip.style.visibility = paper(i) ? "hidden" : "";
    foot.style.opacity = 1;
    foot.style.visibility = "";
    foot.classList.toggle("last", i === LAST);
  }
  const seen = (n, key = "opacity") => (n.style.visibility === "hidden" ? 0 : +getComputedStyle(n).getPropertyValue(key));
  async function turn(to) {
    // Solid material and reduced transparency have no glass to preview.
    if (!glass && PAGES[to]?.id === "clarity") to += Math.sign(to - at);
    if (!open || going || to < 0 || to > LAST || to === at) return;
    const mine = (turning = ++turns),
      docks = foot.classList.contains("last") !== (to === LAST),
      page = pages[to];
    at = to;
    // Whoever is quick starts from what can be seen now, so nothing ever jumps.
    const parts = [
      ...pages.map((n, i) => [n, "opacity", +(i === to)]),
      [sheet, "--on", paper(to)],
      [slip, "--on", 1 - paper(to)],
      ...(docks ? [[foot, "opacity", 0]] : [[foot, "opacity", 1]]),
    ].map(([n, key, goal]) => ({ n, key, goal, from: seen(n, key) }));
    for (const { n } of parts) for (const a of n.getAnimations()) if (a.id === "turn") a.cancel();
    const slow = reduced() ? 0 : 1,
      wait = Math.max(0, ...parts.filter((p) => p.goal < p.from).map((p) => OUT * p.from)) * slow,
      rest = wait ? BREATH * slow : 0;
    pages.forEach((p) => (p.inert = p !== page));
    for (const { n, key, goal, from } of parts) {
      n.style.visibility = from || goal ? "visible" : "hidden";
      if (goal === from) continue;
      const comes = goal > from;
      n.animate(
        { [key]: [from, goal] },
        {
          id: "turn",
          fill: "both",
          easing: floeCurve.CSS,
          duration: slow ? (comes ? IN * (1 - from) : OUT * from) : comes ? FADE.duration : 0,
          delay: comes ? wait + rest : 0,
        },
      );
    }
    // Typing can start before the page is all there.
    (first(page) || next).focus({ preventScroll: true });
    sync();
    if (!docks) say();
    if (page.dataset.page === "tabs") lookOut();
    const still = () => turning === mine && shown;
    // The buttons have another place on the last page. Nobody sees them move.
    if (docks) {
      if (wait) await over(foot);
      if (!still()) return;
      for (const a of foot.getAnimations()) if (a.id === "turn") a.cancel();
      foot.classList.toggle("last", to === LAST);
      foot.style.opacity = 1;
      say();
      foot.animate({ opacity: [0, 1] }, { id: "turn", fill: "both", easing: floeCurve.CSS, duration: slow ? IN : FADE.duration, delay: rest });
      await over(foot);
    }
    await over(page);
    if (still()) place(to);
  }
  const over = (n) => Promise.allSettled(n.getAnimations().filter((a) => a.id === "turn").map((a) => a.finished));
  function sync() {
    if (!node) return;
    for (const n of node.querySelectorAll("[data-w]")) {
      const now = words[n.dataset.w]();
      if (!now || n.textContent === now) continue;
      if (n.textContent) reword(n, now);
      else n.textContent = now; // it is written before its page is ever seen
    }
  }
  function say(problem) {
    const last = at === LAST;
    relabel(!last ? "Next" : input.value.trim() ? "Go" : "Open a new tab");
    const behind = at > 0;
    back.style.visibility = behind ? "visible" : "hidden"; // eased in letter.css
    back.style.opacity = behind ? 1 : 0;
    // Without glass there is no clarity to ask about.
    const count = PAGES.length - Number(!glass),
      page = last ? count : at + 1,
      lit = petals(page, count);
    step.setAttribute("aria-label", `Page ${page} of ${count}`);
    [...step.firstChild.children].forEach((d, i) => d.classList.toggle("on", i < lit));
    hint.classList.toggle("bad", !!problem);
    reword(hint, problem || "");
  }
  // The button is as wide as its word, and takes the next width with it.
  function relabel(word) {
    if (label.textContent === word) return;
    const from = !shown || seen(foot) < 0.05 ? 0 : next.offsetWidth;
    if (!from) {
      label.textContent = word; // nobody has seen it yet
      return;
    }
    for (const a of next.getAnimations()) if (a.id === "width") a.cancel();
    reword(label, word);
    if (reduced() || next.offsetWidth === from) return;
    const wide = next.animate({ width: [from + "px", next.offsetWidth + "px"] }, { duration: SWAP.in, easing: floeCurve.CSS });
    wide.id = "width";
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
    for (const n of [input.parentNode, slip]) shake(n);
    return true;
  }
  async function finish() {
    if (going === "away") return;
    going = "away";
    // With nowhere to go yet, the field stays and becomes the new tab's.
    const stay = at === LAST && !input.value.trim() && !reduced(),
      time = reduced() ? { ...FADE, fill: "forwards" } : { duration: OUT, easing: floeCurve.CSS, fill: "forwards" },
      out = (n, key = "opacity") => n.animate({ [key]: [seen(n, key), 0] }, time).finished;
    const mine = node;
    await Promise.allSettled([out(foot), ...(stay ? [out(hint)] : [out(pages[at]), out(paper(at) ? sheet : slip, "--on")])]);
    if (!shown || node !== mine) return;
    if (stay) handoff = slip.getBoundingClientRect();
    send({ preferences: { ...prefs, appearance: prefs.appearance || "system", onboarded: true } });
  }

  // The picture for the two small windows.
  async function lookOut() {
    const picture = await sky.postcard();
    if (shown) root.style.setProperty("--sky", `url(${picture})`);
  }

  function show() {
    if (!node) build();
    if (shown) return sync();
    shown = true;
    going = false;
    at = 0;
    input.value = "";
    if (!node.isConnected) document.body.append(node);
    node.inert = false;
    updateChoices();
    say();
    place(0);
    for (const n of [sheet, foot, ...pages]) n.style.visibility = "hidden";
    node.tabIndex = -1;
    node.focus({ preventScroll: true });
    const mine = node,
      here = () => shown && node === mine;
    // A typeface that arrives late would drop into the middle of the first line.
    Promise.all([typefaces(), prepare(here)]).then(() => here() && welcome());
  }
  function hide() {
    if (!shown || !node) return;
    importPanel.leaveSetup();
    shown = open = false;
    turning = 0;
    node.inert = true;
    if (node.contains(document.activeElement)) document.activeElement.blur();
    const old = node;
    // It is built again for a replay. Nothing of it stays in memory.
    node = sheet = slip = foot = back = next = label = step = input = hint = null;
    pages = [];
    root.style.removeProperty("--sky");
    if (handoff) {
      // The new tab puts its own field in the same place in this very frame.
      for (const n of old.querySelectorAll(".go,.slip")) n.remove();
    }
    old.animate({ opacity: [1, 0] }, reduced() ? FADE : { duration: 240, easing: floeCurve.CSS, fill: "forwards" }).onfinish =
      () => old.remove();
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
    // One question is on its way out, or the next on its way in.
    get turning() {
      return !!turning;
    },
    // Its first page has come in and can be turned.
    get open() {
      return open;
    },
  };
})();
