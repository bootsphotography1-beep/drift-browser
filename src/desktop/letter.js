/* The setup, laid over the last frame of the film. A short poem, one line at a
   time, says how floe is already set up. Then only what is worth a question:
   the ink, glass, where the tabs go, and a blank that takes you somewhere. Everything
   else has a good answer already and waits in Settings. */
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
  const kanji = () => `<span lang="ja">${THEMES[prefs.theme].kanji}</span>`;
  const words = {
    theme: () => THEMES[prefs.theme].kanji,
    tabs: () => (TOP() ? "along the top" : "at the side"),
  };
  const poem = () => [
    `I write in ${kanji()},`,
    `by <em>${{ light: "daylight", dark: "lamplight" }[prefs.appearance] || "the sky outside"}</em>,`,
    `my tabs <em>${words.tabs()}</em>.`,
    "It is already true. Change any word.",
  ];

  /* ---------- the pages ---------- */
  const w = (k) => `<span class="w" data-w="${k}"></span>`;
  // The window in small: four tabs and a page, on the same evening.
  const shot = (cls) =>
    `<span class="shot ${cls}" aria-hidden="true"><i class="web"><b></b><b></b><b></b><b></b></i><i class="rail"><b></b><b></b><b></b><b></b></i></span>`;
  const tile = (k, v, art, name) => radio(k, v, `${art}<span class="name">${name}${I.check}</span>`, "opt", name);
  const PAGES = [
    {
      id: "ink",
      say: `I write in ${w("theme").replace("><", ' lang="ja"><')}.`,
      pick: () => group("inks", "Ink", ...inkTiles()),
    },
    {
      id: "tabs",
      say: `My tabs sit ${w("tabs")}.`,
      pick: () =>
        group("two", "Tabs", tile("tabs", "side", shot("push"), "Side"), tile("tabs", "top", shot("top"), "Top")),
    },
    { id: "clarity", say: "Glass clarity", pick: claritySlider },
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
        <h1 id="say-${p.id}">${p.say}</h1><div class="pick">${p.pick()}</div></div></section>`,
        )
        .join("")}
      <section class="pg go" data-page="go"><form class="in"><label class="disp"><span>take me to </span><span class="blank"><span class="size" aria-hidden="true"></span><input type="text" aria-label="Take me to" aria-describedby="go-hint" autocomplete="off" spellcheck="false" autocapitalize="off" enterkeyhint="go"></span></label><p id="go-hint" role="status"></p></form></section>
      <footer class="foot"><button type="button" class="txt back">Back</button><span class="steps" role="img">${PAGES.map(() => "<i></i>").join("")}</span><button type="button" class="btn next"><span></span><kbd>Enter</kbd></button></footer></div>`);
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
    ice(sheet, { lens: false });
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
      if (e.key === "Tab" || e.key.startsWith("Arrow")) node.classList.add("keys");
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

  /* ---------- the camera ---------- */
  // The words stand still. The country behind them slides by a little with every
  // line and every page, and leans with the pointer.
  let lean = [0, 0];
  function gaze() {
    const step = at ? verse.length - 1 + at * 1.6 : line;
    film.look(0.1 - 0.042 * step - 0.012 * lean[0], (at ? 0.02 : 0) - 0.01 * lean[1]);
  }
  /* ---------- the poem ---------- */
  // Each line goes out of focus underneath the one that takes its place.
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
          { opacity: now.opacity, transform: "none", ...(calm ? {} : blurred(0)) },
          { opacity: 0, transform: calm || softens ? "none" : "translateY(-8px)", ...(calm ? {} : blurred(4)) },
        ],
        { ...time, duration: calm ? 160 : 520 },
      );
      old.setAttribute("aria-hidden", "true");
      old.gone.onfinish = () => old.remove();
    }
    line = i;
    const n = el(`<p>${verse[i]}</p>`);
    lines.append(n);
    if (calm) n.animate({ opacity: [0, 1] }, time);
    else if (!softens) {
      // WebKit moves the whole line as one layer, so its letters keep their places.
      n.animate(
        [{ opacity: 0, transform: "translateY(10px)" }, { opacity: 1, transform: "none" }],
        { ...time, duration: 760, delay: i ? 160 : 60 },
      );
    } else {
      // Word by word, keeping spaces as real text nodes so WebKit kerns cleanly.
      const parts = [],
        wordsToInk = [];
      for (const c of [...n.childNodes]) {
        if (c.nodeType === 1 && c.lang) {
          parts.push(c);
          wordsToInk.push(c);
          continue;
        }
        const tag = c.nodeType === 1 ? c.localName : "span";
        for (const chunk of c.textContent.split(/( +)/)) {
          if (!chunk) continue;
          if (/^ +$/.test(chunk)) {
            parts.push(document.createTextNode(chunk));
            continue;
          }
          const span = Object.assign(document.createElement(tag), { textContent: chunk });
          parts.push(span);
          wordsToInk.push(span);
        }
      }
      n.replaceChildren(...parts);
      let k = -1;
      wordsToInk.forEach((p) => {
        // A comma arrives with the word before it.
        if (/[^,.]/.test(p.textContent)) k++;
        p.className = "ink";
        const anim = p.animate(
          [
            { opacity: 0, transform: "translateY(5px)", filter: "blur(4px)" },
            { opacity: 1, transform: "none", filter: "blur(0)" },
          ],
          { ...time, duration: 640, delay: 90 + k * 65 },
        );
        anim.onfinish = () => p.classList.remove("ink");
      });
    }
    gaze();
    if (skip.inert !== last) {
      skip.inert = last;
      skip.animate({ opacity: [last ? 1 : 0, last ? 0 : 1] }, { duration: calm ? 160 : 300, easing: calm ? "ease" : floeCurve.CSS, fill: "forwards" });
    }
    if (begin.inert === last) {
      begin.inert = !last;
      const wait = last && !calm ? 500 : 0;
      begin.animate({ opacity: [last ? 0 : 1, last ? 1 : 0] }, { ...time, duration: 500, delay: wait });
    }
    if (last) {
      begin.firstChild.focus({ preventScroll: true });
      // Whoever skipped the poem gets the rest prepared while they read this line.
      timer = setTimeout(async () => {
        while (unseen.length && !at) await prepare();
      }, 1000);
    } else
      timer = setTimeout(() => {
        prepare();
        timer = setTimeout(() => recite(i + 1), 1150);
      }, 1350);
  }
  /* A new computer compiles its first glass, masks and shadows for up to a
     quarter of a second. That happens here, while a line of the poem rests,
     on pages too faint to see, and not halfway through a turn. */
  async function prepare() {
    const frame = () => new Promise(requestAnimationFrame);
    // The country itself comes first, for whoever skipped the film.
    if (document.querySelector("#film .land.draft")) return frame();
    const now = unseen.shift() || [];
    if (now.includes(2) && !reduced() && !state.mac && glass) prepareTab();
    for (const i of now) pages[i].classList.add("ready");
    if (now.includes(1)) {
      sheet.classList.add("ready");
      leaves.ready();
    }
    for (let k = 0; k < 4; k++) await frame();
    if (now.includes(1) && !leaves.blowing) leaves.rest();
    unready();
  }
  // WebView2 compiles the field's refracted glass and the sidebar blur the
  // first time it paints them. Draw them behind the opaque landscape during
  // the poem, with the same zoom and backdrop as the first blank tab.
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
  const paper = (i) => (i > 0 && i < PAGES.length ? 1 : 0); // the poem and the last page have none
  function forward() {
    if (at === PAGES.length) go();
    else turn(at + 1);
  }
  function place(i) {
    pages.forEach((p, k) => {
      p.style.visibility = k === i ? "visible" : "hidden";
      p.style.maskImage = p.style.transform = p.style.opacity = "";
      p.inert = k !== i;
    });
    sheet.style.setProperty("--on", paper(i));
    sheet.style.visibility = paper(i) ? "" : "hidden"; // glass costs the same when it is clear
    foot.style.opacity = i ? 1 : 0;
  }
  // Turning again before the wind has settled starts from a finished page.
  function land() {
    if (!leaves.blowing) return;
    leaves.settle();
    place(at);
  }
  async function turn(to) {
    // Solid material and reduced transparency have no glass to preview.
    if (!glass && PAGES[to - 1]?.id === "clarity") to += Math.sign(to - at);
    if (!shown || going || to < 0 || to > PAGES.length || to === at) return;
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
    foot.inert = !to;
    film.veil.to(paper(to) ? 0 : 1, "brush");
    if (to === 0) recite(verse.length - 1);
    const angle = away ? 270 : 90;
    if (!reduced() && !state.mac) {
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
      if (state.mac) {
        // WebKit rasterizes the entire page for each moving mask position.
        a.style.opacity = clamp(1 - v * 2);
        b.style.opacity = clamp(v * 2 - 1);
      } else a.style.maskPosition = b.style.maskPosition = x;
      // Words that move by whole pixels tremble. Only the glass needs that.
      a.style.transform = `translateX(${(26 * v * sign).toFixed(2)}px)`;
      b.style.transform = `translateX(${(-26 * (1 - v) * sign).toFixed(2)}px)`;
      sheet.style.setProperty("--on", mix(paper(from), paper(to), v).toFixed(3));
      if (paper(from) !== paper(to)) sheet.style.transform = `translateY(${Math.round((1 - mix(paper(from), paper(to), v)) * 22)}px)`; // integer px prevents WebKit seam lines
      foot.style.opacity = mix(from ? 1 : 0, to ? 1 : 0, v).toFixed(3);
    }, away);
    if (reduced()) b.animate({ opacity: [0, 1] }, FADE);
    if ((await done) && shown && at === to) place(to);
  }
  function sync() {
    if (!node) return;
    for (const n of node.querySelectorAll(".w")) {
      const now = words[n.dataset.w]();
      if (n.textContent === now) continue;
      if (n.textContent) reword(n, now);
      else n.textContent = now; // it is written before its page is ever seen
    }
  }
  function say(problem) {
    const last = at === PAGES.length;
    relabel(!last ? "Next" : input.value.trim() ? "Go" : "Open a new tab");
    const behind = at > 1;
    back.style.visibility = behind ? "visible" : "hidden"; // eased in letter.css
    back.style.opacity = behind ? 1 : 0;
    const count = PAGES.length - Number(!glass);
    step.setAttribute("aria-label", `Page ${Math.min(at, count)} of ${count}`);
    // One mark for each page, filled up to this one.
    [...step.children].forEach((d, i) => {
      d.hidden = i >= count;
      d.classList.toggle("on", i < at);
    });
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
    shake(input.parentNode);
    return true;
  }
  function finish() {
    if (going === "away") return;
    going = "away";
    land();
    let sent = false;
    const a = pages[at],
      footer = foot,
      stay = at === PAGES.length && !input.value.trim() && !reduced() && a.querySelector(".blank");
    // With nowhere to go yet, the line stays and becomes the new tab's.
    if (!stay && !state.mac) a.style.maskImage = "linear-gradient(90deg,transparent 46%,#000 54%)";
    else hint.animate({ opacity: [1, 0] }, { duration: 300, easing: floeCurve.CSS, fill: "forwards" });
    leaves
      .blow((front, v) => {
        if (state.mac && !stay) a.style.opacity = 1 - v;
        else if (!state.mac) a.style.maskPosition = `${((100 * (1.5 - front)) / 2).toFixed(2)}% 0`;
        footer.style.opacity = 1 - v;
        // Halfway, behind the thickest part of the wind.
        if (v >= 0.4 && !sent) {
          sent = true;
          if (stay) handoff = { words: a.querySelector("label span").getBoundingClientRect(), line: lineOfBlank(stay) };
          send({ preferences: { ...prefs, appearance: prefs.appearance || "system", onboarded: true } });
        }
      })
      .then(() => shown || leaves.clear());
  }

  function lineOfBlank(n) {
    const r = n.getBoundingClientRect();
    return new DOMRect(r.x, r.bottom - 0.15 * parseFloat(getComputedStyle(n).fontSize) - 3, r.width, 4);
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
    input.value = size.textContent = "";
    verse = poem();
    lines.replaceChildren();
    begin.inert = true;
    skip.inert = false;
    lookOut();
    for (const n of [begin, skip]) for (const a of n.getAnimations()) a.cancel();
    if (!node.isConnected) document.body.append(node);
    node.style.opacity = "";
    node.inert = false;
    unseen = PAGES.map((_, i) => [i + 1]);
    place(0);
    foot.inert = true;
    updateChoices();
    say();
    film.veil.to(1, "brush");
    node.tabIndex = -1;
    node.focus({ preventScroll: true });
    // A typeface that arrives late would drop into the middle of the first line.
    const mine = verse;
    typefaces().then(() => {
      if (!shown || verse !== mine || lines.children.length) return;
      recite(0);
      skip.animate({ opacity: [0, 1] }, reduced() ? FADE : { duration: 640, delay: 420, easing: floeCurve.CSS, fill: "backwards" });
    });
  }
  function hide() {
    if (!shown || !node) return;
    shown = false;
    clearTimeout(timer);
    clearPreview();
    node.inert = true;
    if (node.contains(document.activeElement)) document.activeElement.blur();
    const old = node;
    // It is built again for a replay. Nothing of it stays in memory.
    node = sheet = foot = back = next = label = step = lines = begin = skip = input = size = hint = null;
    pages = [];
    unseen = [];
    // A new tab uses the same pictures. Any other page has no use for them.
    if (active().url !== "about:blank") sky.clear();
    root.style.removeProperty("--sky");
    if (handoff) {
      // The new tab puts its own words in the same place in this very frame.
      old.querySelector(".go").remove();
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
  };
})();
