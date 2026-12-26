/* One element per tab, kept for as long as the tab lives. Every tab is placed
   by numbers, so the rail, the open list, the pinned grid and the top bar are
   the same elements in different places. Changes to the list glide from where
   a tab is drawn now to where it belongs. */
const cells = new Map(),
  goners = new Set();
const tabList = $("tabs"),
  newTab = $("new"),
  pinnedGroup = el('<div class="pinned" role="group" aria-label="Pinned"></div>'),
  regularGroup = el('<div class="regular"></div>');
const lit = { n: el('<i class="lit" aria-hidden="true"></i>') },
  rule = { n: el('<i class="rule" aria-hidden="true"></i>') };
tabList.append(lit.n, rule.n, pinnedGroup, regularGroup);
for (const k of ["x", "y", "w"]) lit[k] = S(0, () => drawLater());
lit.o = S(0, () => drawLater(), "ratio");
rule.x = S(0, () => drawLater());
rule.y = S(0, () => drawLater());
rule.o = S(0, () => drawLater(), "ratio");
const newShift = S(0, () => drawLater());
const across = () => document.body.classList.contains("top");
let room4tabs = 400, // width the top bar can give to tabs
  strip = { p: 0, wide: 238, side: 54 };

function measureTabs() {
  if (!across()) return;
  const css = getComputedStyle(sidebar),
    gap = parseFloat(css.columnGap) || 0;
  room4tabs = Math.max(
    38,
    sidebar.clientWidth -
      parseFloat(css.paddingLeft) -
      parseFloat(css.paddingRight) -
      space.offsetWidth -
      38 -
      gap * 3 -
      Math.max(10, Math.min(22, innerWidth - 540)),
  );
}
// Where every tab belongs for any open amount p.
function tabGeometry() {
  const { p, wide } = strip,
    g = new Map(),
    pins = [],
    rest = [];
  for (const t of state.tabs) (t.pinned ? pins : rest).push(t.id);
  const n = pins.length;
  if (across()) {
    const x0 = n ? n * 44 + 11 : 0,
      tw = clamp((room4tabs - x0) / Math.max(1, rest.length) - 2, 38, 190);
    pins.forEach((id, i) => g.set(id, { x: i * 44, y: 4, w: 38 }));
    rest.forEach((id, i) => g.set(id, { x: x0 + i * (tw + 2), y: 4, w: tw }));
    g.rule = n ? { x: n * 44 + 1, y: 12 } : null;
    g.width = x0 + rest.length * (tw + 2) - 2;
    g.height = 44;
    return g;
  }
  const full = wide - 16,
    tile = (full - 18) / 4,
    stack = mix(n * 42, Math.ceil(n / 4) * 42, p),
    y0 = n ? stack + 15 : 0;
  pins.forEach((id, i) =>
    g.set(id, {
      x: (i % 4) * (tile + 6) * p,
      y: mix(i * 42, Math.floor(i / 4) * 42, p),
      w: mix(38, tile, p),
    }),
  );
  rest.forEach((id, i) => g.set(id, { x: 0, y: y0 + i * 38, w: mix(38, full, p) }));
  g.rule = n ? { x: 0, y: stack + 4 } : null;
  g.width = full;
  g.height = y0 + rest.length * 38;
  return g;
}

function makeCell(id) {
  const n = el('<div class="tab"></div>'),
    c = { id, n };
  for (const k of ["x", "y", "w"]) c[k] = S(0, () => drawLater());
  c.o = S(1, () => drawLater(), "ratio");
  c.select = button("", () => send({ select: id }));
  c.select.className = "select";
  c.select.dataset.tab = id;
  c.mark = text("span", "");
  c.mark.className = "mark";
  c.label = text("span", "");
  c.label.className = "label";
  c.zz = glyph("sleep");
  c.select.append(c.mark, c.label, c.zz);
  c.pin = button("", () => send({ pin: id }));
  c.pin.append(glyph("pin"));
  c.pin.className = "act pin";
  c.close = button("", () => send({ close: id }));
  c.close.append(glyph("close"));
  c.close.className = "act close";
  c.select.oncontextmenu = (e) => {
    e.preventDefault();
    c.pin.click();
  };
  c.select.onauxclick = (e) => {
    if (e.button === 1) c.close.click();
  };
  n.append(c.select, c.pin, c.close);
  return c;
}
function fillCell(c, tab) {
  const title = tab.url === "about:blank" ? "Start" : tab.title,
    on = tab.id === state.active,
    say = (node, words) => {
      if (node.title === words) return;
      node.title = words;
      node.setAttribute("aria-label", words);
    };
  c.pinned = tab.pinned;
  c.n.classList.toggle("active", on);
  c.select.setAttribute("aria-current", on);
  say(c.select, title + (tab.asleep ? " · Sleeping" : ""));
  say(c.pin, tab.pinned ? "Unpin this tab" : "Pin this tab");
  say(c.close, "Close " + title);
  c.close.hidden = tab.pinned;
  c.zz.style.display = tab.asleep ? "" : "none";
  const letter = Array.from(title.trim())[0]?.toUpperCase() || "·";
  if (c.mark.textContent !== letter) c.mark.textContent = letter;
  if (c.label.textContent !== title) c.label.textContent = title;
}
// The tab as drawn this instant, offsets included.
const drawn = (c, g) => ({
  x: g.x + c.x.value,
  y: g.y + c.y.value,
  w: g.w + (c.w?.value || 0),
});
// Hold a node where it was, then let it glide home. Speed carries over.
function glideFrom(c, was, now, token) {
  for (const k of ["x", "y", "w"]) {
    if (!c[k] || was[k] === undefined) continue;
    const gap = was[k] - now[k];
    if (Math.abs(gap) < 0.5 && !c[k].value) continue;
    const speed = c[k].velocity;
    c[k].set(gap);
    c[k].to(0, token, speed);
  }
}

