const glyphNames = {
  back:"arrow-left", forward:"arrow-right", reload:"refresh-cw", close:"x",
  maximize:"square", restore:"square", minimize:"minus", settings:"settings-2",
  split:"columns-2", sidebar:"panel-left", sleep:"history",
  next:"skip-forward", sound:"volume-2", muted:"volume-x",
};
function glyph(name) {
  const key = glyphNames[name] || name || "search";
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox","0 0 24 24");
  svg.dataset.i = key;
  svg.setAttribute("aria-hidden","true");
  svg.innerHTML = LUCIDE[key];
  return svg;
}
const mediaNight = matchMedia("(prefers-color-scheme: dark)");
const isNight = () => prefs.appearance === "dark" || (prefs.appearance !== "light" && mediaNight.matches);
let edge;
function appearance() {
  root.style.colorScheme = isNight() ? "dark" : "light";
  root.toggleAttribute("data-night",isNight());
  film.tint();
  if (floating) return;
  sky.tint();
  const paper = THEMES[prefs.theme][isNight() ? "dark" : "light"].canvas;
  if (paper !== edge) send({ edge: parseInt((edge = paper).slice(1), 16) });
  if (state && !floating && started) drawLater();
}
mediaNight.addEventListener("change",appearance);
function text(tag, value) {
  const node = document.createElement(tag);
  node.textContent = value;
  return node;
}
function button(label, action) {
  const node = document.createElement("button");
  node.title = label;
  node.setAttribute("aria-label", label);
  node.onclick = action;
  return node;
}
for (const b of document.querySelectorAll("[data-icon]")) {
  b.prepend(glyph(b.dataset.icon));
  b.title = b.getAttribute("aria-label") || b.textContent;
}
let mode = "",
  index = 0,
  rows = [],
  timer;
const sidebar = document.querySelector("aside");
const address = $("address");

const panes = $("panes"),
  vertical = $("vertical"),
  horizontal = $("horizontal");
const active = () => state.tabs.find((t) => t.id === state.active);
const locationText = () => (active().url.startsWith("about:blank") ? "" : active().url);

const noted = S(
  0,
  (o) =>
    put($("message"), {
      opacity: o,
      visibility: o > 0.002 ? "visible" : "hidden",
      transform: `translate(-50%,${((o - 1) * 4).toFixed(2)}px)`,
    }),
  "ratio",
);
noted.set(0);
// Without words, the last notice leaves early: it is no longer true.
window.notice = (message) => {
  const leave = async () => {
    if (await noted.to(0, "menu")) $("message").textContent = "";
  };
  clearTimeout(timer);
  if (!message) return leave();
  $("message").textContent = message;
  noted.to(1, "menu");
  timer = setTimeout(leave, 3200);
};
// What was typed last, so an address that cannot be opened can be put right.
let tried = "";
function shake(node) {
  if (reduced()) return;
  node.animate(
    { transform: [0, -7, 6, -4, 2, 0].map((x) => `translateX(${x}px)`) },
    { duration: 340, easing: floeCurve.CSS },
  );
}
window.invalidAddress = () => {
  if (letterUI.refuse()) return;
  notice("That address can’t be opened. Try another, or a few words to search for.");
  const form = views.find((v) => v.id === state.active && v.kind === "start")?.page.querySelector("form"),
    typed = form?.querySelector("input");
  if (typed?.value.trim()) {
    typed.focus({ preventScroll: true });
    typed.select();
    return shake(form);
  }
  openBar("url");
  if (tried) address.value = tried;
  address.select();
  shake($("field"));
};
function expand(el, open) {
  el.classList.toggle("open", open);
  el.inert = !open;
}
/* The command view fades, rises 6 px and grows from .985. It stays visible and
   focusable from the first frame, so nothing typed early is lost. */
