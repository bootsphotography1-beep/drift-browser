// Row folds, container glides and the two edges of the selection all use
// the same interruptible easing as the drawer. No per-tab work on a peek.
let tabDirty = true;

/* ---------- site icons ---------- */
// A null update releases the data URL once the last tab using it leaves.
const siteIcons = new Map();
window.siteIcon = (key, data) => data === null ? siteIcons.delete(key) : siteIcons.set(key, data);
// Those of suggestions come with them. The command view has no others.
const hitIcons = new Map();
window.hitIcon = (key, data) => key === null ? hitIcons.clear() : hitIcons.set(key, data);
const hostOf = (url) => {
  try {
    return new URL(url).hostname;
  } catch {
    return "";
  }
};
/* A site's own icon, or a globe when it has none. While the site is on its way
   a skeleton keeps the place, and what arrives comes into focus there. A dark
   icon on a dark sidebar gets a small sheet of paper to stand on, and a white
   icon by day a piece of slate. A new tab wears what was chosen for it, which
   can be nothing. On a pinned tile without a name that would leave nothing at
   all, so there it is a dot. */
function drawMark(mark, tab, busy, tile) {
  const data = tab.icon && (siteIcons.get(tab.icon) || hitIcons.get(tab.icon)),
    kind = data
      ? tab.icon
      : tab.url === "about:blank"
        ? "blank " + (tile && iconNow() === "none" ? "dot" : iconNow())
        : tab.url === "floe:settings"
          ? "settings"
          : busy
            ? "busy"
            : "none",
    was = mark.dataset.icon;
  if (was === kind) return;
  mark.dataset.icon = kind;
  mark.classList.remove("dim", "pale");
  if (kind.startsWith("blank")) mark.innerHTML = TAB_ICONS[kind.slice(6)][1];
  else if (kind === "busy") mark.innerHTML = '<i class="sk"></i>';
  else if (!data) mark.replaceChildren(glyph(kind === "settings" ? "settings" : "globe"));
  else {
    const img = new Image(16, 16);
    img.alt = "";
    img.draggable = false;
    img.onload = () => {
      const tone = inky(img);
      if (tone) mark.classList.add(tone);
    };
    img.onerror = () => {
      if (mark.dataset.icon === kind) mark.replaceChildren(glyph("globe"));
    };
    img.src = data;
    mark.replaceChildren(img);
  }
  if (mark.firstChild && (was === "busy" || (was?.startsWith("blank") && kind.startsWith("blank")))) sharpen(mark.firstChild, 0.8);
}
const inkyCanvas = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
function inky(img) {
  const c = inkyCanvas;
  c.canvas.width = c.canvas.height = 16;
  c.drawImage(img, 0, 0, 16, 16);
  const px = c.getImageData(0, 0, 16, 16).data;
  let seen = 0,
    light = 0,
    least = 0;
  for (let i = 0; i < px.length; i += 4) {
    const a = px[i + 3] / 255;
    seen += a;
    light += a * Math.max(px[i], px[i + 1], px[i + 2]);
    least += a * Math.min(px[i], px[i + 1], px[i + 2]);
  }
  // A full square brings its own background.
  if (!seen || seen >= 236) return "";
  return light / seen < 96 ? "dim" : least / seen > 222 ? "pale" : "";
}
function tabMotion(start) {
  const motion = floeCurve.make(start, () => { tabDirty = true; drawLater(); });
  const to = motion.to.bind(motion);
  motion.to = (v,token) => to(v, typeof token === "number" ? token : floeCurve.MS[token] || (token === "pane" ? 300 : 240));
  return motion;
}
/* The list has a pinned grid with pinned folders under it, full-width Saved rows, the
   other folders, and the loose tabs. Tabs that share a split are one block, in the
   order of their panes. It lies where the first loose one of them is, and a pinned
   one leaves the grid for as long as it is there. While a tab is dragged,
   `arranged` holds how the list would be if it were let go. */
let arranged = null; // { tabs, id, split, folder, saved }
const savedRow = (tab) => tab.pinned && (tab.saved || tab.folder !== null);
const tabHome = (t) => t.folder !== null ? { folder: t.folder } : t.saved ? "saved" : t.pinned ? "grid" : "regular";
function blocksOf(ws = state, how = ws === state ? arranged : null) {
  const all = ws.splits.map((s) => [...s]),
    at = how ? all.findIndex((s) => s.includes(how.id)) : -1;
  if (at >= 0) {
    if (how.split.length > 1) all[at] = how.split;
    else all.splice(at, 1);
  }
  return all;
}
function listed(ws = state, how = ws === state ? arranged : null) {
  const at = how && new Map(how.tabs.map((id, i) => [id, i])),
    order = at ? [...ws.tabs].sort((a, b) => (at.get(a.id) ?? 1e9) - (at.get(b.id) ?? 1e9)) : ws.tabs,
    grid = [],
    saved = [],
    rest = [],
    shelves = ws.folders.map((folder) => ({ folder, ids: [] })),
    shelfOf = new Map(shelves.map((s) => [s.folder.id, s.ids])),
    blocks = blocksOf(ws, how),
    blockOf = new Map(),
    leads = new Map(); // block: the tab that says where it lies
  for (const ids of blocks) for (const id of ids) blockOf.set(id, ids);
  // Pulled out of a folder, a tab leaves the folder's pin behind as well.
  const home = (t) => {
    const f = how?.id === t.id ? how.folder : t.folder;
    if (f !== null) return shelfOf.get(f) || rest;
    if (how?.id === t.id ? how.saved : t.saved) return saved;
    return t.pinned && !t.saved && t.folder === null ? grid : rest;
  };
  for (const t of order) {
    const block = blockOf.get(t.id),
      lead = block && leads.get(block);
    if (block && (!lead || (home(lead) !== rest && home(t) === rest))) leads.set(block, t);
  }
  for (const t of order) {
    const block = blockOf.get(t.id);
    if (!block) home(t).push(t.id);
    else if (leads.get(block) === t) (home(t) === grid ? rest : home(t)).push(...block);
  }
  return { grid, shelves, saved, rest, blocks, blockOf };
}
/* One element per tab, kept for as long as the tab lives. Every tab is placed
   by numbers, so the open list, the pinned grid and the top bar are the same
   elements in different places. Changes to the list glide from where a tab is
   drawn now to where it belongs. The heads of the folders do the same. Tabs and
   folders never have the same number, so one map holds the places of both. */
const cells = new Map(),
  heads = new Map(),
  folds = new Map(), // how far each folder is open, from 0 to 1
  goners = new Set();
