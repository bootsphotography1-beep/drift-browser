const glyphNames = {
  back:"arrow-left", forward:"arrow-right", reload:"refresh-cw", close:"x",
  maximize:"square", restore:"square", minimize:"minus", settings:"settings-2",
  split:"columns-2", sidebar:"panel-left", sleep:"history", layers:"globe",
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
window.notice = (message) => {
  $("message").textContent = message;
  noted.to(1, "menu");
  clearTimeout(timer);
  timer = setTimeout(async () => {
    if (await noted.to(0, "menu")) $("message").textContent = "";
  }, 3200);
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
    if (!state || state.menu) return;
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
  expand($("menu"), false);
  address.setAttribute("aria-expanded", "false");
  address.removeAttribute("aria-activedescendant");
  address.placeholder = "Search or enter address";
  address.value = locationText();
  address.blur();
  if (!floating && started && railMode === "hover" && !hovering) updateWidth();
}
const pointer = S(0, (y) => put(pointer.n, { transform: `translateY(${y.toFixed(2)}px)` }));
pointer.n = el('<i class="hl" aria-hidden="true"></i>');
function highlight(n, jump) {
  pointer.n.hidden = !rows.length;
  if (!rows.length) return;
  index = (n + rows.length) % rows.length;
  const options = [...$("results").querySelectorAll("button")];
  options.forEach((b, i) => {
    b.classList.toggle("chosen", i === index);
    b.setAttribute("aria-selected", i === index);
  });
  const selected = options[index];
  address.setAttribute("aria-activedescendant", selected.id);
  jump ? pointer.set(selected.offsetTop) : pointer.to(selected.offsetTop, "press");
  selected.scrollIntoView({ block: "nearest" });
}

let historyTimer;
window.historyMatches = (id, query, matches) => {
  if (state.current === id && mode === "commands" && address.value.trim() === query && matches.length)
    suggestions(matches);
};
function suggestions(history) {
  const query = address.value.trim();
  clearTimeout(historyTimer);
  if (floating && query && !history)
    historyTimer = setTimeout(() => send({ searchHistory: query }), 100);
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
    ...state.tabs.map((t) => [t.title, { select: t.id }, t.asleep ? "Sleeping" : "Tab"]),
  ];
  rows = actions.filter(([label, , hint]) =>
    normalize(label + " " + (hint || "")).includes(normalize(query)),
  );
  // Late local results must never change what pressing Enter will do.
  const selected = history ? index : 0;
  if (query) rows.push(["Go to or search for “" + query + "”", { go: query }]);
  for (const { title, url } of history || [])
    rows.push([title ? title + " · " + url : url, { go: url }, "History"]);
  $("results").replaceChildren(
    pointer.n,
    ...rows.map(([label, action, key], i) => {
      const b = button(label, () => finish(action));
      b.id = "result-" + i;
      b.setAttribute("role", "option");
      const icon =
        typeof action === "string"
          ? { new: "plus", split: "split", sidebar: "sidebar", settings: "settings", downloads: "download", restore:"undo-2" }[action]
          : action.dropTab || action.unsplit || action.tile ? "split" : action.addFolder ? "folder-plus" : action.go ? "external-link" : action.select ? "history" : action.workspace
            ? "layers"
            : action.pin
              ? "pin"
              : "search";
      b.append(glyph(icon), text("span", label));
      if (key) {
        const hint = text("kbd", key);
        if (label.startsWith("Ink:")) {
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
  const commands = mode === "commands";
  address.value = commands ? "" : locationText();
  address.placeholder = commands ? "Search tabs, commands or the web" : "Search or enter address";
  address.setAttribute("aria-expanded", commands);
  expand($("menu"), commands);
  if (commands) suggestions();
  address.focus();
  address.select();
};
address.onfocus = () => {
  if (!mode && state) openBar("url");
};
address.oninput = () => {
  if (mode === "commands") suggestions();
};
address.onkeydown = (e) => {
  if (e.isComposing) return;
  if (e.key === "Enter") {
    e.preventDefault();
    if (!address.value.trim() && !mode) return;
    const action = mode === "commands" ? rows[index]?.[1] : { go: (tried = address.value) };
    finish(action);
  } else if (mode === "commands" && ["ArrowUp", "ArrowDown"].includes(e.key)) {
    e.preventDefault();
    highlight(index + (e.key === "ArrowUp" ? -1 : 1));
  }
};
document.addEventListener("keydown", (e) => {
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
  if (state && (mode || floating)) finish();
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
window.render = (next) => {
  const prev = state;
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
    document.body.classList.toggle("popup", !!state.menu);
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
  state.slots = placesIn(state.shape, state.panes.length);
  maximized(state.maximized);
  if (prev?.setup !== state.setup) setup(state.setup);
  if (!mode || prev?.active !== state.active || prev?.current !== state.current) dismiss();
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
  // Arrow keys in the switcher keep the keyboard there.
  if (!dock.querySelector(":focus-visible") && !state.setup && active().url === "about:blank" && (prev?.active !== state.active || prev?.setup))
    focusStart();
};
