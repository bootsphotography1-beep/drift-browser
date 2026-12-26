/* Editable onboarding letter over the final frame of the film. */
function showLetter() {
  letterUI.show();
}

function hideLetter() {
  letterUI.hide();
}

const letterUI = (() => {
  /* ---------- the words each blank is written in ---------- */
  const inkWord = (k) => {
    const t = THEMES[k];
    return t ? t.name + " " + t.gloss : k;
  };
  const GLASS = { 1: "frosted glass", 0: "solid paper" };
  const LIGHT = { light: "daylight", dark: "lamplight", system: "the sky outside" };
  const AT = { side: "at the side", top: "along the top" };
  const OPEN = { overlay: "float over the page", push: "push the page aside" };
  const HEARD_WORD = {
    friend: "from a friend",
    x: "on X",
    youtube: "on YouTube",
    reddit: "on Reddit",
    search: "from a search",
    other: "somewhere else",
  };

  const lit = () => prefs.appearance || "system";

  const blanks = {
    theme: {
      word: () => inkWord(prefs.theme),
      items: () =>
        Object.entries(THEMES).map(([v, t]) => ({
          v,
          html: `<span class="k" lang="ja">${t.kanji}</span><span>${t.name}, ${t.gloss}</span>`,
        })),
      current: () => prefs.theme,
    },
    glass: {
      word: () => GLASS[prefs.glass ? 1 : 0],
      items: () => [
        { v: "1", html: "Frosted glass" },
        { v: "0", html: "Solid paper" },
      ],
      current: () => (prefs.glass ? "1" : "0"),
    },
    appearance: {
      word: () => LIGHT[lit()],
      items: () => [
        { v: "light", html: "Daylight (light)" },
        { v: "dark", html: "Lamplight (dark)" },
        { v: "system", html: "The sky outside (system)" },
      ],
      current: () => lit(),
    },
    tabs: {
      word: () => AT[prefs.tab_position] || AT.side,
      items: () => [
        { v: "side", html: "At the side" },
        { v: "top", html: "Along the top" },
      ],
      current: () => prefs.tab_position,
    },
    side: {
      word: () => OPEN[prefs.sidebar_mode] || OPEN.overlay,
      items: () => [
        { v: "overlay", html: "Float over the page" },
        { v: "push", html: "Push the page aside" },
      ],
      current: () => prefs.sidebar_mode,
    },
    heard: {
      word: () => HEARD_WORD[prefs.heard_from] || "somewhere",
      none: () => !prefs.heard_from,
      items: () => HEARD.map(([v, t]) => ({ v, html: t })),
      current: () => prefs.heard_from || "",
    },
  };

  /* ---------- the letter ---------- */
  let node = null,
    card = null,
    input = null,
    lineSide = null,
    dotTabs = null,
    onGlass = null,
    shown = false;
  const drops = [];

  function token(name) {
    const b = blanks[name];
    const wrap = el(
      '<span class="tk"><button type="button" class="tok" role="combobox" aria-haspopup="listbox" aria-expanded="false"><span class="w"></span></button></span>',
    );
    const btn = wrap.firstChild;
    btn.dataset.k = name;
    b.btn = btn;
    b.w = btn.firstChild;
    const d = dropdown({
      trigger: btn,
      items: b.items,
      current: b.current,
      room: () => innerHeight - btn.getBoundingClientRect().bottom - 24,
      pick: (v) => {
        choose(name, v);
        sync();
      },
    });
    wrap.append(d.n);
    drops.push(d);
    return wrap;
  }

  function build() {
    node = el(
      '<div id="letter" role="dialog" aria-label="Set up floe"><div class="card"><div class="say"></div><div class="preview" aria-hidden="true"><i class="page"></i><i class="rail"><b></b><b></b><b></b><b></b></i></div><div class="foot"><p class="note">It is already true. Change any word, or just go.<small>Everything here can be changed later.</small></p><button class="btn go" type="button">Open it <kbd>Enter</kbd></button></div></div></div>',
    );
    node.inert = true;
    card = node.firstChild;
    const say = card.querySelector(".say");
    const line = () => {
      const n = el('<span class="ln"></span>');
      say.append(n);
      return n;
    };
    const words = (n, ...parts) => {
      for (const p of parts) n.append(typeof p === "string" ? document.createTextNode(p) : p);
    };

    const l1 = line();
    words(l1, "I write in ", token("theme"), ",");
    const l2 = line();
    onGlass = el('<span class="lg"></span>');
    words(onGlass, "on ", token("glass"), ", ");
    words(l2, onGlass, "by ", token("appearance"), ".");
    const l3 = line();
    words(l3, "My tabs sit ", token("tabs"));
    dotTabs = el('<span class="p3">.</span>');
    l3.append(dotTabs);
    lineSide = line();
    words(lineSide, "and ", token("side"), ".");
    const l5 = line();
    words(l5, "I heard about floe ", token("heard"), ".");
    const l6 = line();
    l6.classList.add("first");
    input = el(
      '<input type="text" placeholder="a new tab" aria-label="Where to go first" autocomplete="off" spellcheck="false">',
    );
    words(l6, "Take me to ", input);

    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        submit();
      }
    });
    card.querySelector(".go").addEventListener("click", submit);
    // A click on the evening behind the card returns to the line.
    node.addEventListener("pointerdown", (e) => {
      if (e.target === node) input.focus({ preventScroll: true });
    });
  }

  /* Words follow the live preferences; lines that no longer apply fold away. */
  function sync() {
    for (const k in blanks) {
      const b = blanks[k];
      if (!b.btn) continue;
      const w = b.word();
      if (b.w.textContent !== w) b.w.textContent = w;
      b.btn.classList.toggle("none", !!b.none?.());
      b.btn.title = "Change this word";
    }
    const top = prefs.tab_position === "top";
    lineSide.hidden = top;
    dotTabs.hidden = !top;
    card.dataset.tabs = prefs.tab_position;
    card.dataset.open = prefs.sidebar_mode;
  }

  function show() {
    if (!node) build();
    if (shown) return sync();
    sync();
    input.value = "";
    shown = true;
    node.hidden = false;
    node.inert = false;
    if (!node.isConnected) document.body.append(node);
    // The native window controls stay clickable: quiet.css holds #controls
    // above this layer (z-index 72 over the letter's 60).
    for (const a of node.getAnimations({ subtree: true })) a.cancel();
    if (reduced()) {
      card.animate([{ opacity: 0 }, { opacity: 1 }], FADE);
    } else {
      card.animate(
        [
          { opacity: 0, transform: "translateY(14px) scale(.985)" },
          { opacity: 1, transform: "none" },
        ],
        timing("step"),
      );
      [...card.querySelectorAll(".ln, .foot")].forEach((n, i) =>
        n.animate(
          [
            { opacity: 0, transform: "translateY(14px)" },
            { opacity: 1, transform: "none" },
          ],
          { ...timing("step"), delay: 120 + i * 60, fill: "backwards" },
        ),
      );
    }
    input.focus({ preventScroll: true });
  }

  function hide() {
    if (!shown || !node) return;
    shown = false;
    for (const d of drops) d.close();
    node.inert = true;
    if (node.contains(document.activeElement)) document.activeElement.blur();
    for (const a of node.getAnimations({ subtree: true })) a.cancel();
    const gone = card.animate(
      reduced()
        ? [{ opacity: 1 }, { opacity: 0 }]
        : [
            { opacity: 1, transform: "none" },
            { opacity: 0, transform: "translateY(10px) scale(.99)" },
          ],
      reduced() ? FADE : timing("fold"),
    );
    gone.onfinish = gone.oncancel = () => {
      if (!shown) node.hidden = true;
    };
  }

  /* One submit finishes setup, then goes where the line asked, if it asked. */
  function submit() {
    if (!shown || film.playing) return;
    const value = input.value.trim();
    send({ preferences: { ...prefs, appearance: lit(), onboarded: true } });
    hide();
    if (value) send({ go: value });
  }

  addEventListener("resize", () => {
    if (shown) for (const d of drops) if (d.on) d.close();
  });

  return { show, hide };
})();
