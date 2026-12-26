const paths = {
  minimize: "M4 12H20",
  maximize: "M5 5H19V19H5Z",
  restore: "M5 9H15V19H5ZM9 9V5H19V15H15",
  settings:
    "M3 7H7M12 7H21M3 17H13M18 17H21M7 7a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0 -5 0M13 17a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0 -5 0",

  sidebar: "M4 4H20Q22 4 22 6V18Q22 20 20 20H4Q2 20 2 18V6Q2 4 4 4ZM9 4V20",
  split: "M3 4H9V20H3ZM15 4H21V20H15Z",
  pin: "M7 3H17L16 5V11L20 15H4L8 11V5ZM12 15V22",
  back: "M20 12H4M11 5L4 12L11 19",
  forward: "M4 12H20M13 5L20 12L13 19",
  reload: "M20 9A8.5 8.5 0 1 0 20 15M20 3V9H14",
  plus: "M5 12H19M12 5V19",
  close: "M6 6L18 18M6 18L18 6",
  search: "M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10ZM15 15L21 21",
  layers: "M2 8L12 3L22 8L12 13ZM2 13L12 18L22 13M2 17L12 22L22 17",
  sleep: "M19 16A9 9 0 0 1 8 4A9 9 0 1 0 19 16Z",
};
function glyph(name) {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  const path = document.createElementNS(ns, "path");
  path.setAttribute("d", paths[name]);
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.append(path);
  return svg;
}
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
const sections = Array.from({ length: 4 }, (_, i) => {
  const n = document.createElement("div");
  n.className = "pane";
  n.dataset.slot = i;
  panes.prepend(n);
  return n;
});
let drag = null;
const active = () => state.tabs.find((t) => t.id === state.active);
const locationText = () => (active().url === "about:blank" ? "" : active().url);

window.notice = (message) => {
  $("message").textContent = message;
  clearTimeout(timer);
  timer = setTimeout(() => {
    $("message").textContent = "";
  }, 3200);
};
window.invalidAddress = () => {
  notice("Enter a web address without credentials, or a search term.");
  address.focus();
  address.select();
};
function expand(el, open) {
  el.classList.toggle("open", open);
  el.inert = !open;
}
let exiting = false;
function finish(action) {
  if (!floating) {
    dismiss();
    if (action) send(action);
    return;
  }
  if (exiting) return;
  exiting = true;
  document.body.classList.remove("ready");
  setTimeout(
    () => send(action || "dismiss"),
    matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : 120,
  );
}
function dismiss() {
  mode = "";
  expand($("menu"), false);
  address.setAttribute("aria-expanded", "false");
  address.removeAttribute("aria-activedescendant");
  address.placeholder = "Search or enter address";
  address.value = locationText();
  address.blur();
}
function highlight(n) {
  if (!rows.length) return;
  index = (n + rows.length) % rows.length;
  [...$("results").children].forEach((b, i) => {
    b.classList.toggle("chosen", i === index);
    b.setAttribute("aria-selected", i === index);
  });
  const selected = $("results").children[index];
  address.setAttribute("aria-activedescendant", selected.id);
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
    ...rows.map(([label, action, key], i) => {
      const b = button(label, () => finish(action));
      b.id = "result-" + i;
      b.setAttribute("role", "option");
      const icon =
        typeof action === "string"
          ? { new: "plus", split: "split", sidebar: "sidebar", settings: "settings" }[action]
          : action.workspace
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
  highlight(0);
}
window.openBar = (kind) => {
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
    const action = mode === "commands" ? rows[index]?.[1] : { go: address.value };
    finish(action);
  } else if (mode === "commands" && ["ArrowUp", "ArrowDown"].includes(e.key)) {
    e.preventDefault();
    highlight(index + (e.key === "ArrowUp" ? -1 : 1));
  }
};
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    if ($("container-dialog")?.open) return;
    if (drag) return cancelDrag();
    if (beat !== 6 && !floating) {
      if (beat > 0) step(-1);
      return;
    }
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
dialog.onclose = () => layout();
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
  dialog.querySelector(".cancel").onclick = () => dialog.close();
  dialog.querySelector("form").onsubmit = (e) => {
    e.preventDefault();
    if (!removing && !field.value.trim()) return;
    dialog.close();
    send(
      removing
        ? { deleteContainer: id }
        : id
          ? { editContainer: [id, field.value, color] }
          : { addWorkspace: field.value },
    );
  };
  dialog.showModal();
  layout();
  field.select();
  enter(dialog);
};

