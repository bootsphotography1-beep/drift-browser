/* The three dots above a pane. A click opens its menu. Dragged, the page folds up
   under them and leaves a sheet of glass, which lies wherever the pane would go
   while the other pages make room. Letting go opens the page there. */
const DOTS = '<button type="button" class="knob" aria-haspopup="menu" aria-keyshortcuts="ArrowLeft ArrowRight ArrowUp ArrowDown"><i></i><i></i><i></i></button>';
let tiling = null, // { panes, shape } the panes would have, or will have in a moment
  tileDrag = null;
const placesIn = (shape, count) => TILES[shape].slots[count];
const shapeFor = (shape, count) => (count === 2 ? TILES[shape].pair : count === 3 ? shape : "left");
const sameTiles = (a, b) => String(a.panes) === String(b.panes) && a.shape === b.shape;
function knobFor(v) {
  const k = el(DOTS);
  k.dataset.knob = v.id;
  k.onpointerenter = () => send("warm");
  k.onpointerdown = (e) => {
    if (e.button !== 0 || tileDrag || state.setup) return;
    k.setPointerCapture(e.pointerId);
    tileDrag = { v, k, pointer: e.pointerId, x: e.clientX, y: e.clientY, moved: false, armed: false, now: tilesNow() };
  };
  // Pressing it starts no selection. It still takes the keyboard.
  k.onmousedown = (e) => {
    e.preventDefault();
    k.classList.add("pressed");
    k.focus({ preventScroll: true });
  };
  k.onblur = () => k.classList.remove("pressed");
  k.onpointermove = (e) => {
    const d = tileDrag;
    if (d?.k !== k || d.pointer !== e.pointerId) return;
    if (!d.moved) {
      if (Math.hypot(e.clientX - d.x, e.clientY - d.y) < 6) return;
      liftTile();
    }
    aimTile(e);
  };
  k.onpointerup = (e) => {
    if (tileDrag?.k === k && tileDrag.pointer === e.pointerId) dropTile(true);
  };
  k.onlostpointercapture = k.onpointercancel = () => tileDrag?.k === k && dropTile(false);
  k.onclick = () => {
    if (k.spent) return void (k.spent = false);
    if (state.active !== v.id) send({ select: v.id });
    openMenu({ pane: v.id }, k.getBoundingClientRect());
  };
  k.onkeydown = (e) => {
    k.classList.remove("pressed");
    const side = { ArrowLeft: "left", ArrowRight: "right", ArrowUp: "top", ArrowDown: "bottom" }[e.key];
    if (!side || tileDrag) return;
    e.preventDefault();
    const next = moveTile(tilesNow(), v.id, side);
    if (next) settleTiles(next);
  };
  k.oncontextmenu = (e) => {
    e.preventDefault();
    k.click();
  };
  return k;
}
const tilesNow = () => ({ panes: state.panes, shape: state.shape });
const middleOf = ([l, t, r, b]) => [(l + r) / 2, (t + b) / 2];
/* Put one pane at a side of the window. Of two or three it takes that whole side,
   and the others keep their order. Of four it changes places with its neighbor. */
function moveTile({ panes, shape }, id, side) {
  const n = panes.length,
    slots = placesIn(shape, n),
    at = panes.indexOf(id),
    sideways = side === "left" || side === "right";
  if (n === 4) {
    const [x, y] = middleOf(slots[at]),
      far = { left: [-1, 0], right: [1, 0], top: [0, -1], bottom: [0, 1] }[side],
      to = slots.findIndex((s) => String(middleOf(s)) === String([x + far[0], y + far[1]]));
    return to < 0 ? null : swapTiles({ panes, shape }, at, to);
  }
  const k = sideways ? 1 : 0,
    order = panes
      .map((pane, i) => ({ pane, m: middleOf(slots[i]) }))
      .filter((x) => x.pane !== id)
      .sort((a, b) => a.m[k] - b.m[k] || a.m[1 - k] - b.m[1 - k])
      .map((x) => x.pane);
  return { panes: side === "left" || side === "top" ? [id, ...order] : [...order, id], shape: shapeFor(side, n) };
}
function swapTiles({ panes, shape }, a, b) {
  const next = [...panes];
  [next[a], next[b]] = [panes[b], panes[a]];
  return { panes: next, shape };
}
/* Where the pane in the hand would go for a pointer at (x, y), as parts of the
   page area. Everything is judged by where the panes were when it was picked up,
   so nothing flickers while they move. All dots lie at an upper edge, so the top
   counts only once the pointer has been further down, or rests there. */