let listKey = "",
  listSpace,
  geometry;
function renderTabs() {
  if (drag?.moved) return;
  const key = JSON.stringify([state.current, state.tabs, state.active]);
  if (key === listKey) return;
  listKey = key;
  const first = listSpace === undefined,
    order = state.spaces.map((s) => s[0]),
    way =
      first || listSpace === state.current
        ? 0
        : order.indexOf(state.current) > order.indexOf(listSpace)
          ? 1
          : -1;
  listSpace = state.current;
  // 1. where everything is now
  const was = new Map();
  if (geometry) for (const [id, c] of cells) if (geometry.has(id)) was.set(id, drawn(c, geometry.get(id)));
  const litWas = lit.at,
    ruleWas = geometry?.rule && drawn(rule, geometry.rule),
    widthWas = geometry && Math.min(geometry.width, room4tabs);
  // 2. the new list
  const held = document.activeElement,
    keep = new Set(state.tabs.map((t) => t.id));
  for (const [id, c] of cells) {
    if (keep.has(id)) continue;
    cells.delete(id);
    goners.add(c);
    c.last = was.get(id) || { x: 0, y: 0, w: 38 };
    for (const k of ["x", "y", "w"]) c[k].set(0);
    c.n.inert = true;
    c.n.classList.add("gone");
    if (way) c.x.to(-28 * way, "pane");
    c.o.to(0, way ? "press" : "menu").then(() => {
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
  pinnedGroup.hidden = !state.tabs.some((t) => t.pinned);
  // 3. glide from there to here
  measureTabs();
  geometry = tabGeometry();
  for (const [id, c] of cells) if (was.has(id)) glideFrom(c, was.get(id), geometry.get(id), "pane");
  if (!first)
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
  if (chosen && litWas && !way) glideFrom(lit, litWas, drawn(chosen, geometry.get(chosen.id)), "menu");
  else {
    for (const k of ["x", "y", "w"]) lit[k].set(0);
    lit.o.set(0);
  }
  lit.o.to(chosen ? 1 : 0, "menu");
  if (geometry.rule && ruleWas && !way) glideFrom(rule, ruleWas, geometry.rule, "pane");
  rule.o.to(geometry.rule ? 1 : 0, "menu");
  if (across() && widthWas !== undefined) {
    const gap = widthWas - Math.min(geometry.width, room4tabs);
    if (Math.abs(gap) > 0.5) {
      newShift.set(newShift.value + gap);
      newShift.to(0, "pane");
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
  strip = { p, wide, side };
  if (!state || !geometry) return;
  const top = across(),
    full = wide - 16,
    tile = (full - 18) / 4,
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
      clipPath: cut > 0.3 ? `inset(0 ${cut.toFixed(2)}px 0 0 round 9px)` : "",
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
  // The container button and New tab are cut to the same edge as the rows.
  const cut = top ? 0 : full - (side - 16),
    clip = cut > 0.3 ? `inset(0 ${cut.toFixed(2)}px 0 0 round 9px)` : "";
  put(space, { clipPath: clip });
  put(newTab, { clipPath: clip, transform: top && newShift.value ? `translateX(${newShift.value}px)` : "" });
  for (const n of space.children) if (!n.classList.contains("dab")) put(n, { opacity: say });
  for (const n of newTab.querySelectorAll("span,kbd")) put(n, { opacity: say });
}
