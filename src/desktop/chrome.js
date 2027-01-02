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
let edge, lastNight;
function appearance(skipTint = false) {
  const night = isNight();
  root.style.colorScheme = night ? "dark" : "light";
  root.toggleAttribute("data-night", night);
  tour.light();
  if (floating) { lastNight = night; return; }
  if (!skipTint || lastNight !== night) sky.tint();
  lastNight = night;
  const paper = THEMES[prefs.theme][night ? "dark" : "light"].canvas;
  if (paper !== edge) send({ edge: parseInt((edge = paper).slice(1), 16) });
  if (state && !floating && started) drawLater();
}
mediaNight.addEventListener("change", () => appearance());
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
/* While the host makes the page of a tab (`coming`), the one of another tab is still on screen. */
const locationText = () => (active().coming || active().url.startsWith("about:blank") ? "" : active().url);

/* A page on its way has no address yet, and the one before it is still there. */
function rest() {
  const going = !!active().going;
  address.placeholder = going ? "Opening…" : "Search or enter address";
  const text = going ? "" : locationText();
  if (address.value !== text) address.value = text;
}

/* A site without https. While the next page is on its way, this one is still there. */
function insecure() {
  const { url } = active();
  $("insecure").hidden = !url.startsWith("http://") || /^http:\/\/(localhost|127\.0\.0\.1|\[::1\])[:/]/.test(url);
}
/* What is said of a page stays until that page is gone. */
function indicators() {
  if (active().coming) return;
  passkeyUI.update();
  insecure();
  security.update(state.shield);
}
$("insecure").onclick = () => notice("This site has no secure connection. Others on the network can read and change what you see and type here.", 8000);

const noted = floeCurve.make(
  0,
  (o) =>
    put($("message"), {
      opacity: o,
      visibility: o > 0.002 ? "visible" : "hidden",
      transform: `translate(-50%,${((o - 1) * 4).toFixed(2)}px)`,
    }),
);
noted.set(0);
// Without words, the last notice leaves early: it is no longer true.
window.notice = (message, hold = 3200, undone = null) => {
  const leave = async () => {
    if (await noted.to(0, floeCurve.MS.quick)) $("message").textContent = "";
  };
  clearTimeout(timer);
  if (!message) return leave();
  const node = $("message");
  node.textContent = message;
  if (undone) {
    const undo = button(undone.undoFolder ? "Undo deleting the folder" : "Undo removal", () => {
      notice("");
      send(undone);
    });
    undo.textContent = "Undo";
    node.append(undo);
  }
  noted.to(1, floeCurve.MS.quick);
  timer = setTimeout(leave, hold);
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
  notice("That address can’t be opened. Try another, or a few words to search for.");
  if (state?.setup) return tour.address();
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
    if (!state || state.menu || state.login || state.vault) return;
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
  cancelLookup();
  revision++;
  dropped().close();
  menus.close();
  const vault = vaultFloat.leave();
  // A hidden view gets no frames. Never let that keep the command waiting.
  const late = new Promise((done) => setTimeout(done, 260));
  const gone = document.body.classList.contains("popup") ? Promise.all([dropped().done, menus.done, vault]) : palette.to(0, "palette");
  Promise.race([gone, late]).then(() => send(action || "dismiss"));
}
function dismiss() {
  mode = "";
  closeSuggestions();
  rest();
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
  if (floating && (!jump || index !== 0)) {
    const y = index * ROW_HEIGHT;
    if (y < results.scrollTop || y + ROW_HEIGHT > results.scrollTop + results.clientHeight)
      results.scrollTop = y < results.scrollTop ? y : y + ROW_HEIGHT - results.clientHeight;
    showOptions();
  }
  scrolled = true;
  const old = results.querySelector(".chosen");
  old?.classList.remove("chosen");
  old?.setAttribute("aria-selected", "false");
  const selected = $("result-" + index);
  selected.classList.add("chosen");
  selected.setAttribute("aria-selected", "true");
  editor.setAttribute("aria-activedescendant", selected.id);
  const top = floating ? index * ROW_HEIGHT : selected.offsetTop;
  jump ? pointer.set(top) : pointer.to(top, "press");
  if (!floating) selected.scrollIntoView({ block: "nearest" });
}