const tabList = $("tabs"),
  newTab = $("new"),
  pinnedHead = el('<div class="pinned-head" aria-hidden="true"><span>Pinned</span><span class="pinned-count"></span></div>'),
  pinnedGroup = el('<div class="pinned" role="group" aria-label="Pinned"></div>'),
  keptGroup = el('<div class="regular kept" role="group" aria-label="Pinned folders"></div>'),
  savedHead = el('<div class="pinned-head saved-head" aria-hidden="true">Saved</div>'),
  savedGroup = el('<div class="regular saved" role="group" aria-label="Saved"></div>'),
  regularGroup = el('<div class="regular loose"></div>');
const lit = { n: el('<i class="lit" aria-hidden="true"></i>') },
  rule = { n: el('<i class="rule" aria-hidden="true"></i>') };
tabList.append(lit.n, rule.n, pinnedHead, savedHead, pinnedGroup, keptGroup, savedGroup, regularGroup);
// One card lies behind each split. The first one is always there.
const cards = [];
function newCard() {
  const c = { n: el('<i class="card" aria-hidden="true"></i>'), ids: null, slot: -1, last: null };
  for (const k of ["x", "y", "w", "h", "o"]) c[k] = tabMotion(0);
  tabList.prepend(c.n);
  cards.push(c);
  return c;
}
newCard();
for (const k of ["x", "y", "w"]) lit[k] = tabMotion(0);
lit.o = tabMotion(0);
lit.bottom = tabMotion(0);
rule.x = tabMotion(0);
rule.y = tabMotion(0);
rule.o = tabMotion(0);
const savedFade = tabMotion(0),
  savedShift = tabMotion(0),
  newShift = tabMotion(0),
  newDrop = tabMotion(0);
/* At the side, changing containers moves one reel. The tabs that go are lifted
   into a picture, the new ones are laid next to it, and `reel` carries both. It
   counts pixels and never starts over, so a second swipe on the way adds to the
   first and nothing jumps. */
const reel = tabMotion(0),
  leftovers = new Map(); // container id: { n, at }
const reelOff = () => reel.target - reel.value;
function dropLeftovers() {
  for (const { n } of leftovers.values()) n.remove();
  leftovers.clear();
}
// Everything that belongs to the list as it is drawn now, in a box of its own.
function liftList(id) {
  const n = el('<div class="leftover" inert aria-hidden="true"><div></div></div>'),
    scroll = $("scroll"),
    page = n.firstChild;
  page.append(...cards.map((c) => c.n.cloneNode()), lit.n.cloneNode(), pinnedHead.cloneNode(true), savedHead.cloneNode(true), rule.n.cloneNode());
  for (const group of [pinnedGroup, keptGroup, savedGroup, regularGroup]) {
    const copy = group.cloneNode();
    copy.removeAttribute("role");
    copy.removeAttribute("aria-label");
    copy.append(...group.childNodes);
    page.append(copy);
  }
  goners.clear(); // they fade on in the picture, but nothing places them any more
  page.style.transform = at2(-reelOff(), -scroll.scrollTop);
  leftovers.set(id, { n, at: reel.target });
}
// Bring the tab in use into view. Only up and down: while the reel moves, the
// tab is still off to one side, and the browser would scroll there.
function reveal(chosen, how) {
  if (across()) return chosen?.n.scrollIntoView({ block: "nearest", inline: "nearest", behavior: how });
  const scroll = $("scroll"),
    g = chosen && geometry.get(chosen.id);
  if (!g) return;
  const top = clamp(scroll.scrollTop, g.y + chosen.n.offsetHeight - scroll.clientHeight, g.y);
  if (top !== scroll.scrollTop) scroll.scrollTo({ top, behavior: how });
}
const across = () => document.body.classList.contains("top");
let room4tabs = 400, // width the top bar can give to tabs
  strip = { p: 0, wide: 238, side: 54 };

// Width the tabs of a container can have beside the switcher.
function roomFor(at) {
  const css = getComputedStyle(sidebar),
    gap = parseFloat(css.columnGap) || 0;
  return Math.max(
    38,
    sidebar.clientWidth -
      parseFloat(css.paddingLeft) -
      parseFloat(css.paddingRight) -
      dockWidth(at) -
      gap -
      40 -
      Math.max(10, Math.min(22, innerWidth - 540)),
  );
}
function measureTabs() {
  if (across()) room4tabs = roomFor(boxAt());
}
const HINT = 30; // the line that an empty folder shows when it is open
const foldOf = (ws, f) => (ws === state && folds.has(f.id) ? folds.get(f.id).value : f.open ? 1 : 0);
// A folder in the top bar is as wide as its name, up to a point.
function chipWidth(name) {
  ruler.font = `${getComputedStyle(root).getPropertyValue("--fw") || 400} 14px ${getComputedStyle(root).getPropertyValue("--fu")}`;
  return Math.ceil(Math.min(104, ruler.measureText(name).width)) + 48;
}
/* Where every tab and folder belongs. What lies in a folder also gets `end`, the
   edge it is cut at, and `f`, how much of it is seen. */
