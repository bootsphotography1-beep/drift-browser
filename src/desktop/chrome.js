const glyphNames = {
  back:"arrow-left", forward:"arrow-right", reload:"refresh-cw", close:"x",
  maximize:"square", restore:"square", minimize:"minus", settings:"settings-2",
  split:"columns-2", sidebar:"panel-left", sleep:"history", pin:"ellipsis", layers:"globe",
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
const locationText = () => (active().url === "about:blank" ? "" : active().url);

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
window.invalidAddress = () => {
  if (letterUI.refuse()) return;
  notice("Enter a web address without credentials, or a search term.");
  address.focus();
  address.select();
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
  },
  "ratio",
);
let exiting = false;
function finish(action) {
  if (!floating) {
    dismiss();
    if (action) send(action);
    return;
  }
  if (exiting) return;
  exiting = true;
  containers.close();
  // A hidden view gets no frames. Never let that keep the command waiting.
  const late = new Promise((done) => setTimeout(done, 260));
  const gone = document.body.classList.contains("popup") ? containers.done : palette.to(0, "palette");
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

function suggestions() {
  const query = address.value.trim();
  const normalize = (s) =>
    s
      .normalize("NFD")
      .replace(/[\u0300-\u036f]/g, "")
      .toLowerCase();
  const actions = [
    ["New tab", "new", primary + "T"],
    ...(state.canRestore ? [["Reopen closed tab", "restore"]] : []),
    [state.panes.length > 1 ? "Exit Split View" : "Open Split View", "split"],
    [active().pinned ? "Unpin this tab" : "Pin this tab", { pin: state.active }],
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
  if (query) rows.push(["Go to or search for “" + query + "”", { go: query }]);
  $("results").replaceChildren(
    pointer.n,
    ...rows.map(([label, action, key], i) => {
      const b = button(label, () => finish(action));
      b.id = "result-" + i;
      b.setAttribute("role", "option");
      const icon =
        typeof action === "string"
          ? { new: "plus", split: "split", sidebar: "sidebar", settings: "settings",restore:"undo-2" }[action]
          : action.go ? "external-link" : action.select ? "history" : action.workspace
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
  highlight(0, true);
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
    const action = mode === "commands" ? rows[index]?.[1] : { go: address.value };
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
    if ($("container-dialog")?.open) return;
    if (drag) return cancelDrag();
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

const space = $("space"),
  identity = $("identity");
function tag([id, name, color]) {
  return dab("var(--box-" + color + ")") + text("span", name).outerHTML;
}
function containerItems() {
  const list = state.spaces.map((s) => ({ v: s[0], html: tag(s) }));
  if (state.containers) list.push({ v: "createContainer", html: I.plus + "New container", sep: true });
  return list;
}
const containers = dropdown({
  trigger: space,
  items: containerItems,
  current: () => state.current,
  room: () => innerHeight - (floating ? 18 : 113),
  pick: (v) => {
    finish(typeof v === "number" ? { workspace: v } : v);
    updateWidth();
  },
});
sidebar.append(containers.n);
function openContainers(event) {
  if (floating || !TOP() || (event.type === "keydown" && !["ArrowUp", "ArrowDown"].includes(event.key)))
    return;
  event.stopImmediatePropagation();
  event.preventDefault();
  send({ containerMenu: Math.round(space.getBoundingClientRect().left) - 6 });
}
space.addEventListener("click", openContainers, true);
space.addEventListener("keydown", openContainers, true);
identity.onclick = () => {
  space.focus();
  space.click();
  updateWidth();
};
const dialog = el(
  '<dialog id="container-dialog" aria-labelledby="dialog-name"><form><h2 id="dialog-name"></h2><input aria-label="Container name" maxlength="40" required placeholder="Name"><div class="colors"></div><p></p><footer><button type="button" class="erase">Delete</button><button type="button" class="cancel txt">Cancel</button><button class="btn"></button></footer></form></dialog>',
);
document.body.append(dialog);
// Pages are native views, so they slide aside for a dialog and back after it.
const asking = S(
  0,
  (o) =>
    put(dialog, {
      opacity: o,
      transform: o < 1 ? `translateY(${((1 - o) * 6).toFixed(2)}px) scale(${mix(0.985, 1, o).toFixed(4)})` : "",
    }),
  "ratio",
);
async function shutDialog() {
  away.to(0, "pane");
  dialog.classList.add("closing");
  if (await asking.to(0, "menu")) dialog.close();
}
dialog.oncancel = (e) => {
  e.preventDefault();
  shutDialog();
};
window.editContainer = ([id, name, color] = []) => {
  if (!state.containers) return;
  const field = dialog.querySelector("input"),
    erase = dialog.querySelector(".erase"),
    save = dialog.querySelector(".btn"),
    colors = dialog.querySelector(".colors"),
    msg = dialog.querySelector("p");
  $("dialog-name").textContent = id ? "Edit container" : "New container";
  let removing = false;
  erase.hidden = !id || id === 1;
  save.textContent = id ? "Save" : "Create";
  field.hidden = false;
  field.value = name || "";
  field.required = true;
  field.oninput = () => (save.disabled = !field.value.trim());
  field.oninput();
  msg.textContent = "Tabs and sign-ins stay separate.";
  colors.hidden = !id;
  colors.replaceChildren(
    ...Object.keys(COLORS).map((key) => {
      const b = button(key, () => {
        color = key;
        for (const c of colors.children) c.setAttribute("aria-pressed", c === b);
      });
      b.type = "button";
      b.innerHTML = dab("var(--box-" + key + ")");
      b.setAttribute("aria-pressed", color === key);
      return b;
    }),
  );
  erase.onclick = () => {
    removing = true;
    field.required = false;
    colors.hidden = field.hidden = erase.hidden = true;
    $("dialog-name").textContent = "Delete container?";
    msg.textContent =
      "Deleting “" + name + "” will close its tabs and erase its sign-ins and site data.";
    save.textContent = "Delete";
    save.disabled = false;
    dialog.querySelector(".cancel").focus();
  };
  dialog.querySelector(".cancel").onclick = shutDialog;
  dialog.querySelector("form").onsubmit = (e) => {
    e.preventDefault();
    if (dialog.classList.contains("closing") || (!removing && !field.value.trim())) return;
    shutDialog();
    send(
      removing
        ? { deleteContainer: id }
        : id
          ? { editContainer: [id, field.value, color] }
          : { addWorkspace: field.value },
    );
  };
  dialog.classList.remove("closing");
  if (!dialog.open) {
    asking.set(0);
    dialog.showModal();
  }
  field.select();
  asking.to(1, "menu");
  away.to(1, "pane");
};

let currentSpaces = "";
function showContainers() {
  const item = state.spaces.find((s) => s[0] === state.current);
  root.style.setProperty("--container", "var(--box-" + item[2] + ")");
  const key = JSON.stringify([state.current, state.spaces]);
  if (currentSpaces === key) return;
  const named = currentSpaces && space.textContent !== item[1];
  currentSpaces = key;
  space.innerHTML = text("span",item[1]).outerHTML + dab("var(--container)");
  $("marks").replaceChildren(...state.spaces.map(([id,name,color])=>{
    const b = button(name,()=>send({workspace:id}));
    b.style.setProperty("--dot","var(--box-"+color+")");
    b.setAttribute("aria-pressed",id===state.current);
    return b;
  }));
  space.title = "Container · " + item[1];
  space.setAttribute("aria-label", space.title);
  space.disabled = state.detached;
  identity.innerHTML = tag(item);
  if (named) for (const n of [space, identity]) enter(n.querySelector("span"), 4, "menu");
  identity.hidden = state.spaces.length < 2;
  identity.setAttribute("aria-label", space.title);
  const bx = settings.querySelector("#bx");
  bx.replaceChildren(
    ...state.spaces.map((s) => {
      const b = button("Edit " + s[1], () => editContainer(s));
      b.innerHTML = tag(s);
      b.disabled = !state.containers;
      return b;
    }),
  );
  if (state.containers) {
    const b = button("New container", () => editContainer());
    b.innerHTML = I.plus + "New container";
    bx.append(b);
  } else bx.closest(".sr").hidden = true;
}

// Two of the three typefaces arrive from the host the first time they are shown.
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
      weight: k === "book" ? "500 700" : "400 700",
      display: "block",
    }),
  );
};
let inkTimer, glassTimer;
function ink() {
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
  prefs = { ...state.prefs };
  if (state.setup) prefs.onboarded = false;
  root.dataset.theme = prefs.theme;
  root.dataset.font = prefs.font;
  appearance();
  if (floating) {
    // This view is kept between uses, so start clean every time.
    exiting = false;
    mode = "";
    containers.reset();
    palette.set(0);
    document.body.classList.toggle("popup", state.menu);
    if (state.menu) {
      palette.set(1);
      space.focus();
      containers.open();
    } else {
      openBar("commands");
      palette.to(1, "palette");
    }
    return;
  }
  document.body.classList.toggle("mac", state.mac);
  maximized(state.maximized);
  if (prev?.setup !== state.setup) setup(state.setup);
  if (!mode || prev?.active !== state.active || prev?.current !== state.current) dismiss();
  if (prev?.current !== state.current || prev?.panes.length !== state.panes.length) {
    for (const grip of [vertical, horizontal]) {
      if (prev && prev.current === state.current) ratio(grip, 50, "pane");
      else ratio(grip, 50);
    }
  }
  if (!prev || prev.prefs.sidebar_mode !== prefs.sidebar_mode || prev.setup !== state.setup)
    railMode = prefs.sidebar_mode === "push" ? "wide" : "hover";
  showContainers();
  renderTabs();
  syncViews(prev);
  applyPreferences();
  $("split").setAttribute("aria-pressed", state.panes.length > 1);
  if (state.setup) letterUI.arrived();
  if (!state.setup && active().url === "about:blank" && (prev?.active !== state.active || prev?.setup))
    focusStart();
  if (!state.setup && !prepared && active().url !== "about:blank") preparePalette();
};
// Build the command view once, while nothing is moving, so it opens at once.
let prepared = false;
function preparePalette() {
  if (prepared) return;
  prepared = true;
  setTimeout(() => send("preparePalette"), 1500);
  setTimeout(() => send("releasePalette"), 30000);
}