function tileAt({ panes, shape }, id, x, y, armed, fx = 0.5, fy = 0.5) {
  const now = { panes, shape },
    n = panes.length,
    at = panes.indexOf(id);
  if (n === 2) {
    if (!upright(shape)) {
      if (y > 0.68) return moveTile(now, id, "bottom");
      if (armed && y < 0.3) return moveTile(now, id, "top");
      return moveTile(now, id, x < fx ? "left" : "right");
    }
    if (x < 0.24) return moveTile(now, id, "left");
    if (x > 0.76) return moveTile(now, id, "right");
    // Its dots lie on the line between both, so it takes a little more to pass it.
    return moveTile(now, id, y < fy + (at ? -0.08 : 0.08) ? "top" : "bottom");
  }
  if (n === 3) {
    if (x < 0.1) return moveTile(now, id, "left");
    if (x > 0.9) return moveTile(now, id, "right");
    if (y > 0.88) return moveTile(now, id, "bottom");
    if (armed && y < 0.14) return moveTile(now, id, "top");
  }
  const u = x < fx ? x / fx : 1 + (x - fx) / (1 - fx),
    w = y < fy ? y / fy : 1 + (y - fy) / (1 - fy),
    under = placesIn(shape, n).findIndex(([l, t, r, b]) => clamp(u, 0, 1.999) >= l && clamp(u, 0, 1.999) < r && clamp(w, 0, 1.999) >= t && clamp(w, 0, 1.999) < b);
  return under < 0 || under === at ? now : swapTiles(now, at, under);
}
function liftTile() {
  const d = tileDrag,
    tab = state.tabs.find((t) => t.id === d.v.id);
  d.moved = true;
  d.fx = splitX.value / UNIT;
  d.fy = splitY.value / UNIT;
  d.v.aim?.remove();
  const aim = (d.v.aim = el('<div class="aim" aria-hidden="true"><span class="mark"></span><b></b></div>')),
    mark = cells.get(d.v.id)?.mark;
  if (mark) aim.firstChild.replaceChildren(...[...mark.childNodes].map((x) => x.cloneNode(true)));
  aim.lastChild.textContent = tab?.url === "about:blank" ? "New tab" : tab?.title || hostOf(tab?.url || "");
  ice(aim, { touch: false });
  d.v.n.append(aim);
  d.v.veil.to(1, floeCurve.MS.row);
  document.body.classList.add("tiling");
  d.k.classList.add("held");
  hold(true);
}
function aimTile(e) {
  const d = tileDrag,
    x = clamp((e.clientX - main.x) / main.w),
    y = clamp((e.clientY - main.y) / main.h);
  clearTimeout(d.rest);
  const judge = () => {
    if (tileDrag !== d) return;
    const next = tileAt(d.now, d.v.id, x, y, d.armed || d.rested, d.fx, d.fy);
    if (tiling && sameTiles(tiling, next)) return;
    tiling = next;
    layout();
  };
  // Resting in the middle of the top counts until the pointer moves on.
  const middle = y < 0.14 && Math.abs(x - 0.5) < 0.16;
  if (!middle) d.rested = false;
  if (y > 0.34) d.armed = true;
  else if (!d.armed && !d.rested && middle && d.now.panes.length < 4)
    d.rest = setTimeout(() => {
      d.rested = true;
      judge();
    }, 260);
  judge();
}
// The panes stay as they were let go until the host has them like that as well.
let tilingTimer;
function settleTiles(next) {
  clearTimeout(tilingTimer);
  if (!next || sameTiles(next, tilesNow())) tiling = null;
  else {
    const mine = (tiling = next);
    send({ tile: [next.panes, next.shape] });
    tilingTimer = setTimeout(() => {
      if (tiling !== mine || tileDrag) return;
      tiling = null;
      layout();
    }, 700);
  }
  layout();
}
function dropTile(keep) {
  const d = tileDrag;
  if (!d) return;
  tileDrag = null;
  clearTimeout(d.rest);
  if (d.k.hasPointerCapture(d.pointer)) d.k.releasePointerCapture(d.pointer);
  if (!d.moved) return;
  // The click that ends a drag opens no menu.
  d.k.spent = true;
  setTimeout(() => (d.k.spent = false), 0);
  document.body.classList.remove("tiling");
  d.k.classList.remove("held");
  hold(false);
  settleTiles(keep ? tiling : null);
  d.v.veil.to(0, floeCurve.MS.page).then((done) => {
    if (!done) return;
    d.v.aim?.remove();
    d.v.aim = null;
  });
}