function tabGeometry(ws = state, space4 = room4tabs, how = ws === state ? arranged : null, rows = listed(ws, how)) {
  const { p, wide } = strip,
    g = new Map(),
    { grid: pins, shelves, saved, rest, blocks, blockOf } = rows,
    n = pins.length,
    kept = shelves.filter((s) => s.folder.pinned),
    loose = shelves.filter((s) => !s.folder.pinned);
  g.cards = [];
  g.pinCount = n + kept.reduce((sum, s) => sum + s.ids.length, 0);
  if (across()) {
    const pad = 3,
      ruled = n || kept.length || saved.length,
      chips = new Map(shelves.map((s) => [s, chipWidth(s.folder.name)])),
      weight = shelves.reduce((sum, s) => sum + s.ids.length * foldOf(ws, s.folder), rest.length + saved.length),
      fixed = n * 44 + (ruled ? 11 : 0) + [...chips.values()].reduce((a, b) => a + b + 2, 0) + blocks.length * 2 * pad,
      tw = clamp((space4 - fixed) / Math.max(1, weight) - 2, 38, 190);
    pins.forEach((id, i) => g.set(id, { x: i * 44, y: 4, w: 38 }));
    let x = n * 44;
    const run = (ids) => {
      let from = 0;
      for (const id of ids) {
        const block = blockOf.get(id);
        if (id === block?.[0]) {
          from = x;
          x += pad;
        }
        g.set(id, { x, y: 4, w: tw });
        x += tw + 2;
        if (block && id === block.at(-1)) {
          g.cards.push({ ids: block, x: from, y: 4 - pad, w: x - 2 + pad - from, h: 36 + 2 * pad });
          x += pad;
        }
      }
    };
    const shelve = (s) => {
      const f = foldOf(ws, s.folder),
        cards = g.cards.length;
      g.set(s.folder.id, { x, y: 4, w: chips.get(s) });
      x += chips.get(s) + 2;
      const from = x;
      run(s.ids);
      x = from + (x - from) * f;
      for (const one of [...s.ids.map((id) => g.get(id)), ...g.cards.slice(cards)]) Object.assign(one, { end: x - 2, f });
    };
    kept.forEach(shelve);
    run(saved);
    g.rule = ruled ? { x: x + 1, y: 12 } : null;
    if (ruled) x += 11;
    loose.forEach(shelve);
    run(rest);
    g.width = x - 2;
    g.height = 44;
    return g;
  }
  const full = wide - 24,
    tile = (full - 12) / 3,
    stack = Math.ceil(n / 3) * 50,
    pinTop = n || kept.length ? 60 : 38,
    pad = 4;
  pins.forEach((id, i) =>
    g.set(id, {
      x: (i % 3) * (tile + 6),
      y: pinTop + Math.floor(i / 3) * 50,
      w: mix(38, tile, p),
    }),
  );
  let y = pinTop + stack;
  g.gridEnd = y;
  const run = (ids, x, w) => {
    let from = 0;
    for (const id of ids) {
      const block = blockOf.get(id);
      if (id === block?.[0]) {
        from = y;
        y += pad;
      }
      g.set(id, { x: x + (block ? pad : 0), y, w: mix(38, w - (block ? 2 * pad : 0), p) });
      y += 38;
      if (block && id === block.at(-1)) {
        g.cards.push({ ids: block, x, y: from, w, h: y - 2 + pad - from });
        y += pad;
      }
    }
  };
  const shelve = (s) => {
    const f = foldOf(ws, s.folder),
      cards = g.cards.length,
      head = { x: 0, y, w: full, empty: !s.ids.length };
    g.set(s.folder.id, head);
    y += 38;
    const from = y;
    run(s.ids, 14, full - 14);
    if (head.empty) y += HINT;
    y = from + (y - from) * f;
    for (const one of [...s.ids.map((id) => g.get(id)), ...g.cards.slice(cards)]) Object.assign(one, { end: y, f });
  };
  kept.forEach(shelve);
  // During a drag the empty heading is a target above New Tab.
  g.savedY = y;
  g.showSaved = saved.length > 0 || (ws === state && !!drag?.moved);
  if (g.showSaved) {
    y += 22;
    run(saved, 0, full);
    g.rule = { x: 8, y: y + 5 };
    y += 12;
  } else g.rule = null;
  g.newY = y;
  y += 38;
  loose.forEach(shelve);
  run(rest, 0, full);
  g.width = full;
  g.height = y;
  return g;
}

const paned = (id, ws = state) => blocksOf(ws).some((b) => b.includes(id));
function makeCell(id) {
  const n = el('<div class="tab"></div>'),
    c = { id, n };
  for (const k of ["x", "y", "w"]) c[k] = tabMotion(0);
  c.o = tabMotion(1);
  c.select = button("", () => send({ select: id }));
  c.select.className = "select";
  c.select.dataset.tab = id;
  c.mark = text("span", "");
  c.mark.className = "mark";
  c.label = text("span", "");
  c.label.className = "label";
  c.zz = glyph("sleep");
  c.sk = el('<i class="sk line" aria-hidden="true"></i>');
  c.sk.style.width = 34 + ((id * 37) % 32) + "%";
  c.select.append(c.mark, c.label, c.sk, c.zz);
  c.remove = button("", () => send({ removePin: id }));
  c.remove.append(glyph("trash-2"));
  c.remove.className = "act remove";
  // A pin that is closed here is gone from the list, too. Undo brings it back.
  c.close = button("", () => send(c.pinned ? { removePin: id } : { close: id }));
  // Closing a background pin mustn't take the cursor out of New Tab search.
  c.close.onmousedown = e => {
    if (e.button === 0 && id !== state.active && document.activeElement.matches(".start input")) e.preventDefault();
  };
  c.close.append(glyph("close"));
  c.close.className = "act close";
  c.select.onauxclick = (e) => {
    // The middle button only unloads a pin, like the shortcut.
    if (e.button === 1 && !c.close.hidden) send({ close: id });
  };
  n.append(c.select, c.remove, c.close);
  return c;
}
const LATE = 12000; // a page that takes longer is not about to arrive
function fillCell(c, tab, active = state.active, ws = state, pre = null) {
  const on = tab.id === active,
    split = pre ? pre.panedSet.has(tab.id) : paned(tab.id, ws),
    folder = pre ? pre.folderById.get(tab.folder) : ws.folders.find((f) => f.id === tab.folder),
    icon = pre ? pre.icon : iconNow();
  // Folding a folder says nothing new about a thousand tabs.
  const known = [tab.title, tab.url, tab.icon, tab.loading, tab.asleep, tab.pinned, tab.saved, tab.folder, on,
    split, folder?.name, icon].join("\n");
  if (c.known === known) return void (c.tab = tab);
  c.known = known;
  const host = hostOf(tab.url),
    title = tab.url === "about:blank" ? "New tab" : tab.title || host,
    say = (node, words) => {
      if (node.title === words) return;
      node.title = words;
      node.setAttribute("aria-label", words);
    };
  // Only what is not known yet gets a skeleton. A reload keeps its name and icon.
  if (!tab.loading || c.url !== tab.url) c.since = performance.now();
  if (tab.loading && !c.busy) c.late = setTimeout(() => settle(c), LATE);
  // The icon follows the end of loading by a moment, so the globe waits for it.
  if (!tab.loading && c.busy) {
    clearTimeout(c.late);
    c.late = setTimeout(() => settle(c), 450);
  }
  c.url = tab.url;
  c.busy = tab.loading;
  c.tab = tab;
  if (tab.loading) c.hope = true;
  const naming = tab.loading && c.hope && title === host,
    named = c.n.classList.contains("naming") && !naming;
  c.pinned = tab.pinned;
  c.grid = tab.pinned && !tab.saved && !folder && !split;
  drawMark(c.mark, tab, c.hope, c.grid);
  c.n.classList.toggle("naming", naming);
  c.n.classList.toggle("active", on);
  c.n.classList.toggle("paned", split);
  c.select.setAttribute("aria-current", on);
  c.select.setAttribute("aria-busy", tab.loading);
  const where = [split && "In Split View", tab.saved && "In Saved", folder && "In folder " + folder.name].filter(Boolean).join(", ");
  if (where) c.select.setAttribute("aria-description", where);
  else c.select.removeAttribute("aria-description");
  say(c.select, title + (tab.asleep ? ", sleeping" : ""));
  const kept = savedRow(tab);
  c.remove.hidden = !kept;
  c.n.classList.toggle("persistent", !!kept);
  c.n.classList.toggle("unloaded", !!tab.asleep);
  say(c.remove, tab.saved ? "Remove from Saved" : "Remove from pinned folder");
  say(c.close, tab.pinned ? "Close tab and remove from " + (tab.saved ? "Saved" : folder ? "pinned folder" : "pinned tabs") : "Close " + title);
  if (c.label.textContent !== title) c.label.textContent = title;
  if (named) sharpen(c.label, 1);
}
function settle(c) {
  c.hope = false;
  if (!c.tab) return;
  drawMark(c.mark, c.tab, false, c.grid);
  if (c.n.classList.contains("naming")) {
    c.n.classList.remove("naming");
    sharpen(c.label, 1);
  }
}