let currentSpaces = "";
function showContainers() {
  const item = state.spaces.find((s) => s[0] === state.current);
  root.style.setProperty("--container", "var(--box-" + item[2] + ")");
  const key = JSON.stringify([state.current, state.spaces]);
  if (currentSpaces === key) return;
  currentSpaces = key;
  space.innerHTML = tag(item) + I.chev;
  space.title = "Container · " + item[1];
  space.setAttribute("aria-label", space.title);
  space.disabled = state.detached;
  identity.innerHTML = tag(item);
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

let listKey = "";
function renderTabs() {
  if (drag) return;
  const key = JSON.stringify([state.current, state.tabs, state.active, state.panes]);
  if (key === listKey) return;
  listKey = key;
  const pinned = el('<div class="pinned" role="group" aria-label="Pinned"></div>');
  const list = el('<div class="regular"></div>');
  for (const tab of state.tabs) {
    const id = tab.id,
      title = tab.url === "about:blank" ? "Start" : tab.title;
    const row = el('<div class="tab"></div>');
    row.classList.toggle("active", id === state.active);
    row.classList.toggle("shown", state.panes.includes(id));
    const select = button(title + (tab.asleep ? " · Sleeping" : ""), () => send({ select: id }));
    select.className = "select";
    select.dataset.tab = id;
    select.setAttribute("aria-current", id === state.active);
    const letter = text("span", Array.from(title.trim())[0]?.toUpperCase() || "·");
    letter.className = "mark";
    select.append(letter, text("span", title));
    if (tab.asleep) select.append(glyph("sleep"));
    const pin = button(tab.pinned ? "Unpin this tab" : "Pin this tab", () => send({ pin: id }));
    pin.append(glyph("pin"));
    pin.className = "act pin";
    const close = button("Close " + title, () => send({ close: id }));
    close.append(glyph("close"));
    close.className = "act close";
    select.oncontextmenu = (e) => {
      e.preventDefault();
      pin.click();
    };
    select.onauxclick = (e) => {
      if (e.button === 1) close.click();
    };
    row.append(select, pin);
    if (!tab.pinned) row.append(close);
    (tab.pinned ? pinned : list).append(row);
  }
  pinned.hidden = !pinned.children.length;
  $("tabs").replaceChildren(pinned, list);
  const chosen = $("tabs").querySelector(".active");
  chosen?.scrollIntoView({ block: "nearest", inline: "nearest" });
  enter($("tabs"), 4, "menu");
}
function renderPages() {
  for (const [i, section] of sections.entries()) {
    const id = state.panes[i],
      tab = state.tabs.find((t) => t.id === id);
    const page =
      tab && !state.setup
        ? tab.url === "about:blank"
          ? "start"
          : tab.url === "floe:settings"
            ? "settings"
            : "web"
        : "";
    section.classList.toggle("focused", id === state.active && state.panes.length > 1);
    section.hidden = !page;
    const key = page + id;
    if (section.dataset.key === key) continue;
    section.dataset.key = key;
    section.firstChild?.stop?.();
    section.replaceChildren();
    if (page === "start") section.append(startPage(id));
    if (page === "settings") {
      section.append(settings);
      settings.stop = sign2.stop;
      sign2.play(2, 900);
    }
    if (page && page !== "web") enter(section.firstChild, 8, "pane");
  }
}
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
  document.body.classList.toggle("top", TOP() && beat > 1);
  stage.classList.toggle("intop", TOP());
  const next = state.material && prefs.glass && !solid.matches;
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
  if (floating) {
    if (state.menu) {
      document.body.classList.add("popup");
      space.focus();
      containers.open();
    } else openBar("commands");
    requestAnimationFrame(() => document.body.classList.add("ready"));
    return;
  }
  document.body.classList.toggle("mac", state.mac);
  maximized(state.maximized);
  if (beat < 0 || prev?.setup !== state.setup) goBeat(state.setup ? 0 : 6);
  if (!mode || prev?.active !== state.active || prev?.current !== state.current) dismiss();
  if (prev?.current !== state.current || prev?.panes.length !== state.panes.length) {
    for (const grip of [vertical, horizontal]) {
      panes.style.setProperty(grip === vertical ? "--x" : "--y", "50%");
      grip.setAttribute("aria-valuenow", "50");
    }
  }
  showContainers();
  renderTabs();
  renderPages();
  applyPreferences();
  $("split").setAttribute("aria-pressed", state.panes.length > 1);
  if (prev?.setup && !state.setup && active().url === "about:blank") openBar("url");
};
