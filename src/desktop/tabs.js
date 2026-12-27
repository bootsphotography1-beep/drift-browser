// Row folds, container glides and the two edges of the selection all use
// the same interruptible easing as the drawer. No per-tab work on a peek.
let tabDirty = true;

/* ---------- site icons ---------- */
// A null update releases the data URL once the last tab using it leaves.
const siteIcons = new Map();
window.siteIcon = (key, data) => data === null ? siteIcons.delete(key) : siteIcons.set(key, data);
// A cherry blossom, one path for each petal. A new tab wears it, and the setup fills it in.
const BLOSSOM = `<svg class="blossom" viewBox="-13 -12.6 26 26" aria-hidden="true">${[0, 72, 144, 216, 288]
  .map((a) => `<path transform="rotate(${a})" d="M0-1.6C-3.4-3.4-6.6-8.6-2.5-12.2L0-10L2.5-12.2C6.6-8.6 3.4-3.4 0-1.6Z"/>`)
  .join("")}</svg>`;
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
   icon by day a piece of slate. */
function drawMark(mark, tab, busy) {
  const data = tab.icon && siteIcons.get(tab.icon),
    kind = data
      ? tab.icon
      : tab.url === "about:blank"
        ? "blank"
        : tab.url === "floe:settings"
          ? "settings"
          : busy
            ? "busy"
            : "none",
    was = mark.dataset.icon;
  if (was === kind) return;
  mark.dataset.icon = kind;
  mark.classList.remove("dim", "pale");
  if (kind === "blank") mark.innerHTML = BLOSSOM;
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
  if (was === "busy") sharpen(mark.firstChild, 0.8);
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
  motion.to = (v,token) => to(v, floeCurve.MS[token] || (token === "pane" ? 300 : 240));
  return motion;
}
/* One element per tab, kept for as long as the tab lives. Every tab is placed
   by numbers, so the rail, the open list, the pinned grid and the top bar are
   the same elements in different places. Changes to the list glide from where
   a tab is drawn now to where it belongs. */
const cells = new Map(),
  goners = new Set();
const tabList = $("tabs"),
  newTab = $("new"),
  pinnedHead = el('<div class="pinned-head" aria-hidden="true"><span>Pinned</span><span class="pinned-count"></span></div>'),
  pinnedGroup = el('<div class="pinned" role="group" aria-label="Pinned"></div>'),
  regularGroup = el('<div class="regular"></div>');
const lit = { n: el('<i class="lit" aria-hidden="true"></i>') },
  rule = { n: el('<i class="rule" aria-hidden="true"></i>') };
tabList.append(lit.n, rule.n, pinnedHead, pinnedGroup, regularGroup);
for (const k of ["x", "y", "w"]) lit[k] = tabMotion(0);
lit.o = tabMotion(0);
lit.bottom = tabMotion(0);
rule.x = tabMotion(0);
rule.y = tabMotion(0);
rule.o = tabMotion(0);
const newShift = tabMotion(0);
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
// Where every tab belongs for any open amount p.
function tabGeometry(tabs = state.tabs, space4 = room4tabs) {
  const { p, wide } = strip,
    g = new Map(),
    pins = [],
    rest = [];
  for (const t of tabs) (t.pinned ? pins : rest).push(t.id);
  const n = pins.length;
  if (across()) {
    const x0 = n ? n * 44 + 11 : 0,
      tw = clamp((space4 - x0) / Math.max(1, rest.length) - 2, 38, 190);
    pins.forEach((id, i) => g.set(id, { x: i * 44, y: 4, w: 38 }));
    rest.forEach((id, i) => g.set(id, { x: x0 + i * (tw + 2), y: 4, w: tw }));
    g.rule = n ? { x: n * 44 + 1, y: 12 } : null;
    g.width = x0 + rest.length * (tw + 2) - 2;
    g.height = 44;
    return g;
  }
  const full = wide - 24,
    tile = (full - 12) / 3,
    stack = Math.ceil(n / 3) * 50,
    pinTop = n ? 60 : 38,
    newY = n ? pinTop + stack : 38,
    y0 = newY + 38;
  g.stack = stack;
  g.pinCount = n;
  g.newY = newY;
  pins.forEach((id, i) =>
    g.set(id, {
      x: (i % 3) * (tile + 6),
      y: pinTop + Math.floor(i / 3) * 50,
      w: mix(38, tile, p),
    }),
  );
  rest.forEach((id, i) => g.set(id, { x: 0, y: y0 + i * 38, w: mix(38, full, p) }));
  g.rule = null;
  g.width = full;
  g.height = y0 + rest.length * 38;
  return g;
}