/* ---------- folders ---------- */
function makeHead(id) {
  const n = el('<div class="folder"><button type="button" class="fold"><span class="mark"></span><span class="label"></span><span class="count"></span></button><p class="hint" aria-hidden="true">Drop tabs here</p></div>'),
    h = { id, n, folder: true };
  for (const k of ["x", "y", "w"]) h[k] = tabMotion(0);
  h.o = tabMotion(1);
  [h.fold, h.hint] = n.children;
  [h.mark, h.label, h.count] = h.fold.children;
  h.fold.dataset.folder = id;
  h.shut = glyph("folder");
  h.wide = glyph("folder-open");
  h.mark.append(h.shut, h.wide);
  h.fold.onclick = () => {
    const f = state.folders.find((x) => x.id === id);
    if (!f || naming) return;
    foldTo(id, !f.open);
    send({ foldFolder: [id, !f.open] });
  };
  return h;
}
function fillHead(h, folder, count) {
  h.of = folder;
  if (h.label.textContent !== folder.name) h.label.textContent = folder.name;
  h.count.textContent = count || "";
  h.fold.title = folder.name;
  h.fold.setAttribute("aria-label", `Folder ${folder.name}, ${count} ${count === 1 ? "tab" : "tabs"}${folder.pinned ? ", pinned" : ""}`);
  h.fold.setAttribute("aria-expanded", folder.open);
}
// Everything below a folder follows its height, so the list moves as one.
function foldTo(id, open) {
  let f = folds.get(id);
  if (!f) folds.set(id, (f = tabMotion(open ? 1 : 0)));
  f.to(open ? 1 : 0, "collapse");
}
/* A folder is named where it lies. The host asks for it after making one. */
let naming = null;
window.nameFolder = (id) => {
  const h = heads.get(id);
  if (!h || naming?.id === id) return;
  naming?.end(true);
  menus.close();
  const was = h.of.name,
    input = el('<input class="rename" maxlength="40" autocomplete="off" spellcheck="false" aria-label="Folder name">');
  naming = {
    id,
    end(save) {
      if (naming?.id !== id) return;
      naming = null;
      const name = input.value.trim(),
        inside = input === document.activeElement;
      input.onblur = null;
      input.remove();
      h.n.classList.remove("naming");
      if (save && name && name !== was) {
        h.label.textContent = name;
        send({ renameFolder: [id, name] });
      }
      if (inside) h.fold.focus({ preventScroll: true });
      if (!TOP()) sidebar.matches(":hover") ? updateWidth() : leaveSidebar();
    },
  };
  input.value = was;
  input.onkeydown = (e) => {
    e.stopPropagation();
    if (e.isComposing) return;
    if (e.key !== "Enter" && e.key !== "Escape") return;
    e.preventDefault(); // or the same key would fold the folder, which has the keyboard next
    naming?.end(e.key === "Enter");
  };
  input.onblur = () => naming?.end(true);
  h.n.classList.add("naming");
  h.n.append(input);
  if (!TOP()) {
    hovering = true;
    updateWidth();
  }
  h.n.scrollIntoView({ block: "nearest", inline: "nearest" });
  input.focus({ preventScroll: true });
  input.select();
};

// What is drawn this instant, offsets included.
const drawn = (c, g) => ({
  x: g.x + c.x.value,
  y: g.y + c.y.value,
  w: g.w + (c.w?.value || 0),
});
function* movers() {
  yield* cells;
  yield* heads;
}
function standing() {
  const was = new Map();
  if (geometry) for (const [id, c] of movers()) if (geometry.has(id)) was.set(id, drawn(c, geometry.get(id)));
  return was;
}
// Hold a node where it was, then let it glide home. Speed carries over.
function glideFrom(c, was, now, token, wait = 0) {
  for (const k of ["x", "y", "w"]) {
    if (!c[k] || was[k] === undefined) continue;
    const gap = was[k] - now[k];
    if (Math.abs(gap) < 0.5 && !c[k].value) continue;

    c[k].set(gap);
    const go = () => c[k].to(0,c === lit && k === "y" ? (gap > 0 ? "lead" : "trail") : token);
    if (wait && !reduced()) setTimeout(go, wait);
    else go();
    if (c === lit && k === "y") {
      lit.bottom.set(gap);
      const end = () => lit.bottom.to(0,gap > 0 ? "trail" : "lead");
      if (wait && !reduced()) setTimeout(end, wait);
      else end();
    }
  }
}

/* The block behind the tabs of a split glides like they do. A new one fades in
   where it belongs, and one that is gone fades out where it was. A card stays with
   its split for as long as one tab of it does. */
function moveCards(glide = true, wait = 0, snap = false) {
  const free = new Set(cards),
    want = geometry.cards.map((at, slot) => ({ at, slot }));
  for (const w of want) {
    w.card = [...free].find((c) => c.o.target && c.ids?.some((id) => w.at.ids.includes(id)));
    free.delete(w.card);
  }
  for (const w of want) {
    const kept = w.card && glide && w.card.at;
    if (!w.card) {
      w.card = cards.find((c) => free.has(c) && !c.o.target && !c.o.value) || newCard();
      free.delete(w.card);
    }
    const c = w.card;
    Object.assign(c, { ids: w.at.ids, slot: w.slot, last: w.at });
    for (const k of ["x", "y", "w", "h"]) {
      c[k].set(kept ? kept[k] - w.at[k] : 0);
      const go = () => c[k].to(0, "pane");
      if (wait && !reduced()) setTimeout(go, wait);
      else go();
    }
    if (snap) c.o.set(1);
    else c.o.to(1, "menu");
  }
  for (const c of free) {
    c.slot = -1;
    if (snap) c.o.set(0);
    else c.o.to(0, "menu");
  }
}
const alike = (a, b) => a.length === b.length && a.every((id, i) => id === b[i]);
const samePlace = (a, b) =>
  a === b || !!(a && b && a.id === b.id && a.folder === b.folder && !!a.saved === !!b.saved && alike(a.split, b.split) && alike(a.tabs, b.tabs));