let commandIndex;
function commandRows(query) {
  const normalize = (s) =>
    s
      .normalize("NFD")
      .replace(/[\u0300-\u036f]/g, "")
      .toLowerCase();
  const needle = normalize(query);
  if (commandIndex && query) return commandIndex.filter(x => x.match.includes(needle)).map(x => x.row);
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
    ...menuFor({ tab: state.active })
      .filter(({ act }) => act.pin || act.shelve || act.removePin)
      .map(({ say, act }) => [say, act]),
    ...(state.tabs.some((t) => !t.pinned) ? [["Close all unpinned tabs", "closeAll"]] : []),
    ["Create Folder", { addFolder: [false, null] }],
    ["Pin Folder", { addFolder: [true, null] }],
    ["Downloads", "downloads", primary + "J"],
    ["Settings", "settings", primary + ","],
    ...(state.mac && /^https?:/.test(active().url) ? [["Passkey help", { passkeys: true }]] : []),
    ["Replay the tour", "replay"],
    ...update.commands(),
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
  if (!query) return actions;
  commandIndex = actions.map(row => ({ row, match: normalize(row[0] + " " + (row[2] || "")) }));
  return commandIndex.filter(x => x.match.includes(needle)).map(x => x.row);
}

// One listbox per chrome document. A newer edit, blur or container change
// invalidates outstanding replies before they can replace the current rows.
const suggestionMenu = $("menu");
if (!floating) ice(suggestionMenu, { lens: false, touch: false });
suggestionMenu.onmousedown = e => e.preventDefault();
let editor = null, revision = 0, importedHistory = null, lastHits = [];
// Coalesce edits in one turn without waiting for a frame or a timer.
const queryBytes = new TextEncoder();
let pendingLookup, dispatched = false;
function dispatchLookup() {
  const lookup = pendingLookup;
  pendingLookup = null;
  if (!lookup || editor !== document.activeElement) return;
  dispatched = true;
  send({ suggest: lookup });
}
function cancelLookup() {
  pendingLookup = null;
  if (dispatched) send("cancelSuggestions");
  dispatched = false;
}
function closeSuggestions() {
  cancelLookup();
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
  if (!query && !floating) return closeSuggestions();
  if (editor !== input) closeSuggestions();
  editor = input;
  const request = ++revision;
  index = -1;
  rows = [];
  importedHistory = null;
  lastHits = [];
  input.removeAttribute("aria-activedescendant");
  if (query.length > 8192 || queryBytes.encode(query).length > 8192) return closeSuggestions();
  if (!query) {
    cancelLookup();
    return receiveSuggestions(request, []);
  }
  if (!pendingLookup) queueMicrotask(dispatchLookup);
  pendingLookup = [request, state.current, state.active, floating, query];
}
window.historyMatches = (request, query, matches, icons = []) => {
  if (request === revision && floating && mode === "commands" && editor === address &&
      document.activeElement === address && editor.value.trim() === query && matches.length) {
    importedHistory = matches.map((m, i) => ({ ...m, icon: icons[i] }));
    renderSuggestions(request, lastHits, index >= 0 ? index : 0);
  }
};
window.receiveSuggestions = (request, found, icons = []) => {
  if (request !== revision || !editor || editor !== document.activeElement) return;
  if (!floating) dispatched = false;
  const hits = found.map((h, i) => ({ ...h, icon: icons[i] }));
  lastHits = hits;
  renderSuggestions(request, hits, floating ? 0 : null);
};
function renderSuggestions(request, hits, selected) {
  const query = editor.value.trim();
  const seen = new Set(hits.filter(h => !h.tab && !h.search).map(h => h.value));
  rows = hits.map(({title, value, search, tab, icon}) => [
    title, tab ? {select:tab} : {go:value},
    tab ? "Switch to tab" : search ? "Search" : value.replace(/^https?:\/\//, ""),
    value, tab ? "globe" : search ? "search" : "history", icon,
  ]);
  if (floating) rows.push(...commandRows(query));
  if (query) rows.push([query, {go:query}, "Go or search", null, "external-link"]);
  if (importedHistory) {
    for (const { title, url, icon } of importedHistory) {
      if (!seen.has(url)) {
        seen.add(url);
        rows.push([title ? title + " · " + url : url, { go: url }, "History", undefined, undefined, icon]);
      }
    }
  }
  // Subsequent geometry changes are handled by layout().
  if (suggestionMenu.inert || editor.getAttribute("aria-expanded") !== "true") {
    positionSuggestions();
    expand(suggestionMenu, true);
    editor.setAttribute("aria-expanded", "true");
  }
  // Even asking for the position would lay the page out in the middle of typing.
  if (scrolled) results.scrollTop = 0;
  scrolled = false;
  shownRevision = request;
  showOptions(true);
  highlight(selected, true);
}

// Keep the complete list for keyboard navigation. A large imported folder
// can match thousands of split commands, but only a screenful needs icons.
const results = $("results"), ROW_HEIGHT = 38;
let shownRevision, firstOption, scrolled = false;
function showOptions(refresh = false) {
  if (!editor || shownRevision !== revision) return;
  const first = floating && !refresh ? Math.max(0, Math.floor(results.scrollTop / ROW_HEIGHT) - 6) : 0;
  if (!refresh && first === firstOption) return;
  firstOption = first;
  const end = floating ? Math.min(rows.length, first + 12 + Math.ceil(innerHeight / ROW_HEIGHT)) : rows.length;
  if (results.firstChild !== pointer.n) results.replaceChildren(pointer.n);
  if (floating) {
    results.style.setProperty("--above", first * ROW_HEIGHT + "px");
    results.style.setProperty("--below", (rows.length - end) * ROW_HEIGHT + "px");
  }
  for (let i = first; i < end; i++) {
    const row = rows[i], slot = i - first + 1;
    const old = results.children[slot], previous = old?.row;
    // A longer prefix often leaves most hits (and their decoded icons)
    // unchanged. Keep their elements in place and refresh the action.
    const same = previous === row || (row[4] && previous &&
      row[0] === previous[0] && row[2] === previous[2] && row[3] === previous[3] &&
      row[4] === previous[4] && row[5] === previous[5] && row[1].select === previous[1].select);
    let b = old;
    if (!same && old && previous && row[4] && previous[4] && old.id === "result-" + i) {
      reuse(old, row, previous);
    } else if (!same || old.id !== "result-" + i) {
      b = option(row, i);
      if (old) old.replaceWith(b);
      else results.append(b);
      b.setAttribute("aria-posinset", i + 1);
    }
    if (b.getAttribute("aria-setsize") !== String(rows.length)) b.setAttribute("aria-setsize", rows.length);
    if (b.classList.contains("chosen") !== (index === i)) {
      b.classList.toggle("chosen", index === i);
      b.setAttribute("aria-selected", index === i);
    }
    b.row = row;
  }
  while (results.childElementCount > end - first + 1) results.lastChild.remove();
  if (index >= 0) {
    if (index < first || index >= end) editor.removeAttribute("aria-activedescendant");
    else editor.setAttribute("aria-activedescendant", "result-" + index);
  }
}
results.onscroll = () => {
  scrolled = true;
  if (floating) showOptions();
};
// A found page takes over the row of another. Only what differs is written, and
// an icon is drawn again only for another kind of match.
function describe(b, [label, , key, value]) {
  b.title = !value || label === value ? label : label + " — " + value;
  b.setAttribute("aria-label", label + ", " + key);
}
function reuse(b, row, previous) {
  describe(b, row);
  const [mark, label, hint] = b.children;
  if (row[4] !== previous[4] || row[5] !== previous[5] || row[1].select || previous[1].select) mark.replaceWith(markFor(row));
  if (row[0] !== previous[0]) label.textContent = row[0];
  if (row[2] !== previous[2]) hint.textContent = row[2];
}
// The icon of the site, if it is known. Otherwise a page in the history keeps
// the sign of the history, and an open tab the globe.
function markFor([, action, , , symbol, site], icon) {
  const tab = action.select && state.tabs.find(t => t.id === action.select);
  if (!tab && !hitIcons.has(site)) return glyph(symbol || icon);
  const mark = el('<i class="mark"></i>');
  drawMark(mark, { ...tab, icon: site || tab?.icon }, false);
  return mark;
}
function option(row, i) {
  const [label, action, key, , symbol] = row;
  const b = button(label, () => {
    if (revision === shownRevision && rows[i] === b.row) finish(b.row[1]);
  });
  b.tabIndex = -1;
  b.setAttribute("aria-selected", "false");
  if (symbol) {
    b.className = "suggestion";
    describe(b, row);
  }
  b.id = "result-" + i;
  b.setAttribute("role", "option");
  const icon =
    typeof action === "string"
      ? { new: "plus", split: "split", sidebar: "sidebar", settings: "settings", downloads: "download", restore:"undo-2" }[action]
      : action.passkeys ? "key-round" : action.dropTab || action.unsplit || action.tile ? "split" : action.addFolder ? "folder-plus" : action.go ? "external-link" : action.select ? "history" : action.workspace
        ? "layers"
        : action.removePin ? "trash-2" : action.shelve ? "folder" : action.pin
          ? "pin"
          : "search";
  b.append(markFor(row, icon), text("span", label));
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
}
/* A field that was asked for can take a moment to be there: a new tab has to be
   drawn, and the palette is a document of its own. The host gives this one the
   keyboard within the key press that asks (src/desktop/keyboard.rs). It takes
   what is typed meanwhile, also from an input method, and passes it on when the
   keyboard moves to the field. */
const ahead = $("ahead");
let awaited = "",
  entered = false;
window.expect = (kind) => {
  if (floating || !state || state.setup) return;
  collect(); // whatever an earlier shortcut left behind
  awaited = kind;
  ahead.focus({ preventScroll: true });
};
function collect() {
  const typed = [ahead.value, entered];
  ahead.value = awaited = "";
  entered = false;
  return typed;
}
ahead.onblur = () => {
  if (awaited === "handed") return;
  const kind = awaited,
    typed = collect();
  if (typed[0] && kind === "commands") send({ ahead: typed });
};
ahead.onkeydown = (e) => {
  if (e.isComposing) return;
  if (e.key === "Escape") ahead.value = "";
  if (e.key !== "Enter") return;
  e.preventDefault();
  entered = true;
};
// Gives a field the keyboard, and tells whether something was typed for it.
function hand(field) {
  const early = document.activeElement === ahead;
  if (early) awaited = "handed";
  if (document.activeElement !== field) field.focus({ preventScroll: true });
  if (!early) return false;
  const typed = collect();
  if (typed[0]) fill(field, ...typed);
  return !!typed[0];
}
function fill(field, typed, enter) {
  field.value = typed;
  field.setSelectionRange(typed.length, typed.length);
  suggest(field);
  if (enter) field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
}
/* The palette has the keyboard by now, so this belongs before what it holds. */
window.typed = (typed, enter) => {
  if (floating && mode === "commands") fill(address, typed + address.value, enter);
};
window.openBar = (kind) => {
  if (!floating && state?.setup) return tour.address();
  if (!floating && !TOP() && railMode !== "wide") {
    hovering = true;
    updateWidth();
  }
  mode = kind;
  closeSuggestions();
  const commands = mode === "commands";
  address.value = commands ? "" : locationText();
  address.placeholder = commands ? "Search tabs, commands or the web" : "Search or enter address";
  if (!hand(address)) address.select();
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
  if (state && !state.login?.save && !state.vault && (mode || floating)) finish();
});