const palette = S(
  0,
  (o) => {
    put(document.body, {
      opacity: o,
      transform: o < 1 ? `translateY(${((1 - o) * 6).toFixed(2)}px) scale(${mix(0.985, 1, o).toFixed(4)})` : "",
    });
    if (!state || state.menu || state.login) return;
    const k = mix(0.985, 1, o),
      w = (innerWidth - 16) * k,
      h = (innerHeight - 16) * k;
    underlay((innerWidth - w) / 2, (innerHeight - h) / 2 + (1 - o) * 6, w, h, 16, clamp(o));
  },
  "ratio",
);
/* A command view lies over a page, which only the system can blur. The host
   keeps a sheet of glass under the panel and moves it with every frame. */
let slabbed = "";
function underlay(...shape) {
  if (!floating || !state?.mac) return;
  const key = JSON.stringify(shape.map((n) => +n.toFixed(2)));
  if (key !== slabbed) send({ slab: JSON.parse((slabbed = key)) });
}
let exiting = false;
const dropped = () => (state?.menu?.downloads ? downloads : containers);
function finish(action) {
  if (!floating) {
    dismiss();
    if (action) send(action);
    return;
  }
  if (exiting) return;
  exiting = true;
  dropped().close();
  menus.close();
  // A hidden view gets no frames. Never let that keep the command waiting.
  const late = new Promise((done) => setTimeout(done, 260));
  const gone = document.body.classList.contains("popup") ? Promise.all([dropped().done, menus.done]) : palette.to(0, "palette");
  Promise.race([gone, late]).then(() => send(action || "dismiss"));
}
function dismiss() {
  mode = "";
  closeSuggestions();
  address.placeholder = "Search or enter address";
  address.value = locationText();
  address.blur();
  if (!floating && started && railMode === "hover" && !hovering) updateWidth();
}
const pointer = S(0, (y) => put(pointer.n, { transform: `translateY(${y.toFixed(2)}px)` }));
pointer.n = el('<i class="hl" aria-hidden="true"></i>');
function highlight(n, jump) {
  pointer.n.hidden = !rows.length || n === null;
  if (pointer.n.hidden) {
    index = -1;
    editor.removeAttribute("aria-activedescendant");
    return;
  }
  index = (n + rows.length) % rows.length;
  const options = [...$("results").querySelectorAll("button")];
  options.forEach((b, i) => {
    b.classList.toggle("chosen", i === index);
    b.setAttribute("aria-selected", i === index);
  });
  const selected = options[index];
  editor.setAttribute("aria-activedescendant", selected.id);
  jump ? pointer.set(selected.offsetTop) : pointer.to(selected.offsetTop, "press");
  selected.scrollIntoView({ block: "nearest" });
}