// The heading, divider and New Tab follow the same glides as the rows.
function moveSections(previous, wait = 0, snap = false) {
  const shift = (motion, from, to) => {
    if (snap || from == null || to == null) return motion.set(0);
    if (from === to) return;
    motion.set(motion.value + from - to);
    const go = () => motion.to(0, "pane");
    if (wait && !reduced()) setTimeout(go, wait);
    else go();
  };
  shift(savedShift, previous?.savedY, geometry.savedY);
  if (!snap) shift(newDrop, previous?.newY, geometry.newY);
  if (snap) rule.o.set(geometry.rule ? 1 : 0);
  if (geometry.rule && previous?.rule && !snap) glideFrom(rule, drawn(rule, previous.rule), geometry.rule, "pane", wait);
  rule.o.to(geometry.rule ? 1 : 0, "menu");
  savedFade.to(geometry.showSaved ? 1 : 0, "menu");
}
/* Show the list in the order it would have. Everything in the way glides aside. */
function rearrange(next) {
  if (samePlace(next, arranged)) return;
  const previous = geometry, moved = next?.id ?? arranged.id;
  arranged = next;
  const rows = listed();
  geometry = tabGeometry(state, room4tabs, arranged, rows);
  moveSections(previous);
  const from = next && state.tabs.find((t) => t.id === next.id)?.folder;
  // Only the dragged row and its original split can change presentation.
  for (const id of state.splits.find((ids) => ids.includes(moved)) || [moved]) {
    const c = cells.get(id);
    if (!c) continue;
    c.n.classList.toggle("paned", rows.blockOf.has(id));
    c.known = null;
    c.grid = rows.grid.includes(id);
  }
  for (const [id, c] of movers()) {
    const was = previous.get(id), now = geometry.get(id);
    if (!was || !now || (was.x === now.x && was.y === now.y && was.w === now.w)) continue;
    glideFrom(c, drawn(c, was), now, "menu");
  }
  for (const [id, h] of heads) h.n.classList.toggle("aimed", next?.folder === id && id !== from);
  moveCards();
  tabDirty = true;
  drawLater();
}
/* Every place a tab can be dropped at. Pins stay among pins or go into a folder, a
   tab from outside does not cut a block in two, and one of a block changes places
   in it (and on the screen), or leaves the split when it is pulled out of it.
   The other tabs lie the same way whichever place is taken, so they are listed
   once for as long as the tab is held. `at` is how many of a list come before. */
let seats = null; // { of, id, ... }
function placesOf(id) {
  if (seats?.of === state && seats.id === id) return seats;
  const { grid, shelves, saved, rest, blocks } = listed(state, null),
    byId = new Map(state.tabs.map((t) => [t.id, t])),
    tab = byId.get(id),
    block = blocks.find((b) => b.includes(id)),
    mates = block ? block.filter((x) => x !== id) : [],
    tile = grid.includes(id),
    lists = [
      { ids: grid, folder: null, grid: true },
      ...shelves.map((s) => ({ ids: s.ids, folder: s.folder.id, shut: !s.folder.open })),
      ...(saved.length || (drag?.moved && !across()) ? [{ ids: saved, folder: null, saved: true, empty: !saved.length }] : []),
      { ids: rest, folder: null },
    ],
    // The whole order is only written down for the place that is taken.
    order = (list, ids) => lists.flatMap((l) => (l === list ? ids : l.ids.filter((x) => x !== id)));
  seats = { of: state, id, tile, inBlock: [], lists: [] };
  if (block) {
    const list = lists.find((l) => l.ids.includes(id)),
      from = list.ids.indexOf(block[0]);
    for (let i = 0; i <= mates.length; i++) {
      const next = [...mates.slice(0, i), id, ...mates.slice(i)],
        ids = [...list.ids.slice(0, from), ...next, ...list.ids.slice(from + block.length)];
      seats.inBlock.push({ tabs: order(list, ids), id, split: next, folder: tab.folder, saved: tab.saved });
    }
  }
  for (const list of lists) list.ids = list.ids.filter((x) => x !== id);
  const others = lists.flatMap((l) => l.ids),
    left = listed(
      {
        tabs: others.map((x) => byId.get(x)),
        folders: state.folders,
        splits: blocks.flatMap((b) => (b !== block ? [b] : mates.length > 1 ? [mates] : [])),
      },
      null,
    ),
    rank = new Map(others.map((x, i) => [x, i])),
    // Tabs of a block count from the one that says where it lies.
    ranks = (ids) => {
      let last = -1;
      return ids.map((x) => (last = Math.max(last, rank.get(x))));
    };
  seats.blocks = left.blocks.length;
  let before = 0;
  for (const list of lists) {
    const shelf = left.shelves.find((s) => s.folder.id === list.folder),
      ids = list.grid ? left.grid : list.saved ? left.saved : shelf ? shelf.ids : left.rest,
      seen = ranks(ids),
      gaps = [0]; // edges of blocks above each place
    ids.forEach((x, i) => {
      const own = left.blockOf.get(x);
      gaps.push(gaps[i] + (own ? (own[0] === x) + (own.at(-1) === x) : 0));
    });
    const one = { ...list, of: shelf?.folder, count: ids.length, gaps, places: [] };
    seats.lists.push(one);
    const barred =
      (block && tab.pinned && !tab.saved && tab.folder === null) || (tile ? !list.grid && list.folder === null : list.grid);
    if (!barred) {
      let at = 0;
      for (let i = 0; i <= list.ids.length; i++) {
        while (at < seen.length && seen[at] < before + i) at++;
        if (list.shut && i < list.ids.length) continue;
        const above = left.blockOf.get(list.ids[i - 1]);
        if (above && above === left.blockOf.get(list.ids[i])) continue;
        one.places.push({
          at,
          get how() {
            const how = {
              tabs: order(list, [...list.ids.slice(0, i), id, ...list.ids.slice(i)]),
              id,
              split: mates,
              folder: list.folder,
              saved: list.saved,
            };
            Object.defineProperty(this, "how", { value: how });
            return how;
          },
        });
      }
    }
    before += list.ids.length;
  }
  // Folders come in the order they were made, but pinned ones are shown first.
  const row = (l) => (l.grid ? 0 : l.saved ? 2 : !l.of ? 4 : l.of.pinned ? 1 : 3);
  seats.lists.sort((a, b) => row(a) - row(b));
  return seats;
}
/* The place whose middle is nearest to the middle of the tab in the hand. No
   place depends on what is shown now, so the list never flickers between two.
   Between the end of a folder and the row after it, the side decides. This runs
   for every step of the pointer: one walk down the list, with the numbers that
   tabGeometry would give the tab at each place. */