const paned = (id) => state.panes.length > 1 && state.panes.includes(id);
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
  c.pin = button("", () => send({ pin: id }));
  c.pin.append(glyph("pin"));
  c.pin.className = "act pin";
  c.tile = button("", () => send(paned(id) ? { unsplit: id } : { dropTab: id }));
  c.tile.append(glyph("split"));
  c.tile.className = "act tile";
  c.close = button("", () => send({ close: id }));
  c.close.append(glyph("close"));
  c.close.className = "act close";
  c.select.oncontextmenu = (e) => {
    e.preventDefault();
    c.pin.click();
  };
  c.select.onauxclick = (e) => {
    if (e.button === 1 && !c.pinned) c.close.click();
  };
  n.append(c.select, c.tile, c.pin, c.close);
  return c;
}
const LATE = 12000; // a page that takes longer is not about to arrive
function fillCell(c, tab, active = state.active) {
  const host = hostOf(tab.url),
    title = tab.url === "about:blank" ? "New tab" : tab.title || host,
    on = tab.id === active,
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
  drawMark(c.mark, tab, c.hope);
  c.n.classList.toggle("naming", naming);
  c.n.classList.toggle("active", on);
  c.n.classList.toggle("paned", paned(tab.id));
  c.select.setAttribute("aria-current", on);
  c.select.setAttribute("aria-busy", tab.loading);
  say(c.select, title + (tab.asleep ? ", sleeping" : ""));
  say(c.pin, tab.pinned ? "Unpin this tab" : "Pin this tab");
  say(c.tile, paned(tab.id) ? "Take out of Split View" : "Open in Split View");
  say(c.close, "Close " + title);
  c.close.hidden = tab.pinned;
  c.zz.style.display = tab.asleep ? "" : "none";
  if (c.label.textContent !== title) c.label.textContent = title;
  if (named) sharpen(c.label, 1);
}
function settle(c) {
  c.hope = false;
  if (!c.tab) return;
  drawMark(c.mark, c.tab, false);
  if (c.n.classList.contains("naming")) {
    c.n.classList.remove("naming");
    sharpen(c.label, 1);
  }
}
// The tab as drawn this instant, offsets included.
const drawn = (c, g) => ({
  x: g.x + c.x.value,
  y: g.y + c.y.value,
  w: g.w + (c.w?.value || 0),
});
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

let listKey = "",
  listSpace,
  geometry;
function renderTabs() {
  if (drag?.moved) return;
  const key = JSON.stringify([state.current, state.tabs, state.active, state.panes]);
  if (key === listKey) return;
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
  if (way || swap) sky.gust(-(way || Math.sign(order.indexOf(state.current) - order.indexOf(before))));
  // 1. where everything is now
  const was = new Map();
  if (geometry) for (const [id, c] of cells) if (geometry.has(id)) was.set(id, drawn(c, geometry.get(id)));
  const litWas = lit.at,
    ruleWas = geometry?.rule && drawn(rule, geometry.rule),
    widthWas = geometry && Math.min(geometry.width, room4tabs);
  // 2. the new list
  const held = document.activeElement,
    keep = new Set(state.tabs.map((t) => t.id));
  let closing = false;
  for (const [id, c] of cells) {
    if (keep.has(id)) continue;
    cells.delete(id);
    clearTimeout(c.late);
    if (swap) {
      c.n.remove();
      continue;
    }
    closing = !way;
    goners.add(c);
    c.last = was.get(id) || { x: 0, y: 0, w: 38 };
    for (const k of ["x", "y", "w"]) c[k].set(0);
    c.n.inert = true;
    c.n.classList.add("gone");
    if (way) c.x.to(-28 * way, "pane");
    c.o.to(0, way ? "press" : 130).then(() => {
      c.n.remove();
      goners.delete(c);
    });
  }
  const fresh = [];
  for (const [group, pinned] of [
    [pinnedGroup, true],
    [regularGroup, false],
  ]) {
    let next = group.firstElementChild;
    for (const tab of state.tabs) {
      if (tab.pinned !== pinned) continue;
      let c = cells.get(tab.id);
      if (!c) {
        cells.set(tab.id, (c = makeCell(tab.id)));
        fresh.push(c);
      }
      fillCell(c, tab);
      while (next?.classList.contains("gone")) next = next.nextElementSibling;
      if (next === c.n) next = next.nextElementSibling;
      else group.insertBefore(c.n, next);
    }
  }
  if (held !== document.activeElement && tabList.contains(held)) held.focus({ preventScroll: true });
  const pinCount = state.tabs.filter((t) => t.pinned).length;
  pinnedGroup.hidden = !pinCount;
  pinnedHead.hidden = !pinCount || across();
  pinnedHead.lastChild.textContent = pinCount || "";
  // 3. glide from there to here
  measureTabs();
  geometry = tabGeometry();
  // A closed row fades first. Then the gap closes behind it.
  const wait = closing ? 90 : 0;
  for (const [id, c] of cells) if (was.has(id) && !swap) glideFrom(c, was.get(id), geometry.get(id), "pane", wait);
  if (!first && !swap)
    for (const c of fresh) {
      if (way) {
        c.x.set(28 * way);
        c.x.to(0, "pane");
      } else {
        c.y.set(-4);
        c.y.to(0, "menu");
      }
      c.o.set(0);
      c.o.to(1, "menu");
    }
  const chosen = cells.get(state.active);
  if (chosen && litWas && !way && !swap) glideFrom(lit, litWas, drawn(chosen, geometry.get(chosen.id)), "menu", wait);
  else {
    for (const k of ["x", "y", "w"]) lit[k].set(0);
    lit.bottom.set(0);
    lit.o.set(swap ? 1 : 0);
  }
  lit.o.to(chosen ? 1 : 0, "menu");
  if (swap) rule.o.set(geometry.rule ? 1 : 0);
  if (geometry.rule && ruleWas && !way && !swap) glideFrom(rule, ruleWas, geometry.rule, "pane");
  rule.o.to(geometry.rule ? 1 : 0, "menu");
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
  drawNow();
  chosen?.n.scrollIntoView({
    block: "nearest",
    inline: "nearest",
    behavior: first || reduced() ? "auto" : "smooth",
  });
}