function commandRows(query) {
  const normalize = (s) =>
    s
      .normalize("NFD")
      .replace(/[\u0300-\u036f]/g, "")
      .toLowerCase();
  const actions = [
    ["New tab", "new", primary + "T"],
    ...(state.canRestore ? [["Reopen closed tab", "restore"]] : []),
    [state.panes.length > 1 ? "Exit Split View" : "Open Split View", "split", primary + "D"],
    ...(state.panes.length > 1
      ? menuFor({ pane: state.active })
          .filter((x) => x.act.tile)
          .map((x) => [x.say, x.act])
      : []),
    ...(state.panes.length > 1 ? [["Take this pane out of Split View", { unsplit: state.active }]] : []),
    ...(state.panes.length < 4
      ? state.tabs
          .filter((t) => !state.panes.includes(t.id))
          .map((t) => ["Split with " + t.title, { dropTab: t.id }])
      : []),
    [active().pinned ? "Unpin this tab" : "Pin this tab", { pin: state.active }],
    ...(state.tabs.some((t) => !t.pinned) ? [["Close all unpinned tabs", "closeAll"]] : []),
    ["Create Folder", { addFolder: [false, null] }],
    ["Pin Folder", { addFolder: [true, null] }],
    ["Downloads", "downloads", primary + "J"],
    ["Settings", "settings", primary + ","],
    ...(state.mac ? [["Passkey help", "passkeys"]] : []),
    ["Replay setup", "replay"],
    ...(state.containers ? [["New container", "createContainer"]] : []),
    [
      TOP() ? "Move tabs to the side" : "Move tabs to the top",
      { preferences: change("tabs", TOP() ? "side" : "top") },
    ],
    ...(state.material
      ? [
          [
            prefs.glass ? "Use solid paper" : "Use frosted glass",
            { preferences: change("glass", prefs.glass ? "0" : "1") },
          ],
        ]
      : []),
    ...(!TOP()
      ? [
          ["Change sidebar mode", "sidebar", primary + "S"],
          [
            prefs.sidebar_mode === "push" ? "Sidebar: float over the page" : "Sidebar: make room for it",
            { preferences: change("side", prefs.sidebar_mode === "push" ? "overlay" : "push") },
          ],
        ]
      : []),
    ...Object.entries(THEMES).map(([id, t]) => [
      "Ink: " + t.name + ", " + t.gloss,
      { preferences: change("theme", id) },
      t.kanji,
    ]),
    ...state.spaces.map(([id, name]) => ["Switch to " + name, { workspace: id }]),
    ...state.spaces
      .filter(([id]) => id !== state.current)
      .map(([id, name]) => ["Move to " + name + " and reload", { moveTab: [state.active, id] }]),
    ...(!query ? state.tabs.map((t) => [t.title, { select: t.id }, t.asleep ? "Sleeping" : "Tab"]) : []),
  ];
  return actions.filter(([label, , hint]) =>
    normalize(label + " " + (hint || "")).includes(normalize(query)),
  );
}