function placeNear(id, x, y, left) {
  const top = across(),
    { p, wide } = strip,
    { tile: pin, inBlock, lists, blocks } = placesOf(id),
    [grid, ...others] = lists,
    kept = others.some((l) => l.of?.pinned || (top && l.saved)),
    fold = (l) => (l.of ? foldOf(state, l.of) : 1);
  let best,
    least = Infinity;
  const offer = (place, far) => {
    // Two places can be one spot. The first has it, whatever the last digit says.
    if (far < least - 1e-6) [best, least] = [place, far];
  };
  for (const how of inBlock) {
    const g = tabGeometry(state, room4tabs, how).get(id);
    offer({ how }, top ? Math.abs(g.x + g.w / 2 - x) - g.w / 2 : Math.abs(g.y + 18 - y) + Math.abs(g.x - left) * 0.3 - 19);
  }
  if (top) {
    const chips = others.map((l) => (l.of ? chipWidth(l.of.name) : 0)),
      weight = others.reduce((sum, l) => sum + l.count * fold(l), 0),
      // Tabs get narrower with one more in the grid, or in a list that is open.
      width = (pins, more) => {
        const fixed = pins * 44 + (pins || kept ? 11 : 0) + others.reduce((sum, l, i) => sum + (l.of ? chips[i] + 2 : 0), 0) + blocks * 6;
        return clamp((room4tabs - fixed) / Math.max(1, weight + more) - 2, 38, 190);
      };
    for (const place of grid.places) offer(place, Math.abs(place.at * 44 + 19 - x));
    let edge = grid.count * 44, // what does not change with the width of a tab
      tabs = 0, // and how many tabs come before
      ruling = !!(grid.count || kept); // the line between pinned and loose
    others.forEach((l, i) => {
      if (ruling && !l.saved && !l.of?.pinned) {
        ruling = false;
        edge += 11;
      }
      const f = fold(l),
        tw = width(grid.count, f),
        head = edge + tabs * (tw + 2);
      if (l.of) edge += chips[i] + 2;
      const from = edge + tabs * (tw + 2);
      for (const place of l.places)
        offer(
          place,
          l.shut
            ? Math.abs(head + chips[i] / 2 - x)
            : Math.abs(from + place.at * (tw + 2) + l.gaps[place.at] * 3 + tw / 2 - x),
        );
      edge += l.gaps[l.count] * 3 * f;
      tabs += l.count * f;
    });
    return best?.how;
  }
  const full = wide - 24,
    tile = (full - 12) / 3,
    end = (n) => (n || kept ? 60 : 38) + Math.ceil(n / 3) * 50;
  if (pin && y < end(grid.count + 1))
    for (const place of grid.places) {
      const middle = (place.at % 3) * (tile + 6) + mix(38, tile, p) / 2;
      offer(place, Math.hypot(middle - x, 60 + Math.floor(place.at / 3) * 50 + 18 - y));
    }
  let from = end(grid.count),
    loose = false;
  const free = !pin || y >= from;
  for (const l of others) {
    if (l.saved) from += 22;
    if (!loose && !l.saved && !l.of?.pinned) {
      loose = true;
      from += 38; // the button for a new tab
    }
    const head = from;
    if (l.of) from += 38;
    // Along the indented edge, leave room to append to the last pinned
    // folder. The middle of the heading always accepts the first Saved row.
    const inset = kept && left > 7 ? 8 : 0;
    if (l.saved && y >= head - 22 + inset && y < head && l.places.length) return l.places[0].how;
    // An empty heading offers only its own area. A small movement on
    // the first regular row should never silently save it.
    if (free && (!l.empty || y < head + 12))
      for (const place of l.places)
        offer(
          place,
          l.shut
            ? Math.abs(head + 18 - y) + Math.abs(left) * 0.3
            : Math.abs(from + place.at * 38 + l.gaps[place.at] * 4 + 18 - y) + Math.abs((l.of ? 14 : 0) - left) * 0.3,
        );
    if (l.saved) from += 12;
    from += (l.count * 38 + l.gaps[l.count] * 4 + (l.of && !l.count ? HINT : 0)) * fold(l);
  }
  return best?.how;
}

/* Most of a long list is out of sight. While it moves, only the rows that are or
   were near the part that shows are drawn. The others wait in `stale` until all is
   at rest, and then some of them are drawn in every frame. */
const NEAR = 240, // how far beyond the edge a row is still drawn
  SLICE = 80,
  stale = new Set(),
  sight = { top: 0, high: 0 }; // kept, because asking for it lays out the page
let catching = false,
  catcher = 0;
function catchUp() {
  catcher = 0;
  if (stale.size && floeCurve.resting) {
    catching = tabDirty = true;
    drawNow();
    catching = false;
  }
  if (stale.size && !catcher) catcher = requestAnimationFrame(catchUp);
}
$("scroll").addEventListener("scroll", (e) => {
  sight.top = e.target.scrollTop;
  if (!stale.size) return;
  tabDirty = true;
  drawNow();
}, { passive: true });
new ResizeObserver(([{ contentRect }]) => {
  sight.high = contentRect.height;
  if (!stale.size) return;
  tabDirty = true;
  drawLater();
}).observe($("scroll"));

let listKey = "",
  listSpace,
  geometry;