// The native title area and the navigation controls share a single row.
let filled;
window.maximized = (on) => {
  if (on === filled) return;
  filled = on;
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
  applyMaterial();
}
function applyMaterial() {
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
window.pageChanged = (workspace, tab, shield) => {
  if (state?.current !== workspace) return;
  const i = state.tabs.findIndex(t => t.id === tab.id);
  if (i < 0) return;
  // A view opened by another page can acquire its first URL after creation.
  if (state.tabs[i].url === "about:blank" || state.tabs[i].url === "floe:settings" || state.sound) {
    const tabs = state.tabs.slice();
    tabs[i] = tab;
    return window.render({ ...state, tabs, shield, sound: null });
  }
  state.tabs[i] = tab;
  state.shield = shield;
  if (tab.id === state.active) {
    if (!mode && !editor) rest();
    if ("early" in root.dataset && !tab.fresh) appear();
  }
  indicators();
  const cell = cells.get(tab.id);
  if (cell && !drag?.moved) fillCell(cell, tab);
  const view = views.find(v => v.id === tab.id && !v.leaving);
  if (view) waitFor(view);
};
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
  const themeChanged = !prev || prev.prefs.theme !== prefs.theme || prev.prefs.appearance !== prefs.appearance;
  appearance(!themeChanged && !floating);
  document.body.classList.toggle("mac", state.mac);
  if (floating) {
    commandIndex = null;
    results.replaceChildren();
    const transparent = prefs.glass && !solid.matches;
    document.body.classList.toggle("glass", transparent);
    paintClarity(transparent ? prefs.clarity : 50, root, transparent ? prefs.clarity / 100 : 1);
    // This view is kept between uses, so start clean every time.
    exiting = false;
    slabbed = "";
    mode = "";
    containers.reset();
    downloads.reset();
    menus.reset();
    palette.set(0);
    document.body.classList.toggle("popup", !!state.menu || !!state.login || !!state.vault);
    document.querySelector(".login-offer")?.remove();
    vaultFloat.clear();
    if (state.vault) {
      palette.set(1);
      vaultFloat.show(state.vault);
      return;
    }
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
  indicators();
  state.slots = placesIn(state.shape, state.panes.length);
  maximized(state.maximized);
  if (prev?.setup !== state.setup) setup(state.setup);
  const switched = prev?.active !== state.active || prev?.current !== state.current;
  if (switched && prev) window.lockPasswords(true);
  if (switched) dismiss();
  else if (!mode && !editor) rest();
  else if (mode === "url" && !address.value && prev.tabs.find((t) => t.id === prev.active)?.coming && !active().coming) {
    // Somebody was in the field before the page was there.
    address.value = locationText();
    address.select();
  }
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
  if (prev?.current === state.current && prev.removed !== state.removed) {
    if (state.removed != null) {
      const old = prev.tabs.find(t => t.id === state.removed);
      notice(old?.saved ? "Removed from Saved" : old?.folder != null ? "Removed from pinned folder" : "Removed from pinned tabs", 6000, { undoRemoval: state.removed });
    } else if ($("message").firstElementChild) notice("");
  } else if (prev?.current === state.current && prev.deletedFolder !== state.deletedFolder) {
    if (state.deletedFolder != null) notice("Folder deleted", 6000, { undoFolder: state.deletedFolder });
    else if ($("message").firstElementChild) notice("");
  } else if (switched && prev?.current !== state.current && $("message").firstElementChild) notice("");
  showContainers(!prev);
  renderTabs();
  player.show(state.sound);
  update.show();
  syncViews(prev);
  applyMaterial(); // the appearance was set above
  const tiled = state.panes.length > 1,
    says = (tiled ? "Exit Split View " : "Split View ") + primary + "D";
  document.body.classList.toggle("tiled", tiled);
  $("split").setAttribute("aria-pressed", tiled);
  $("split").title = says;
  $("split").setAttribute("aria-label", says);
  if (!state.setup && active().url === "about:blank" && (switched || prev?.setup)) {
    // Keep arrow navigation in the switcher, but let Cmd+T take focus.
    const created = prev?.current === state.current && !prev.tabs.some((t) => t.id === state.active);
    if (created || !dock.querySelector(":focus-visible")) focusStart();
  }
};
