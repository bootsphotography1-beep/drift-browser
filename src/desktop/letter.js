/* The setup, laid over the last frame of the film. It asks only what is worth a
   question: the ink, where the tabs go, how clear the glass is, and where to go
   first. Everything else has a good answer already and waits in Settings. */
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
  const words = {
    // Read the card just marked by updateChoices, including local clicks that
    // the host hasn't acknowledged yet. Keep a single live sentence.
    theme: () => node.querySelector('.inks [aria-checked="true"] .k').textContent,
    tabs: () => (TOP() ? "along the top" : "at the side"),
  };

  /* ---------- the pages ---------- */
  // The word, and the full stop that follows it when its width changes.
  const w = (k) => `<span class="phrase"><span class="w" data-w="${k}"${k === "theme" ? ' lang="ja"' : ""}></span><span class="tail">.</span></span>`;
  // The window in small: four tabs and a page, on the same evening.
  const shot = (cls) =>
    `<span class="shot ${cls}" aria-hidden="true"><i class="web"><b></b><b></b><b></b><b></b></i><i class="rail"><b></b><b></b><b></b><b></b></i></span>`;
  const tile = (k, v, art, name) => radio(k, v, `${art}<span class="name">${name}${I.check}</span>`, "opt", name);
  const PAGES = [
    {
      id: "ink",
      say: `I write in ${w("theme")}`,
      pick: () => group("inks", "Ink", ...inkTiles()),
    },
    {
      id: "tabs",
      say: `My tabs sit ${w("tabs")}`,
      pick: () =>
        group("two", "Tabs", tile("tabs", "side", shot("push"), "Side"), tile("tabs", "top", shot("top"), "Top")),
    },
    { id: "clarity", say: "Glass clarity", pick: claritySlider },
    { id: "go" },
  ];
  const LAST = PAGES.length - 1;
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
    timer,
    going = false,
    shown = false,
    open = false; // the first page is in

  function build() {
    node = el(`<div id="letter" role="dialog" aria-label="Set up floe"><div class="sheet"></div><div class="slip"></div>
      ${PAGES.slice(0, -1)
        .map(
          (p) => `<section class="pg" data-page="${p.id}" role="group" aria-labelledby="say-${p.id}"><div class="in">
        <h1 id="say-${p.id}" aria-live="polite" aria-atomic="true">${p.say}</h1><div class="pick">${p.pick()}</div></div></section>`,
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
    let gazeRaf = 0,
      lastMove = null;
    node.addEventListener("pointermove", (e) => {
      if (e.target.matches(".clarity input")) return;
      lastMove = { clientX: e.clientX, clientY: e.clientY };
      if (gazeRaf) return;
      gazeRaf = requestAnimationFrame(() => {
        gazeRaf = 0;
        if (!shown || !sheet || !lastMove) return;
        const { clientX, clientY } = lastMove;
        sheet.dispatchEvent(new PointerEvent("pointermove", { clientX, clientY }));
        lean = [(clientX / innerWidth) * 2 - 1, (clientY / innerHeight) * 2 - 1];
        gaze();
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
  }

  /* ---------- the camera ---------- */
  // The words stand still. The country behind them slides by a little with every
  // page, and leans with the pointer.
  let lean = [0, 0];
  function gaze() {
    film.look(0.1 - 0.067 * at - 0.012 * lean[0], 0.02 - 0.01 * lean[1]);
  }
  /* A new computer compiles its first glass, masks and shadows for up to a
     quarter of a second. That happens here, on pages too faint to see and before
     the first of them comes in, and not halfway through a turn. */
  async function prepare(mine) {
    const frame = () => new Promise(requestAnimationFrame);
    // The country comes first. It is still being painted for whoever skipped the film.
    for (let k = 0; k < 90 && mine() && document.querySelector("#film .land.draft"); k++) await frame();
    if (!mine()) return;
    foot.style.opacity = 0;
    leaves.ready();
    for (const n of [sheet, slip, ...pages]) n.classList.add("ready");
    for (let k = 0; k < 8 && mine(); k++) await frame();
    if (!mine()) return;
    if (!leaves.blowing) leaves.rest();
    unready();
    place(at);
  }
  // The first page comes in on its glass, over an evening that is already there.
  function welcome() {
    open = true;
    const time = reduced() ? FADE : { duration: 640, easing: floeCurve.CSS, fill: "backwards" };
    if (!reduced()) sheet.animate([{ "--on": 0, transform: "translateY(22px)" }, { "--on": 1, transform: "none" }], time);
    for (const n of [pages[at], foot]) n.animate({ opacity: [0, 1] }, { ...time, delay: reduced() ? 0 : 120 });
    pages[at].querySelector("[role=radio][tabindex='0']")?.focus({ preventScroll: true });
    if (!reduced() && !state.mac && glass) timer = setTimeout(prepareTab, 1100);
  }
  // WebView2 compiles the field's refracted glass and the sidebar blur the
  // first time it paints them. Draw them behind the opaque landscape while the
  // first page is read, with the same backdrop as the first blank tab.
  let preview;
  function prepareTab() {
    preview = el('<div class="pane empty" inert aria-hidden="true"></div>');
    preview.append(startPage(state.active));
    panes.before(preview);
    document.body.classList.add("preparing-tab");
    sky.prepare();
    preview.querySelector("form").animate(
      [{ transform: "scale(.4,.05)" }, { transform: "none" }],
      { duration: 820, easing: floeCurve.CSS },
    ).onfinish = clearPreview;
  }
  function clearPreview() {
    if (!preview) return;
    sky.show(false);
    preview.remove();
    preview = null;
    document.body.classList.remove("preparing-tab");
  }
  function unready() {
    for (const n of node?.querySelectorAll(".ready") || []) n.classList.remove("ready");
  }

  /* ---------- turning ---------- */
  const SOFT = "#000 46%,transparent 54%";
  const paper = (i) => (i < LAST ? 1 : 0); // the last page has only its field
  function forward() {
    if (at === LAST) go();
    else turn(at + 1);
  }
  function place(i) {
    pages.forEach((p, k) => {
      p.style.visibility = k === i ? "visible" : "hidden";
      p.style.maskImage = p.style.transform = p.style.opacity = "";
      p.inert = k !== i;
    });
    sheet.style.setProperty("--on", paper(i));
    slip.style.setProperty("--on", 1 - paper(i));
    sheet.style.visibility = paper(i) ? "" : "hidden"; // glass costs the same when it is clear
    slip.style.visibility = paper(i) ? "hidden" : "";
    foot.style.opacity = 1;
    foot.style.visibility = "";
  }
  // Turning again before the wind has settled starts from a finished page.
  function land() {
    if (!leaves.blowing) return;
    leaves.settle();
    place(at);
  }
  async function turn(to) {
    // Solid material and reduced transparency have no glass to preview.
    if (!glass && PAGES[to]?.id === "clarity") to += Math.sign(to - at);
    if (!open || going || to < 0 || to > LAST || to === at) return;
    land();
    clearTimeout(timer);
    clearPreview();
    unready();
    const from = at,
      away = to < from,
      a = pages[from],
      b = pages[to];
    at = to;
    gaze();
    say();
    sync();
    a.inert = true;
    b.inert = false;
    b.style.visibility = "visible";
    if (paper(from) || paper(to)) sheet.style.visibility = "";
    if (!paper(from) || !paper(to)) slip.style.visibility = "";
    const angle = away ? 270 : 90;
    if (!reduced() && !state.mac) {
      a.style.maskImage = `linear-gradient(${angle}deg,transparent 46%,#000 54%)`;
      b.style.maskImage = `linear-gradient(${angle}deg,${SOFT})`;
    }
    // Typing can start before the last petal has left.
    const target = b.querySelector("[aria-checked=true],[role=radio][tabindex='0'],input");
    target?.focus({ preventScroll: true });
    const done = leaves.blow((front, v) => {
      const p = (1.5 - front) / 2,
        x = `${(100 * (away ? 1 - p : p)).toFixed(2)}% 0`,
        sign = away ? -1 : 1;
      if (state.mac) {
        // WebKit rasterizes the entire page for each moving mask position.
        a.style.opacity = clamp(1 - v * 2);
        b.style.opacity = clamp(v * 2 - 1);
      } else a.style.maskPosition = b.style.maskPosition = x;
      // Words that move by whole pixels tremble. Only the glass needs that.
      a.style.transform = `translateX(${(26 * v * sign).toFixed(2)}px)`;
      b.style.transform = `translateX(${(-26 * (1 - v) * sign).toFixed(2)}px)`;
      const on = mix(paper(from), paper(to), v);
      sheet.style.setProperty("--on", on.toFixed(3));
      slip.style.setProperty("--on", (1 - on).toFixed(3));
      if (paper(from) !== paper(to)) sheet.style.transform = `translateY(${Math.round((1 - on) * 22)}px)`; // integer px prevents WebKit seam lines
    }, away);
    if (reduced()) b.animate({ opacity: [0, 1] }, FADE);
    if ((await done) && shown && at === to) place(to);
  }
  function sync() {
    if (!node) return;
    for (const n of node.querySelectorAll("[data-w]")) {
      const now = words[n.dataset.w]();
      if (n.textContent === now) continue;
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
      page = Math.min(at + 1, count),
      lit = petals(page, count);
    step.setAttribute("aria-label", `Page ${page} of ${count}`);
    [...step.firstChild.children].forEach((d, i) => d.classList.toggle("on", i < lit));
    hint.classList.toggle("bad", !!problem);
    reword(hint, problem || "");
  }
  // The button is as wide as its word, and takes the next width with it.
  function relabel(word) {
    if (label.textContent === word) return;
    const from = foot.inert || !shown ? 0 : next.offsetWidth;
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
  function finish() {
    if (going === "away") return;
    going = "away";
    land();
    let sent = false;
    const a = pages[at],
      footer = foot,
      glassy = paper(at) ? sheet : slip,
      stay = at === LAST && !input.value.trim() && !reduced();
    // With nowhere to go yet, the field stays and becomes the new tab's.
    if (!stay && !state.mac) a.style.maskImage = "linear-gradient(90deg,transparent 46%,#000 54%)";
    else hint.animate({ opacity: [1, 0] }, { duration: 300, easing: floeCurve.CSS, fill: "forwards" });
    leaves
      .blow((front, v) => {
        if (state.mac && !stay) a.style.opacity = 1 - v;
        else if (!state.mac) a.style.maskPosition = `${((100 * (1.5 - front)) / 2).toFixed(2)}% 0`;
        footer.style.opacity = 1 - v;
        if (!stay) glassy.style.setProperty("--on", 1 - v);
        // Halfway, behind the thickest part of the wind.
        if (v >= 0.4 && !sent) {
          sent = true;
          if (stay) handoff = slip.getBoundingClientRect();
          send({ preferences: { ...prefs, appearance: prefs.appearance || "system", onboarded: true } });
        }
      })
      .then(() => shown || leaves.clear());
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
    lookOut();
    if (!node.isConnected) document.body.append(node);
    node.style.opacity = "";
    node.inert = false;
    updateChoices();
    say();
    place(0);
    for (const n of [sheet, foot, ...pages]) n.style.visibility = "hidden";
    gaze();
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
    clearTimeout(timer);
    clearPreview();
    node.inert = true;
    if (node.contains(document.activeElement)) document.activeElement.blur();
    const old = node;
    // It is built again for a replay. Nothing of it stays in memory.
    node = sheet = slip = foot = back = next = label = step = input = hint = null;
    pages = [];
    // A new tab uses the same pictures. Any other page has no use for them.
    if (active().url !== "about:blank") sky.clear();
    root.style.removeProperty("--sky");
    if (handoff) {
      // The new tab puts its own field in the same place in this very frame.
      for (const n of old.querySelectorAll(".go,.slip")) n.remove();
    }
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
    // Its first page has come in and can be turned.
    get open() {
      return open;
    },
  };
})();