function renderTabs() {
  if (drag?.moved) return;
  // Loading, title and icon updates don't move a tab. Keep scroll, focus
  // and in-progress glides intact instead of measuring the whole strip.
  const key = JSON.stringify([state.current, state.tabs.map(t => [t.id, t.folder, t.pinned, t.saved]),
    state.folders, state.active, state.splits, arranged, iconNow()]);
  if (key === listKey) {
    for (const tab of state.tabs) {
      const c = cells.get(tab.id), old = c?.tab;
      if (old && (old.title !== tab.title || old.url !== tab.url || old.icon !== tab.icon ||
          old.loading !== tab.loading || old.asleep !== tab.asleep)) fillCell(c, tab);
    }
    return;
  }
  listKey = key;
  tabDirty = true;
  const first = listSpace === undefined,
    before = listSpace,
    order = state.spaces.map((s) => s[0]),
    // In the top bar the whole strip moves, so its tabs just change places.
    swap = !first && listSpace !== state.current && across(),
    way =
      first || swap || listSpace === state.current
        ? 0
        : order.indexOf(state.current) > order.indexOf(listSpace)
          ? 1
          : -1;
  listSpace = state.current;
  // 1. where everything is now
  const was = standing(),
    litWas = lit.at,
    previous = geometry,
    widthWas = geometry && Math.min(geometry.width, room4tabs);
  // 2. the new list
  const held = document.activeElement,
    keep = new Set([...state.tabs, ...state.folders].map((t) => t.id)),
    newWas = geometry?.newY ?? 0;
  if (way) {
    liftList(before);
    // Back again before it was gone: the real list takes the picture's place.
    leftovers.get(state.current)?.n.remove();
    leftovers.delete(state.current);
    was.clear();
  }
  let closing = false;
  for (const [id, c] of [...movers()]) {
    if (keep.has(id)) continue;
    if (naming?.id === id) naming.end(false);
    (c.folder ? heads : cells).delete(id);
    stale.delete(c);
    folds.delete(id);
    clearTimeout(c.late);
    if (swap) c.n.remove();
    if (swap || way) continue; // gone, or in the picture
    closing = true;
    goners.add(c);
    c.last = was.get(id) || { x: 0, y: 0, w: 38 };
    for (const k of ["x", "y", "w"]) c[k].set(0);
    c.n.inert = true;
    c.n.classList.add("gone");
    c.o.to(0, 130).then(() => {
      c.n.remove();
      goners.delete(c);
    });
  }
  const fresh = [];
  const folderCounts = new Map();
  const folderById = new Map();
  const panedSet = new Set();
  for (const s of blocksOf(state)) for (const id of s) panedSet.add(id);
  for (const f of state.folders) folderById.set(f.id, f);
  for (const t of state.tabs) if (t.folder !== null) folderCounts.set(t.folder, (folderCounts.get(t.folder) || 0) + 1);
  const pre = { panedSet, folderById, icon: iconNow() };
  for (const f of state.folders) {
    let h = heads.get(f.id);
    if (!h) {
      heads.set(f.id, (h = makeHead(f.id)));
      fresh.push(h);
    }
    foldTo(f.id, f.open);
    fillHead(h, f, folderCounts.get(f.id) || 0);
  }
  const rows = listed(),
    { grid, shelves, saved, rest } = rows,
    byId = new Map(state.tabs.map((t) => [t.id, t])),
    shelf = (pinned) => shelves.filter((s) => s.folder.pinned === pinned).flatMap((s) => [s.folder.id, ...s.ids]);
  for (const [group, ids] of [
    [pinnedGroup, grid],
    [keptGroup, shelf(true)],
    [savedGroup, saved],
    [regularGroup, [...shelf(false), ...rest]],
  ]) {
    let next = group.firstElementChild;
    for (const id of ids) {
      const tab = byId.get(id);
      let c = heads.get(id) || cells.get(id);
      if (!c) {
        cells.set(id, (c = makeCell(id)));
        fresh.push(c);
      }
      if (tab) fillCell(c, tab, state.active, state, pre);
      while (next?.classList.contains("gone")) next = next.nextElementSibling;
      if (next === c.n) next = next.nextElementSibling;
      else group.insertBefore(c.n, next);
    }
  }
  if (held !== document.activeElement && tabList.contains(held)) held.focus({ preventScroll: true });
  // 3. glide from there to here
  measureTabs();
  geometry = tabGeometry(state, room4tabs, arranged, rows);
  const kept = state.folders.some((f) => f.pinned);
  pinnedGroup.hidden = !grid.length;
  keptGroup.hidden = !kept;
  pinnedHead.hidden = !(grid.length || kept) || across();
  pinnedHead.lastChild.textContent = geometry.pinCount || "";
  // A closed row fades first. Then the gap closes behind it.
  const wait = closing ? 130 : 0;
  for (const [id, c] of movers()) if (was.has(id) && !swap) glideFrom(c, was.get(id), geometry.get(id), "pane", wait);
  if (!first && !swap && !way)
    for (const c of fresh) {
      c.y.set(-4);
      c.y.to(0, "menu");
      c.o.set(0);
      c.o.to(1, "menu");
    }
  moveCards(!way && !swap, wait, !!way);
  const chosen = cells.get(state.active);
  if (chosen && litWas && !way && !swap) glideFrom(lit, litWas, drawn(chosen, geometry.get(chosen.id)), "menu", wait);
  else {
    for (const k of ["x", "y", "w"]) lit[k].set(0);
    lit.bottom.set(0);
    lit.o.set(swap || way ? 1 : 0);
  }
  lit.o.to(chosen ? 1 : 0, "menu");
  moveSections(previous, wait, swap || way);
  if (swap) newShift.set(0);
  if (across() && widthWas !== undefined && !swap) {
    const gap = widthWas - Math.min(geometry.width, room4tabs);
    if (Math.abs(gap) > 0.5) {
      newShift.set(newShift.value + gap);
      const go = () => newShift.to(0, "pane");
      if (wait && !reduced()) setTimeout(go, wait);
      else go();
    }
  }
  if (way) {
    newDrop.set(newDrop.value + newWas - geometry.newY);
    newDrop.to(0, "page");
    const scroll = $("scroll");
    reel.to(reel.target + way * scroll.clientWidth, "page").then((done) => done && dropLeftovers());
  }
  drawNow();
  if (chosen && geometry.get(chosen.id).f !== 0)
    reveal(chosen, first || way || reduced() ? "auto" : "smooth");
  const left = way && leftovers.get(before);
  if (left) {
    // As tall as the view, so that it never adds to what can be scrolled.
    const scroll = $("scroll");
    Object.assign(left.n.style, { top: scroll.scrollTop + "px", height: scroll.clientHeight + "px" });
    tabList.append(left.n);
  }
}