function drawTabs(p, wide, side) {
  if (!tabDirty && strip.wide === wide && !across() && !strip.top) return;
  tabDirty = false;
  strip = { p, wide, side, top:across() };
  if (!state || !geometry) return;
  const top = across(),
    full = wide - 24,
    tile = (full - 12) / 3,
    say = top ? 1 : clamp((p - 0.25) / 0.6),
    moving = !top && p > 0 && p < 1;
  geometry = tabGeometry();
  put(tabList, { width: geometry.width + "px", height: geometry.height + "px" });
  const paintCell = (c, g) => {
    const r = drawn(c, g),
      offset = c.w.value,
      // f is how far this row has become a pinned tile.
      f = top ? 0 : c.pinned ? 1 - clamp(offset / (full - tile)) : clamp(-offset / (full - tile)),
      base = moving || offset ? Math.max(top ? r.w : full, r.w) : r.w,
      cut = base - r.w;
    put(c.n, {
      transform: at2(r.x, r.y),
      width: base + "px",
      opacity: c.o.value,
      filter: c.o.value < 1 && !drag ? `blur(${((1 - c.o.value) * 5).toFixed(2)}px)` : "",
      clipPath: cut > 0.3 ? `inset(0 ${cut.toFixed(2)}px 0 0 round 8px)` : "",
    });
    put(c.mark, {
      transform: f ? `translateX(${((Math.max(38, Math.min(r.w, c.pinned ? g.w : tile)) / 2 - 19) * f).toFixed(2)}px)` : "",
    });
    const shown = say * (1 - f) * (top && c.pinned ? 0 : 1);
    put(c.label, { opacity: shown });
    put(c.zz, { opacity: shown });
    return r;
  };
  for (const [id, c] of cells) {
    const r = geometry.has(id) && paintCell(c, geometry.get(id));
    if (r && id === state.active) {
      lit.at = { x: r.x + lit.x.value, y: r.y + lit.y.value, w: r.w + lit.w.value };
      put(lit.n, {
        transform: at2(lit.at.x, lit.at.y),
        width: Math.max(0, lit.at.w) + "px",
        height: Math.max(0,(!top && c.pinned ? 44 : 36)+lit.bottom.value-lit.y.value)+"px",
        opacity: lit.o.value,
      });
    }
  }
  if (!cells.has(state.active)) put(lit.n, { opacity: 0 });
  for (const c of goners) paintCell(c, c.last);
  if (geometry.rule) {
    const r = drawn(rule, geometry.rule);
    put(rule.n, {
      transform: at2(r.x, r.y),
      width: top ? "1px" : side - 16 + "px",
      height: top ? "20px" : "1px",
    });
  }
  put(rule.n, { opacity: rule.o.value });
  put(pinnedHead, {
    transform: at2(0, 38),
    opacity: !top && geometry.pinCount ? say : 0,
  });
  put(space, { transform:top ? "" : at2(0,0) });
  const off = drawSwipe() || 0;
  put(newTab, { transform:top ? at2(newShift.value+off,0) : at2(0,geometry.newY) });
}

/* A picture of another container's tabs, for the swipe in the top bar. */
function stripOf([, active, tabs], at) {
  const n = el('<div class="strip" inert aria-hidden="true"></div>'),
    g = tabGeometry(tabs, roomFor(at));
  for (const tab of tabs) {
    const c = makeCell(tab.id),
      { x, y, w } = g.get(tab.id);
    c.hope = false;
    fillCell(c, { ...tab, loading: false }, active);
    clearTimeout(c.late);
    const on = tab.id === active,
      back = on && el('<i class="lit"></i>');
    if (on) n.append(back);
    for (const node of on ? [back, c.n] : [c.n]) put(node, { transform: at2(x, y), width: w + "px" });
    if (tab.pinned) {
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