// One listbox per chrome document. A newer edit, blur or container change
// invalidates outstanding replies before they can replace the current rows.
const suggestionMenu = $("menu");
if (!floating) ice(suggestionMenu, { lens: false, touch: false });
suggestionMenu.onmousedown = e => e.preventDefault();
let editor = null, revision = 0, historyTimer, importedHistory = null, lastHits = [];
function closeSuggestions() {
  clearTimeout(historyTimer);
  importedHistory = null;
  lastHits = [];
  revision++;
  editor?.setAttribute("aria-expanded", "false");
  editor?.removeAttribute("aria-activedescendant");
  editor = null;
  rows = [];
  index = -1;
  expand(suggestionMenu, false);
}
function positionSuggestions() {
  if (!editor || floating) return;
  const field = editor.parentElement.getBoundingClientRect();
  const bottom = editor.closest(".pane")?.getBoundingClientRect().bottom ?? innerHeight;
  const top = field.bottom + 6;
  // Below the search of a new tab the rows continue its columns.
  const start = editor.closest(".start form"), columns = start && getComputedStyle(start);
  suggestionMenu.style.setProperty("--lead", columns ? parseFloat(columns.paddingLeft) - 6 + "px" : "8px");
  suggestionMenu.style.setProperty("--between", columns ? columns.columnGap : "8px");
  put(suggestionMenu, {
    left: field.left + "px", top: top + "px", width: field.width + "px",
    maxHeight: Math.max(0, bottom - top - 10) + "px",
  });
}
function suggest(input) {
  const query = input.value.trim();
  clearTimeout(historyTimer);
  if (!query && !floating) return closeSuggestions();
  if (editor !== input) closeSuggestions();
  editor = input;
  const request = ++revision;
  index = -1;
  rows = [];
  importedHistory = null;
  lastHits = [];
  if (!query) return receiveSuggestions(request, []);
  send({ suggest: [request, state.current, state.active, floating, query] });
  if (floating) {
    historyTimer = setTimeout(() => {
      if (request === revision && editor === input && mode === "commands")
        send({ searchHistory: query });
    }, 100);
  }
}
window.historyMatches = (id, query, matches) => {
  if (
    floating &&
    state.current === id &&
    mode === "commands" &&
    editor === address &&
    editor.value.trim() === query &&
    matches.length
  ) {
    importedHistory = { id, query, matches };
    renderSuggestions(revision, lastHits, index >= 0 ? index : 0);
  }
};
window.receiveSuggestions = (request, hits) => {
  if (request !== revision || !editor || editor !== document.activeElement) return;
  lastHits = hits;
  renderSuggestions(request, hits, floating ? 0 : null);
};
function renderSuggestions(request, hits, selected) {
  const query = editor.value.trim();
  const seen = new Set(hits.filter(h => !h.tab && !h.search).map(h => h.value));
  rows = hits.map(({title, value, search, tab}) => [
    title, tab ? {select:tab} : {go:value},
    tab ? "Switch to tab" : search ? "Search" : value.replace(/^https?:\/\//, ""),
    value, tab ? "globe" : search ? "search" : "history",
  ]);
  if (floating) rows.push(...commandRows(query));
  if (query) rows.push([query, {go:query}, "Go or search", null, "external-link"]);
  if (
    floating &&
    importedHistory &&
    importedHistory.id === state.current &&
    importedHistory.query === query
  ) {
    for (const { title, url } of importedHistory.matches) {
      if (!seen.has(url)) {
        seen.add(url);
        rows.push([title ? title + " · " + url : url, { go: url }, "History"]);
      }
    }
  }
  positionSuggestions();
  expand(suggestionMenu, true);
  editor.setAttribute("aria-expanded", "true");
  $("results").scrollTop = 0;
  $("results").replaceChildren(
    pointer.n,
    ...rows.map(([label, action, key, value, symbol], i) => {
      const b = button(label, () => {
        if (request === revision) finish(action);
      });
      b.tabIndex = -1;
      b.setAttribute("aria-selected", "false");
      if (symbol) {
        b.className = "suggestion";
        b.title = !value || label === value ? label : label + " — " + value;
        b.setAttribute("aria-label", label + ", " + key);
      }
      b.id = "result-" + i;
      b.setAttribute("role", "option");
      const icon =
        typeof action === "string"
          ? { new: "plus", split: "split", sidebar: "sidebar", settings: "settings", passkeys: "key-round", downloads: "download", restore:"undo-2" }[action]
          : action.dropTab || action.unsplit || action.tile ? "split" : action.addFolder ? "folder-plus" : action.go ? "external-link" : action.select ? "history" : action.workspace
            ? "layers"
            : action.pin
              ? "pin"
              : "search";
      const tab = action.select && state.tabs.find(t => t.id === action.select);
      const mark = tab ? el('<i class="mark"></i>') : glyph(symbol || icon);
      if (tab) drawMark(mark, tab, false);
      b.append(mark, text("span", label));
      if (key) {
        // A shortcut is drawn as the keys it is made of, as in Settings.
        const keys = !symbol && key.startsWith(primary) && [primary.replace("+", ""), key.slice(primary.length)];
        const hint = keys ? el('<span class="binding"></span>') : text("kbd", key);
        if (keys) hint.append(...keys.map((k) => text("kbd", k)));
        if (!symbol && label.startsWith("Ink:")) {
          hint.lang = "ja";
          hint.className = "k";
        }
        b.append(hint);
      }
      return b;
    }),
  );
  highlight(selected, true);
}
window.openBar = (kind) => {
  if (!floating && !TOP() && railMode !== "wide") {
    hovering = true;
    updateWidth();
  }
  mode = kind;
  closeSuggestions();
  const commands = mode === "commands";
  address.value = commands ? "" : locationText();
  address.placeholder = commands ? "Search tabs, commands or the web" : "Search or enter address";
  if (document.activeElement !== address) address.focus();
  address.select();
  if (commands) suggest(address);
};
address.onfocus = () => {
  if (!mode && state) openBar("url");
};
function autocomplete(input) {
  input.setAttribute("role", "combobox");
  input.setAttribute("aria-controls", "results");
  input.setAttribute("aria-autocomplete", "both");
  input.setAttribute("aria-expanded", "false");
  input.oninput = () => suggest(input);
  input.onblur = () => {
    if (editor === input && !floating) closeSuggestions();
    if (input === address && mode === "url") dismiss();
  };
  input.onkeydown = e => {
    if (e.isComposing) return;
    const selected = editor === input && rows[index];
    if (e.key === "Enter") {
      if (!selected && !input.value.trim()) return;
      e.preventDefault();
      if (input === address) tried = input.value;
      finish(selected ? selected[1] : { go: input.value });
    } else if (e.key === "Escape" && editor === input && !floating) {
      e.preventDefault();
      e.stopPropagation();
      closeSuggestions();
    } else if (editor === input && rows.length) {
      if (e.key === "ArrowUp" || e.key === "ArrowDown") {
        e.preventDefault();
        const up = e.key === "ArrowUp";
        highlight(index < 0 ? (up ? rows.length - 1 : 0) : index + (up ? -1 : 1), index < 0);
      } else if (e.key === "Tab" && !e.shiftKey) {
        const value = (selected || rows[0])[3];
        if (!value || value === input.value) return;
        e.preventDefault();
        input.value = value;
        input.setSelectionRange(value.length, value.length);
        if (index < 0) highlight(0, true);
      }
    }
  };
}
autocomplete(address);
document.addEventListener("keydown", (e) => {
  if (e.isComposing) return;
  if (film.playing && ["Escape", "Enter", " "].includes(e.key)) {
    e.preventDefault();
    film.cut();
    return;
  }
  if (e.key === "Escape") {
    if (drag) return cancelDrag();
    if (tileDrag) return dropTile(false);
    if (state?.setup && !floating) return;
    finish();
  }
});
document.addEventListener("pointerdown", (e) => {
  if (mode && !e.target.closest("#field,#menu")) finish();
});
window.addEventListener("blur", () => {
  // Sign-in redirects can move focus back to the page.
  if (state && !state.login?.save && (mode || floating)) finish();
});

// The native title area and the navigation controls share a single row.
window.maximized = (on) => {
  document.body.classList.toggle("maximized", on);
  $("maximize").replaceChildren(glyph(on ? "restore" : "maximize"));
  $("maximize").title = on ? "Restore" : "Maximize";
  $("maximize").setAttribute("aria-label", $("maximize").title);
};
const topBar = $("bar");
topBar.onmousedown = (e) => {
  if (!floating && e.button === 0 && !e.target.closest("button,input,#field")) {
    send(e.detail === 2 ? "maximize" : "move");
  }
};
if (!floating && !navigator.platform.includes("Mac")) {
  for (const edge of ["n", "ne", "e", "se", "s", "sw", "w", "nw"]) {
    const handle = document.createElement("div");
    handle.className = "resize " + edge;
    handle.style.cursor = edge + "-resize";
    handle.onmousedown = (e) => {
      if (e.button === 0) send({ resize: edge });
    };
    document.body.append(handle);
  }
}

$("top-drag").onmousedown = topBar.onmousedown;

for (const key of [
  "back",
  "forward",
  "reload",
  "new",
  "split",
  "settings",
  "passkeys",
  "minimize",
  "maximize",
  "closeWindow",
]) {
  $(key).onclick = () => send(key);
}
$("toggle").onclick = () => cycleSidebar();
$("find").onclick = () => send("palette");
$("new").querySelector("kbd").textContent = primary + "T";

// The system's typeface is always there. The others arrive from the host the first time they are shown.
const fontsHeld = new Set(["plain"]);
function needFont(k) {
  if (fontsHeld.has(k)) return;
  fontsHeld.add(k);
  send({ font: k });
}
window.receiveFont = (k, data) => {
  const { face } = FONTS[k];
  fontsHeld.add(k);
  if ([...document.fonts].some((f) => f.family.replaceAll('"', "") === face)) return;
  document.fonts.add(
    new FontFace(face, "url(data:font/woff2;base64," + data + ")", {
      weight: { work: "400 600", book: "500 700", pencil: "400 700" }[k],
      display: "block",
    }),
  );
};
let inkTimer, glassTimer;
function ink() {
  if (wiping) return;
  clearTimeout(inkTimer);
  root.classList.add("inking");
  inkTimer = setTimeout(() => root.classList.remove("inking"), 440);
}
const solid = matchMedia(
  "(prefers-reduced-transparency: reduce), (prefers-contrast: more), (forced-colors: active)",
);
let glass;
function applyPreferences() {
  root.dataset.theme = prefs.theme;
  root.dataset.font = prefs.font;
  appearance();
  const next = prefs.glass && !solid.matches;
  if (next !== glass) {
    glass = next;
    clearTimeout(glassTimer);
    if (next) send({ glass: true });
    else glassTimer = setTimeout(() => send({ glass: false }), reduced() ? 0 : 400);
    document.body.classList.toggle("glass", glass);
  }
  updateChoices();
  updateWidth();
}
solid.addEventListener("change", () => {
  if (state && !floating) applyPreferences();
});
/* The graphics card builds a program for everything in a frame before it shows the
   next one. So what a person waits for goes first. A window that opens with a page
   (`data-early`, set by the host) draws nothing until the page has had its first
   frame, or takes too long to come. On a new tab the field and the tabs are drawn
   first, and the scenery fades in right behind them. */
const FIRST = 120,
  PAINT = 400; // for its first frame, once it is ready
let early;
function giveWay() {
  if (!("early" in root.dataset)) return;
  clearTimeout(early);
  early = setTimeout(appear, PAINT);
}
function appear() {
  clearTimeout(early);
  delete root.dataset.early;
  root.inert = false;
  if (!early || reduced() || (!TOP() && railMode !== "wide")) return;
  // In a fresh profile the GPU can spend longer on the first sidebar frame
  // than the whole fade. Start its clock when that frame actually paints.
  const fade = document.body.animate({ opacity: [0.25, 1] }, { duration: FIRST, easing: "ease-out" });
  fade.pause();
  const painted = new PerformanceObserver(play);
  const fallback = setTimeout(play, 600);
  painted.observe({ type: "paint", buffered: true });
  function play() {
    painted.disconnect();
    clearTimeout(fallback);
    fade.play();
  }
}
function dawn() {
  const rise = () => delete root.dataset.dawn;
  let frames = 3; // by the third, the first one with a state is on the screen
  root.dataset.dawn = "";
  requestAnimationFrame(function next() {
    --frames ? requestAnimationFrame(next) : rise();
  });
  setTimeout(rise, 1500); // a hidden window has no frames
}
// A discovery hint only. The command is also available on every Mac tab.
// No page script watches or wraps navigator.credentials.
function showPasskeyHelp(address) {
  if (!address.startsWith("https://")) return false;
  const { hostname, pathname } = new URL(address);
  return /^(auth|accounts|login|signin)\./i.test(hostname) ||
    /\/(login|sign-in|signin|passkeys?|webauthn)(\/|$)/i.test(pathname);
}
window.render = (next) => {
  const prev = state;
  if (!prev && !floating && !next.setup) dawn();
  if ("early" in root.dataset) {
    const page = !floating && !next.mac && !next.setup && next.tabs.find((t) => t.id === next.active);
    if (!page?.fresh) appear();
    else early ||= setTimeout(appear, FIRST);
  }
  if (prev && prev.current !== next.current) $("results").replaceChildren();
  state = next;
  if (prev && prev.prefs.theme !== next.prefs.theme) ink();
  prefs = newest(state);
  if (state.setup) prefs.onboarded = false;
  root.dataset.theme = prefs.theme;
  root.dataset.font = prefs.font;
  appearance();
  document.body.classList.toggle("mac", state.mac);
  if (floating) {
    const transparent = prefs.glass && !solid.matches;
    document.body.classList.toggle("glass", transparent);
    paintClarity(transparent ? prefs.clarity : 50, root, transparent ? prefs.clarity / 100 : 1);
    // This view is kept between uses, so start clean every time.
    exiting = false;
    slabbed = "";
    mode = "";
    containers.reset();
    containers.reset();
    downloads.reset();
    menus.reset();
    palette.set(0);
    document.body.classList.toggle("popup", !!state.menu || !!state.login);
    document.querySelector(".login-offer")?.remove();
    if (state.login) {
      palette.set(1);
      showLoginOffer(state.login);
      return;
    }
    if (state.menu?.about) {
      palette.set(1);
      const { about, x, y, width, height } = state.menu;
      if (!menus.open(about, { x, y, w: width, h: height }, { x: 6, y: 4, w: innerWidth - 12, h: innerHeight - 10 })) finish();
    } else if (state.menu) {
      palette.set(1);
      if (state.menu.downloads) return downloads.open();
      // The label it grows from is under this view, at the same place.
      put(space, { left: state.menu.x - 6 + "px", width: state.menu.width + "px" });
      space.focus({ preventScroll: true });
      containers.open(state.menu.create);
    } else {
      openBar("commands");
      palette.to(1, "palette");
    }
    return;
  }
  $("passkeys").hidden = !state.mac || state.setup || !showPasskeyHelp(active().url);
  security.update(state.shield);
  state.slots = placesIn(state.shape, state.panes.length);
  maximized(state.maximized);
  if (prev?.setup !== state.setup) setup(state.setup);
  const switched = prev?.active !== state.active || prev?.current !== state.current;
  if (switched && prev) window.lockPasswords(true);
  if (switched) dismiss();
  else if (!mode && !editor && address.value !== locationText()) address.value = locationText();
  // A split keeps its dividers for as long as it lives, also out of sight.
  const kin = prev?.current === state.current && prev.panes.some((id) => state.panes.includes(id));
  if (!kin || prev.panes.length !== state.panes.length) {
    const kept = !kin && ratios.get(state.panes[0]);
    [vertical, horizontal].forEach((grip, i) => ratio(grip, kept?.[i] ?? 50, kin && floeCurve.MS.page));
  }
  if (tiling && !tileDrag && sameTiles(tiling, state)) tiling = null;
  if (tileDrag && !state.panes.includes(tileDrag.v.id)) dropTile(false);
  if (!prev || prev.prefs.sidebar_mode !== prefs.sidebar_mode || prev.setup !== state.setup)
    railMode = prefs.sidebar_mode === "push" ? "wide" : "hover";
  // The host has the order that a tab was dropped in.
  if (arranged && !drag && (prev?.current !== state.current || agreed())) arranged = null;
  showContainers(!prev);
  renderTabs();
  player.show(state.sound);
  syncViews(prev);
  applyPreferences();
  const tiled = state.panes.length > 1,
    says = (tiled ? "Exit Split View " : "Split View ") + primary + "D";
  document.body.classList.toggle("tiled", tiled);
  $("split").setAttribute("aria-pressed", tiled);
  $("split").title = says;
  $("split").setAttribute("aria-label", says);
  if (state.setup) letterUI.arrived();
  if (!state.setup && active().url === "about:blank" && (switched || prev?.setup)) {
    // Keep arrow navigation in the switcher, but let Cmd+T take focus.
    const created = prev?.current === state.current && !prev.tabs.some((t) => t.id === state.active);
    if (created || !dock.querySelector(":focus-visible")) focusStart();
  }
};