function drawTabs(p, wide, side) {
  const sameStrip = strip.wide === wide && strip.p === p && !across() && !strip.top;
  if (!tabDirty && sameStrip) return;
  tabDirty = false;
  strip = { p, wide, side, top:across() };
  if (!state || !geometry) return;
  const top = across(),
    full = wide - 24,
    tile = (full - 12) / 3,
    say = top ? 1 : clamp((p - 0.25) / 0.6),
    moving = !top && p > 0 && p < 1;
  if (top && leftovers.size) dropLeftovers();
  const slid = top ? 0 : reelOff();
  for (const { n, at } of leftovers.values()) put(n, { transform: at2(at - reel.value, 0) });
  // During a drag, rearrange already computed these positions. Only a
  // resize or a folding folder changes them between pointer events.
  if (!drag?.moved || !sameStrip || [...folds.values()].some((f) => f.moving)) geometry = tabGeometry();
  put(tabList, { width: geometry.width + "px", height: geometry.height + "px" });
  // What a folder does not show yet is cut off at its edge and fades with it.
  const beyond = (g, r, h = 36) =>
    g.end === undefined || g.f === 1 ? 0 : Math.max(0, top ? r.x + r.w - g.end : r.y + h - g.end);
  const paintCell = (c, g) => {
    const r = drawn(c, g),
      offset = c.w.value,
      // f is how far this row has become a pinned tile.
      // In a split or a folder a row is up to 22 narrower, and that is no such step.
      f = top ? 0 : c.grid ? 1 - clamp(offset / (full - tile)) : clamp((-offset - 22) / (full - tile - 22)),
      base = moving || offset ? Math.max(top ? r.w : full, r.w) : r.w,
      cut = base - r.w,
      hid = beyond(g, r),
      o = c.o.value * (g.f ?? 1);
    put(c.n, {
      transform: at2(r.x + slid, r.y),
      width: base + "px",
      opacity: o,
      visibility: g.f === 0 ? "hidden" : "",
      filter: c.o.value < 1 && !drag ? `blur(${((1 - c.o.value) * 5).toFixed(2)}px)` : "",
      clipPath: cut + hid > 0.3 ? `inset(0 ${(cut + (top ? hid : 0)).toFixed(2)}px ${(top ? 0 : hid).toFixed(2)}px 0 round 8px)` : "",
    });
    put(c.mark, {
      transform: f ? `translateX(${((Math.max(38, Math.min(r.w, c.grid ? g.w : tile)) / 2 - 19) * f).toFixed(2)}px)` : "",
    });
    const shown = say * (1 - f) * (top && c.grid ? 0 : 1);
    put(c.label, { opacity: shown });
    put(c.zz, { visibility: shown > 0.5 ? "" : "hidden" });
    return r;
  };
  const paintHead = (h, g) => {
    const r = drawn(h, g),
      f = folds.get(h.id)?.value ?? 0;
    put(h.n, {
      transform: at2(r.x + slid, r.y),
      width: r.w + "px",
      opacity: h.o.value,
      filter: h.o.value < 1 ? `blur(${((1 - h.o.value) * 5).toFixed(2)}px)` : "",
    });
    put(h.shut, { opacity: 1 - f });
    put(h.wide, { opacity: f });
    put(h.count, { opacity: 1 - f });
    put(h.hint, { opacity: g.empty ? f : 0, visibility: g.empty && f ? "visible" : "hidden" });
  };
  for (const [id, h] of heads) if (geometry.has(id)) paintHead(h, geometry.get(id));
  // A row that was drawn in sight has to leave it as well.
  const from = sight.top - NEAR - 38,
    to = sight.top + sight.high + NEAR,
    near = (y) => y > from && y < to;
  let spare = SLICE;
  for (const [id, c] of cells) {
    const g = geometry.get(id);
    if (!g) continue;
    const y = g.y + c.y.value;
    if (!top && sight.high && c.drawnAt !== undefined && id !== state.active && !near(y) && !near(c.drawnAt)) {
      if (!catching) stale.add(c);
      if (!catching || !stale.has(c) || spare-- <= 0) continue;
    }
    stale.delete(c);
    c.drawnAt = y;
    const r = paintCell(c, g);
    if (r && id === state.active) {
      lit.at = { x: r.x + lit.x.value, y: r.y + lit.y.value, w: r.w + lit.w.value };
      const tall = Math.max(0,(!top && c.grid ? 44 : 36)+lit.bottom.value-lit.y.value),
        hid = beyond(g, lit.at, tall);
      put(lit.n, {
        transform: at2(lit.at.x + slid, lit.at.y),
        width: Math.max(0, lit.at.w - (top ? hid : 0)) + "px",
        height: Math.max(0, tall - (top ? 0 : hid)) + "px",
        opacity: lit.o.value * (g.f ?? 1),
      });
    }
  }
  if (stale.size && !catcher) catcher = requestAnimationFrame(catchUp);
  if (!cells.has(state.active)) put(lit.n, { opacity: 0 });
  for (const c of goners) (c.folder ? paintHead : paintCell)(c, c.last);
  for (const card of cards) {
    const now = geometry.cards[card.slot];
    if (now) card.last = now;
    const g = card.last;
    if (!g) {
      put(card.n, { opacity: 0, visibility: "hidden" });
      continue;
    }
    const r = (card.at = { x: g.x + card.x.value, y: g.y + card.y.value, w: g.w + card.w.value, h: g.h + card.h.value }),
      hid = beyond(g, r, r.h),
      o = card.o.value * (g.f ?? 1);
    put(card.n, {
      transform: at2(r.x + slid, r.y),
      width: Math.max(0, r.w - (top ? hid : 0)) + "px",
      height: Math.max(0, r.h - (top ? 0 : hid)) + "px",
      opacity: o,
      visibility: o > 0.002 ? "visible" : "hidden",
    });
  }
  if (geometry.rule) {
    const r = drawn(rule, geometry.rule);
    put(rule.n, {
      transform: at2(r.x + slid, r.y),
      width: top ? "1px" : full - 16 + "px",
      height: top ? "20px" : "var(--hair)",
    });
  }
  put(rule.n, { opacity: rule.o.value });
  put(savedHead, {
    transform: at2(slid, (geometry.savedY || 0) + savedShift.value),
    opacity: top ? 0 : say * savedFade.value,
  });
  put(pinnedHead, {
    transform: at2(slid, 38),
    opacity: !top && !pinnedHead.hidden ? say : 0,
  });
  put(space, { transform:top ? "" : at2(0,0) });
  const off = drawSwipe() || 0;
  put(newTab, { transform:top ? at2(newShift.value+off,0) : at2(0,geometry.newY+newDrop.value) });
}

/* A picture of another container's tabs, for the swipe in the top bar. */
function stripOf([, active, tabs, folders, splits], at) {
  const ws = { tabs, folders, splits },
    n = el('<div class="strip" inert aria-hidden="true"></div>'),
    g = tabGeometry(ws, roomFor(at));
  for (const { ids, x, y, w, h, f } of g.cards)
    if (f !== 0) n.append(el(`<i class="card" style="transform:${at2(x, y)};width:${w}px;height:${h}px"></i>`));
  for (const folder of folders) {
    const h = makeHead(folder.id),
      { x, y, w } = g.get(folder.id);
    fillHead(h, folder, tabs.filter((t) => t.folder === folder.id).length);
    put(h.n, { transform: at2(x, y), width: w + "px" });
    put(h.shut, { opacity: folder.open ? 0 : 1 });
    put(h.wide, { opacity: folder.open ? 1 : 0 });
    n.append(h.n);
  }
  for (const tab of tabs) {
    const c = makeCell(tab.id),
      { x, y, w, f } = g.get(tab.id);
    if (f === 0) continue;
    c.hope = false;
    fillCell(c, { ...tab, loading: false }, active, ws);
    clearTimeout(c.late);
    const on = tab.id === active,
      back = on && el('<i class="lit"></i>');
    if (on) n.append(back);
    for (const node of on ? [back, c.n] : [c.n]) put(node, { transform: at2(x, y), width: w + "px" });
    if (c.grid) {
      c.n.classList.add("tile");
      put(c.label, { opacity: 0 });
      put(c.zz, { opacity: 0 });
      put(c.mark, { transform: `translateX(${(w / 2 - 18).toFixed(2)}px)` });
    }
    n.append(c.n);
  }
  if (g.rule) n.append(el(`<i class="rule" style="transform:${at2(g.rule.x, g.rule.y)};width:1px;height:20px"></i>`));
  const more = el('<i class="more-tabs"></i>');
  more.append(glyph("plus"));
  put(more, { transform: at2(g.width + 2, 4) });
  n.append(more);
  return n;
}
