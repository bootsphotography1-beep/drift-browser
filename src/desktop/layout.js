/* Window geometry. A few numbers hold the whole picture: how far the sidebar is
   open, how much room the pages make for it, side or top tabs, the dividers and
   the four edges of every pane. The sidebar and the tiles move on one curve,
   cubic-bezier(.65,0,.35,1). Each frame is computed from their current values, so any
   change can be turned around without a jump.

   Web pages are native views. A page keeps the larger of its old and new sizes
   while anything moves, is clipped to what may be seen, and takes its final size
   once, when everything has landed. */
const RAIL = 8,
  HEAD = 50,
  STRIP = 44,
  EDGE = 8,
  LIFT = 12, // the row of a pane's three dots
  BAND = 30, // the row of the traffic lights on macOS
  UNIT = 1000; // one pane slot, so a spring rests within a fraction of a pixel
const toggle = $("toggle");
const wideRail = () => Math.min(256, innerWidth - 32);
const drawLater = batch(drawNow);
const drawer = floeCurve.make(0, drawLater),
  room = floeCurve.make(0, drawLater),
  tabsUp = S(0, drawLater, "ratio"),
  splitX = floeCurve.make(500, drawLater),
  splitY = floeCurve.make(500, drawLater),
  inset = floeCurve.make(EDGE, drawLater), // around the pages
  lift = floeCurve.make(0, drawLater), // room for the dots, while there are tiles
  wash = floeCurve.make(0, drawLater); // what is left of the pages' old layout
let railMode = "hover",
  hovering = false,
  hoverTimer,
  started = false,
  tiles = 0,
  goalKey = "",
  lastLayout = "",
  main = { x: RAIL, y: HEAD, w: 0, h: 0 };

/* ---------- talking to the host ---------- */
// A slow native host only needs the newest pending frame.
let placing = false,
  queued;
function place(boxes) {
  if (placing) {
    queued = boxes;
    return;
  }
  placing = true;
  send({ layout: boxes });
}
window.placed = () => {
  placing = false;
  if (!queued) return;
  const latest = queued;
  queued = undefined;
  place(latest);
};

/* ---------- when the sidebar opens ---------- */
function expanded() {
  return !state.setup && (railMode === "wide" || hovering || containers.on || downloads.on || menus.on || naming || mode === "url");
}
function updateWidth() {
  if (!state || floating) return;
  const side = !TOP() && !state.setup;
  document.body.classList.toggle("wide", side && expanded());
  toggle.setAttribute("aria-label", railMode === "wide" ? "Hide sidebar" : "Keep sidebar open");
  $("edge").hidden = !side || railMode !== "hover";
  if (side) {
    if (topBar.parentNode !== sidebar) {
      topBar.prepend(toggle);
      sidebar.prepend(topBar);
      $("foot").prepend($("settings"),$("downloads"));
      $("foot").append($("split"));
      tabList.append(space,newTab);
      sidebar.prepend($("controls"));
    }
  } else if (topBar.parentNode === sidebar) {
    downloads.reset();
    document.body.prepend(topBar,$("controls"));
    $("drag-area").before($("downloads"),$("split"),$("settings"));
    sidebar.prepend(space);
    $("scroll").after(newTab);
  }
  // Tabs on top have no sidebar, so there is nothing to show or hide.
  if (TOP()) toggle.remove();
  update.place();
  layout();
}
window.cycleSidebar = () => {
  if (TOP()) return;
  clearTimeout(hoverTimer);
  railMode = railMode === "wide" ? "hover" : "wide";
  hovering = false;
  dismiss();
  containers.close();
  downloads.close();
  menus.close();
  updateWidth();
  send({preferences:change("side",railMode === "wide" ? "push" : "overlay")});
};
function peekSidebar() {
  clearTimeout(hoverTimer);
  if (railMode === "hover" && !hovering) {
    hovering = true;
    updateWidth();
  }
}
function leaveSidebar() {
  clearTimeout(hoverTimer);
  hoverTimer = setTimeout(() => {
    hovering = false;
    if (!drag) updateWidth();
  }, 160);
}
// On macOS a page covers the strip above, so the host watches the edge.
window.rim = (on) => {
  if (!state.mac || TOP() || state.setup || drag) return;
  if (on) peekSidebar();
  else if (hovering) leaveSidebar();
};
$("edge").onpointerenter = $("edge").onclick = peekSidebar;
$("edge").onpointerleave = leaveSidebar;
sidebar.onpointerenter = () => clearTimeout(hoverTimer);
sidebar.onpointerleave = leaveSidebar;
sidebar.onfocusin = e => { if(e.target.matches(":focus-visible")) peekSidebar(); };
sidebar.onfocusout = () => requestAnimationFrame(updateWidth);
window.addEventListener("blur", () => {
  if (!floating) {
    containers.close();
    downloads.close();
    menus.close();
    hovering = false;
    updateWidth();
  }
});
function focusStart(){
  const field = views.find(v=>v.id===state.active)?.page?.querySelector("input");
  if (field) hand(field);
  else openBar("url");
}
let sampleEpoch = 0, lastPeek = 0, sampleKey = "";
window.samplePage = (id,epoch,data) => {
  if (epoch !== lastPeek) return;
  const b = JSON.parse(lastLayout).find(box=>box.id===id);
  if (!b) return;
  const img = new Image();
  img.onload = () => {
    if (epoch !== lastPeek) return;
    const width = Math.min(b.width,wideRail()-b.x);
    if (width<=40 || b.height<40) return;
    const layer = floeLens.paint(img,b,width);
    layer.dataset.source = id;
    put(layer,{left:b.x+"px",top:b.y+"px",width:width+"px",height:b.height+"px"});
    const previous = $("samples").querySelector('[data-source="'+id+'"]');
    if (previous) previous.replaceWith(layer);
    else $("samples").append(layer);
  };
  img.src = "data:image/jpeg;base64,"+data;
};
function materialAt(peeking,side) {
  const web = views.filter(v=>v.kind==="web" && !v.leaving);
  // The host can lift the sidebar over pages, and only the sidebar. A pane that
  // the chrome draws itself would vanish, so beside one the pages make way.
  const local = state.mac && views.some(v=>v.kind && v.kind!=="web");
  const active = peeking && glass && web.length && !local;
  let value = 0;
  if (state.mac) {
    value = active ? Math.round(side) : 0;
    document.body.classList.toggle("native-glass",!!value);
  } else {
    const key = active ? JSON.stringify(web.map(v=>[v.id,state.tabs.find(t=>t.id===v.id)?.url])) : "";
    if (key !== sampleKey) {
      sampleKey = key;
      $("samples").replaceChildren();
      if (key) ++sampleEpoch;
    }
    value = key ? sampleEpoch : 0;
    put($("samples"),{width:wideRail()+"px",visibility:active?"visible":"hidden"});
  }
  if (value!==lastPeek) send({peek:lastPeek=value});
}
let scenic = false;
function showScenery(on) {
  if (on === scenic) return;
  scenic = on;
  const scenery = $("scenery");
  scenery.classList.toggle("on",on);
  sky.show(on);
}
/* ---------- panes ---------- */
// Edges are left, top, right, bottom in slot units. 0 to 2 is the page area.
let views = [];
const edges = (at) => at.map((v) => floeCurve.make(v * UNIT, drawLater));
const goals = (v) => v.e.map((s) => s.target / UNIT);
const values = (v) => v.e.map((s) => s.value / UNIT);
// Which way a pane comes from, and goes back to.
function outside([l, t, r, b], shape) {
  const sideways = b - t === 2 || (r - l < 2 && upright(shape));
  if (sideways) return l ? [l + 1, t, r + 1, b] : [l - 1, t, r - 1, b];
  return t ? [l, t + 1, r, b + 1] : [l, t - 1, r, b - 1];
}
function newView(id, at) {
  const n = el('<div class="pane"></div>');
  n.dataset.pane = id;
  n.addEventListener("pointerdown", () => {
    if (state.active !== id && !state.setup) send({ select: id });
  });
  vertical.before(n);
  const v = { id, n, e: edges(at), W: 0, H: 0, veil: floeCurve.make(0, drawLater) };
  v.knob = knobFor(v);
  n.after(v.knob);
  return v;
}
function dropView(v) {
  v.page?.stop?.();
  dropSkeleton(v);
  v.veil.set(0);
  v.knob.remove();
  v.n.remove();
  markKinds();
}
/* What `body:has(.remote)` and `body:has(.empty)` would say. With such a rule WebKit
   styles the whole document again after every change in it, however small. */
function markKinds() {
  for (const [name, kind] of [["has-page", "remote"], ["has-start", "empty"]])
    document.body.classList.toggle(name, !!document.querySelector(".pane." + kind));
}
function clearViews() {
  views.forEach(dropView);
  views = [];
  drawLater();
}
function fillView(v, quietly) {
  const tab = state.tabs.find((t) => t.id === v.id);
  if (!tab) return;
  const kind =
    tab.url === "about:blank" ? "start" : tab.url === "floe:settings" ? "settings" : "web";
  if (v.kind === kind) return;
  const old = v.page;
  v.kind = kind;
  v.n.classList.toggle("empty",kind === "start");
  v.n.classList.toggle("remote",kind === "web");
  v.n.classList.toggle("sheet",kind === "settings");
  markKinds();
  if (kind !== "web") dropSkeleton(v);
  v.page = null;
  if (old) {
    old.stop?.();
    leave(old);
  }
  if (kind === "start") v.page = startPage(v.id);
  if (kind === "settings") {
    stay(settings);
    if (macBrowser) send("browserStatus");
    v.page = settings;
  }
  if (!v.page) return;
  v.n.append(v.page);
  // Coming back starts at the top again, without a scroll event. Nothing is
  // measured for that: the page has no width yet, and all of it would be laid out
  // twice while it comes in.
  if (kind === "settings") atTop();
  if (kind === "start") arrive(v.page, quietly);
  else if (!quietly) enter(v.page.querySelector(".in"), 8, "pane");
}
/* A page that has never been shown yet. Paper lies where it will be, and the page
   comes in over it. Most pages are there before anyone would look for them, so the
   lines of a skeleton only appear when this one takes longer. The host says when
   the page covers all of it, and not before that is it taken away. */
const BONES = 220;
const SKELETON = `<div class="skel bare"><div class="sheet">${[
  "title", "by", "line", "line", "line short", "block", "line", "line", "line short",
]
  .map((c, i) => `<i class="sk ${c}" style="--n:${i}"></i>`)
  .join("")}</div><div class="late" hidden><p></p><button type="button">Try again</button></div></div>`;
function dropSkeleton(v) {
  clearTimeout(v.late);
  clearTimeout(v.bones);
  v.skel?.remove();
  v.skel = null;
}
// The page is coming in. A skeleton that has no lines yet will not need them.
window.arriving = (id) => {
  giveWay();
  const v = views.find((v) => v.id === id);
  if (!v) return;
  clearTimeout(v.bones);
  clearTimeout(v.late);
  // And a sheet that has not come up yet stays away, so what is there now goes
  // over into the page.
  if (v.skel?.classList.contains("soft") && +getComputedStyle(v.skel).opacity === 0) v.skel.classList.add("stay");
};
function tell(v, words) {
  clearTimeout(v.late);
  const [sheet, late] = v.skel.children;
  late.firstChild.textContent = words;
  late.hidden = false;
  sheet.classList.add("dim");
}
// Nothing is coming, so there is nothing to wait for.
window.unreached = (id, host) => {
  const v = views.find((v) => v.id === id && !v.leaving);
  if (v?.skel) tell(v, `${host} could not be reached.`);
};
function waitFor(v) {
  const tab = state.tabs.find((t) => t.id === v.id),
    fresh = v.kind === "web" && tab?.fresh;
  if (!fresh) return dropSkeleton(v);
  if (v.skel) return;
  v.skel = el(SKELETON);
  const skel = v.skel;
  // Over a page that floe drew itself it waits just as long, and then fades in.
  if (v.n.querySelector(".start,.set")) skel.classList.add("soft");
  v.n.append(skel);
  v.bones = setTimeout(() => skel.classList.remove("bare"), BONES);
  v.skel.querySelector("button").onclick = () => {
    send({ select: v.id });
    send("reload");
    dropSkeleton(v);
    waitFor(v);
  };
  v.late = setTimeout(
    () => tell(v, `Still waiting for ${hostOf(state.tabs.find((t) => t.id === v.id)?.url || "")}.`),
    LATE,
  );
}
// Match the panes to the state. Every tab keeps its own pane, so a split,
// a close or a reorder moves the pages that stay.
function syncViews(prev) {
  if (state.setup) return;
  const ids = state.panes,
    slots = state.slots,
    here = views.filter((v) => !v.leaving),
    // Two splits, or a split and a tab outside of it, change places at once.
    apart = prev && (prev.panes.length > 1 || ids.length > 1) && !prev.panes.some((id) => ids.includes(id)),
    same = prev && prev.current === state.current && !apart,
    arriving = !same || !here.length;
  const next = ids.map((id, i) => {
    let v = views.find((x) => x.id === id);
    if (v) {
      v.leaving = false;
      return v;
    }
    const out = here[i];
    if (out && !ids.includes(out.id)) {
      // Another tab in the same place takes over its edges and its size.
      v = newView(id, slots[i]);
      Object.assign(v, { e: out.e, W: out.W, H: out.H });
      out.replaced = v;
    } else {
      v = newView(id, arriving ? slots[i] : outside(slots[i], state.shape));
      if (!arriving) dropFrom(v, slots[i]);
    }
    return v;
  });
  for (const v of views) {
    if (next.includes(v)) continue;
    if (v.replaced) {
      const over = v.replaced;
      fillView(over);
      if (v.page && over.page) {
        over.n.animate([{ opacity: 0 }, { opacity: 1 }], reduced() ? FADE : timing("menu"));
        over.n.style.zIndex = 1;
        setTimeout(() => {
          dropView(v);
          over.n.style.zIndex = "";
        }, 200);
      } else dropView(v);
      v.stale = true;
    } else if (!same) {
      dropView(v);
      v.stale = true;
    } else if (!v.leaving) {
      v.leaving = true;
      const to = outside(
        goals(v).map((x) => clamp(Math.round(x), 0, 2)),
        prev.shape,
      );
      v.e.forEach((s, k) => s.to(to[k] * UNIT, floeCurve.MS.page));
    }
  }
  const last = views.filter((v) => v.leaving && !v.stale && !next.includes(v));
  views = [...next, ...last];
  next.forEach((v, i) => {
    fillView(v, arriving);
    waitFor(v);
    // Changing containers swaps the pages in place.
    if (!same) v.e.forEach((s, k) => s.set(slots[i][k] * UNIT));
    v.n.classList.toggle("focused", v.id === state.active && ids.length > 1);
  });
  if (landing && ids.includes(landing.id)) landing = null;
}
// A dropped tab becomes its pane where the pointer let go.
function dropFrom(v, slot) {
  if (landing?.id !== v.id) return;
  const down = !zoneAcross,
    mid = (down ? main.h * splitY.value : main.w * splitX.value) / UNIT,
    size = down ? main.h : main.w,
    at = (down ? landing.y - main.y : landing.x - main.x) - mid,
    start = clamp(1 + at / (size - mid), 1.02, 2),
    k = down ? 1 : 0;
  v.e[k].set(start * UNIT);
  v.e[k + 2].set((start + 1) * UNIT);
  v.dropping = true;
}

/* ---------- targets ---------- */
function aim(spring, to, token) {
  if (spring.target === to) return;
  started ? spring.to(to, token) : spring.set(to);
}
let drag = null,
  landing = null; // a tab let go over the drop zone, until its pane exists
const zone = $("zone"),
  zoned = S(0, drawLater, "ratio");
panes.prepend(zone); // under every pane, so an arriving page covers it
let zoneSlot, zoneHost, zoneAcross; // where it lies, who makes room for it, and to which side
function previewing() {
  const id = landing?.id ?? (drag?.over ? drag.id : null);
  if (id === null || state.setup) return null;
  const count = state.panes.length;
  return count < 4 && state.tabs.length > 1 && (count === 1 || !state.panes.includes(id)) ? id : null;
}
function layout() {
  if (!state || floating) return;
  const wide = document.body.classList.contains("wide"),
    top = TOP(),
    token = railMode === "wide" || room.target ? 320 : wide ? 250 : 200;
  if (!top && tabsUp.value === 1) {
    drawer.set(wide ? 1 : 0);
    room.set(wide && railMode === "wide" ? 1 : 0);
  }
  aim(tabsUp, top ? 1 : 0, "shift");
  if (!top) {
    aim(drawer, wide ? 1 : 0, token);
    aim(room, wide && railMode === "wide" ? 1 : 0, token);
  } else if (!started || tabsUp.value === 1) {
    drawer.set(0);
    room.set(0);
  }
  const guest = previewing(),
    count = state.panes.length;
  let { panes: order, shape } = tiling || state;
  if (guest !== null) {
    // Show the exact place the page will take.
    order = [...state.panes, guest];
    if (count === 3) order = TILES[shape].order.map((i) => order[i]);
    shape = shapeFor(shape, count + 1);
  }
  const all = placesIn(shape, order.length),
    slots = new Map(order.map((id, i) => [id, all[i]]));
  if (guest !== null) {
    const [l, t] = (zoneSlot = slots.get(guest));
    zoneHost = state.panes.find((id, i) => {
      const was = state.slots[i];
      return l >= was[0] && l < was[2] && t >= was[1] && t < was[3];
    });
    const was = state.slots[state.panes.indexOf(zoneHost)];
    zoneAcross = zoneSlot[2] - l < was[2] - was[0];
    const title = state.tabs.find((t) => t.id === guest)?.title;
    if (zone.textContent !== title) zone.textContent = title;
  }
  // One page fills the window. On macOS that goes for a new tab and Settings
  // too: a rounded corner would lie across the traffic lights. Tiles float.
  const alone = state.tabs.find((t) => t.id === state.panes[0])?.url,
    single = state.mac && count === 1 && guest === null,
    flush = single && alone !== "about:blank" && alone !== "floe:settings";
  const gap = single ? 0 : EDGE;
  if (count !== tiles || guest !== null || inset.moving) aim(inset, gap, floeCurve.MS.page);
  else if (inset.target !== gap) inset.set(gap);
  aim(lift, count > 1 || guest !== null ? LIFT : 0, floeCurve.MS.page);
  tiles = count;
  document.body.classList.toggle("flush", flush);
  document.body.classList.toggle("single", single);
  aim(zoned, guest !== null || views.some((v) => v.dropping) ? 1 : 0, "menu");
  document.body.classList.toggle("full", !!drag?.over && count === 4);
  if (!state.setup)
    views.forEach((v) => {
      if (v.leaving || !slots.has(v.id)) return;
      slots.get(v.id).forEach((x, k) => aim(v.e[k], x * UNIT, floeCurve.MS.page));
    });
  // A divider is as long as the line that panes meet on.
  const line = (k) => {
    const on = guest === null && count > 1 && !state.setup ? all.filter((a) => a[k] === 1) : [];
    return on.length ? [Math.min(...on.map((a) => a[1 - k])), Math.max(...on.map((a) => a[3 - k]))] : null;
  };
  seams = [line(0), line(1)];
  vertical.hidden = !seams[0];
  horizontal.hidden = !seams[1];
  started = true;
  drawNow();
}

let seams = [null, null];

/* ---------- one frame ---------- */
const spot = (v, mid, size) => (v <= 1 ? v * mid : mid + (v - 1) * (size - mid));
// Slot edges to pixels inside an area. Four pixels on each side of a divider.
function rectOf([l, t, r, b], area, fx, fy) {
  const mx = area.w * fx,
    my = area.h * fy,
    x = spot(l, mx, area.w) + 4 * clamp(l),
    y = spot(t, my, area.h) + 4 * clamp(t);
  return {
    x,
    y,
    w: spot(r, mx, area.w) - 4 * clamp(2 - r) - x,
    h: spot(b, my, area.h) - 4 * clamp(2 - b) - y,
  };
}
// A page lies below its dots.
function tileOf(at, area, fx, fy, up) {
  const r = rectOf(at, area, fx, fy);
  return { ...r, y: r.y + up, h: r.h - up };
}
function area(open, up, wide, gap) {
  const x = gap + (wide - gap) * open * (1 - up),
    // Tiles start under the traffic lights, unless the sidebar is there for them.
    y = mix(state.mac ? gap * mix(BAND / EDGE, 1, open) : gap, HEAD + STRIP, up);
  return { x, y, w: innerWidth - x - gap, h: innerHeight - y - gap };
}
const sideMat = $("mat-side"),
  topMat = $("mat-top");
function drawNow() {
  if (!state || floating || !started) return;
  const p = drawer.value,
    t = tabsUp.value,
    wide = wideRail(),
    side = wide * p * (1 - t);
  main = area(room.value, t, wide, inset.value);

  // Side tabs leave in the first third, top tabs arrive in the last half.
  const up = t >= 0.45;
  if (up !== document.body.classList.contains("top")) {
    document.body.classList.toggle("top", up);
    swipes(up);
    for (const c of cells.values()) for (const k of ["x", "y", "w"]) c[k].set(0);
    for (const s of [lit.x, lit.y, lit.bottom, lit.w, rule.x, rule.y, newShift]) s.set(0);
    put(sidebar, { width: up ? "" : wide + "px" }); // measured next, so it comes first
    measureTabs();
  }
  if (t === 1 && drawer.value) {
    drawer.set(0);
    room.set(0);
  }
  drawTabs(1, wide, wide);
  const shown = up ? clamp((t - 0.55) / 0.45) : 1 - clamp(t / 0.35);
  const shift = at2(side - wide,0);
  put(sidebar, {
    width: up ? "" : wide + "px",
    opacity: shown,
    transform: up ? at2(0,-16*(1-shown)) : shift,
    visibility: !up && !p && !drawer.target ? "hidden" : "visible",
  });
  const peeking = !up && !room.value && !room.target && (p || drawer.target);
  document.body.classList.toggle("peek",!!peeking);
  materialAt(peeking,side);
  put(sideMat, { width: wide+"px", top:"0px", transform:shift, visibility: up || (!p && !drawer.target) ? "hidden":"visible" });
  put(topMat, { transform: at2(0, -(HEAD + STRIP) * (1 - t)), visibility: t ? "visible" : "hidden" });
  put(topBar,{transform:up?at2(0,STRIP*t):""});
  // A new tab and the setup look out on the evening. Settings stand in front of it, and it goes out of focus.
  const shows = state.setup ? [] : state.panes.map(id=>state.tabs.find(tab=>tab.id===id)?.url),
    blank = state.setup || shows.includes("about:blank");
  if (blank || !shows.includes("floe:settings")) sky.calm = false;
  else sky.calm = true;
  showScenery(blank || (glass && shows.includes("floe:settings")));
  drawPages(side, wide);
}
const gripping = () => panes.classList.contains("resizing");
function drawPages(side, wide) {
  for (const v of views)
    if (v.leaving && still(...v.e)) {
      dropView(v);
      v.gone = true;
    }
  views = views.filter((v) => !v.gone);
  for (const v of views)
    if (v.dropping && still(...v.e)) {
      v.dropping = false;
      layout(); // the zone has done its job
      return;
    }
  const moving = views.flatMap((v) => [...v.e, v.veil]),
    held =
      zoned.target === 1 ||
      !still(drawer, room, tabsUp, inset, lift, wash, splitX, splitY, ...moving);
  const goal = area(TOP() ? 0 : room.target, tabsUp.target, wide, inset.target),
    dpr = devicePixelRatio || 1,
    snap = held ? (x) => Math.round(x * dpr) / dpr : Math.round,
    right = main.x + main.w,
    bottom = main.y + main.h,
    round = state.mac ? +((14 * clamp(inset.value / EDGE)).toFixed(1)) : 14;
  // WebKit takes a new size at once, under a picture of the old layout. The
  // picture dissolves while everything else moves.
  if (state.mac) {
    const key = JSON.stringify([goal, splitX.target, splitY.target, views.map(goals)]);
    if (key !== goalKey && goalKey && held && !gripping()) {
      wash.set(1);
      wash.to(0, floeCurve.MS.page);
    }
    goalKey = key;
  }
  // Place a box and cut it to the page area and to the sidebar's edge.
  const box = (v, r, size) => {
    const live = gripping() && !v.leaving;
    v.W = live ? r.w : held ? Math.max(v.W, size.w) : size.w;
    v.H = live ? r.h : held ? Math.max(v.H, size.h) : size.h;
    const x = main.x + r.x,
      y = main.y + r.y,
      l = Math.max(x, main.x, state.mac && lastPeek ? 0 : side),
      u = Math.max(y, main.y),
      e = Math.min(x + r.w, right),
      d = Math.min(y + r.h, bottom);
    return { x, y, l, u, e, d };
  };
  const dress = (node, v, r, b, content) => {
    const x = snap(b.x),
      y = snap(b.y),
      W = snap(v.W),
      H = snap(v.H),
      cut = [b.u - y, x + W - b.e, y + H - b.d, b.l - x].map((c) => Math.max(0, c));
    const trimmed = cut.some((c) => c > 0.6);
    put(node, {
      width: W + "px",
      height: H + "px",
      transform: at2(x, y),
      visibility: b.e - b.l > 0.5 && b.d - b.u > 0.5 ? "visible" : "hidden",
      clipPath: trimmed
        ? `inset(${cut.map((c) => c.toFixed(2) + "px").join(" ")} round ${b.l > b.x + 0.6 ? `0 ${round}px ${round}px 0` : round + "px"})`
        : "",
      borderRadius: state.mac ? round + "px" : "",
    });
    // A centered page stays centered in what can be seen of it.
    return { x: (r.w - v.W) / 2, y: (r.h - v.H) / 2 };
  };
  const boxes = [];
  for (const v of views) {
    const r = tileOf(values(v), main, splitX.value / UNIT, splitY.value / UNIT, lift.value),
      size = v.leaving
        ? { w: v.W, h: v.H }
        : tileOf(goals(v), goal, splitX.target / UNIT, splitY.target / UNIT, lift.target),
      web = v.kind === "web",
      b = box(v, r, size),
      mid = dress(v.n, v, r, b);
    const shut = v.veil.value;
    // The dots ride on the upper edge of the page, wherever it goes.
    put(v.knob, {
      transform: at2(b.x + r.w / 2 - 24, b.y - lift.value - 3),
      opacity: v.leaving ? 0 : lift.value / LIFT,
      visibility: lift.value > 0.5 && !v.leaving && b.e - b.l > r.w / 2 + 24 ? "visible" : "hidden",
    });
    v.aim?.style.setProperty("--on", shut.toFixed(3));
    if (v.page) {
      const shift = v.kind === "start" ? mid : { x: Math.max(28, r.w / 2 - 350) - Math.max(28, v.W / 2 - 350), y: 0 },
        body = v.page.querySelector(".col,.in");
      put(body, {
        transform: Math.abs(shift.x) > 0.3 || Math.abs(shift.y) > 0.3 ? at2(shift.x, shift.y) : "",
      });
    }
    if (web) {
      const x = Math.round(b.x),
        y = Math.round(b.y),
        W = Math.round(v.W),
        H = Math.round(v.H),
        l = clamp(Math.round(b.l) - x, 0, W),
        u = clamp(Math.round(b.u) - y, 0, H),
        e = clamp(Math.round(Math.min(b.e, right)) - x, l, W),
        d = clamp(Math.round(mix(Math.min(b.d, bottom), b.u, shut)) - y, u, H),
        // How far each edge goes along with the window's right and bottom edge. The
        // host moves the page together with the window, long before this is heard.
        [pl, pt, pr, pb] = values(v),
        along = (at, mid) => +clamp(spot(at, mid.value / UNIT, 1)).toFixed(4);
      // A page that is folded up completely leaves no line behind.
      const placed = { id: v.id, x, y, width: W, height: H, clip: shut > 0.998 ? [W, 0, 0, H] : [l, u, W - e, H - d], round,
        span: [innerWidth, innerHeight, along(pl, splitX), along(pt, splitY), along(pr, splitX), along(pb, splitY)] };
      if (state.mac && held && !v.leaving && !gripping())
        placed.goal = [Math.round(size.w), Math.round(size.h), +wash.value.toFixed(3)];
      boxes.push(placed);
    }
  }
  const serialized = JSON.stringify(boxes);
  if (lastLayout !== serialized) {
    lastLayout = serialized;
    place(boxes);
  }
  drawZone();
  positionSuggestions();
  const mx = (main.w * splitX.value) / UNIT,
    my = (main.h * splitY.value) / UNIT,
    [cols, rows] = seams.map((s) => s || [0, 2]),
    top = spot(cols[0], my, main.h) + 4 * clamp(cols[0]),
    left = spot(rows[0], mx, main.w) + 4 * clamp(rows[0]);
  put(vertical, {
    transform: at2(main.x + mx - 4, main.y + top),
    height: spot(cols[1], my, main.h) - 4 * clamp(2 - cols[1]) - top + "px",
  });
  put(horizontal, {
    transform: at2(main.x + left, main.y + my - 4),
    width: spot(rows[1], mx, main.w) - 4 * clamp(2 - rows[1]) - left + "px",
  });
}
// The zone rides the edge that uncovers it and stays until the page covers it.
function drawZone() {
  const o = zoned.value;
  put(zone, { opacity: o, visibility: o > 0.002 ? "visible" : "hidden" });
  if (!o || !zoneSlot) return;
  const full = tileOf(zoneSlot, main, splitX.value / UNIT, splitY.value / UNIT, lift.value),
    sideways = zoneAcross,
    host = views.find((v) => v.id === zoneHost);
  let gap = 0;
  if (host && !host.leaving) {
    const r = tileOf(values(host), main, splitX.value / UNIT, splitY.value / UNIT, lift.value);
    gap = sideways ? r.x + r.w + 8 - full.x : r.y + r.h + 8 + lift.value - full.y;
  }
  gap = Math.max(0, gap);
  put(zone, {
    width: full.w + "px",
    height: full.h + "px",
    transform: at2(main.x + full.x + (sideways ? gap : 0), main.y + full.y + (sideways ? 0 : gap)),
    clipPath: gap > 0.5 ? `inset(0 ${sideways ? gap : 0}px ${sideways ? 0 : gap}px 0 round 14px)` : "",
  });
}

/* Nothing gets marked while something is dragged across the pages. */
let holding = false;
function hold(on) {
  if (on === holding) return;
  holding = on;
  document.body.classList.toggle("holding", on);
  send({ hold: on });
}
addEventListener("selectstart", (e) => holding && e.preventDefault(), true);
// The glass around the tiles moves the window, as a title bar does.
$("surface").onmousedown = (e) => {
  if (state?.mac && e.clientY < main.y) topBar.onmousedown(e);
};

/* ---------- dividers ---------- */
const axis = (grip) => (grip === vertical ? splitX : splitY);
const ratios = new Map(); // where the dividers of every split were left, by tab
function keepRatios() {
  if (state.panes.length > 1) for (const id of state.panes) ratios.set(id, [splitX.target / 10, splitY.target / 10]);
}
function ratio(grip, value, ms) {
  const v = clamp(value, 25, 75);
  grip.setAttribute("aria-valuenow", Math.round(v));
  if (ms) axis(grip).to(v * 10, ms);
  else axis(grip).set(v * 10);
  keepRatios();
}
for (const grip of [vertical, horizontal]) {
  grip.onpointerdown = (e) => {
    if (e.button !== 0) return;
    grip.setPointerCapture(e.pointerId);
    panes.classList.add("resizing");
    hold(true);
  };
  // Pressing a divider starts no selection. It still takes the keyboard.
  grip.onmousedown = (e) => {
    e.preventDefault();
    grip.focus({ preventScroll: true });
  };
  // 1:1 while held, soft past the limits, then back to the nearest one.
  grip.onlostpointercapture = () => {
    panes.classList.remove("resizing");
    hold(false);
    ratio(grip, axis(grip).value / 10, floeCurve.MS.row);
  };
  grip.onpointermove = (e) => {
    if (!grip.hasPointerCapture(e.pointerId)) return;
    const raw =
        100 *
        (grip === vertical ? (e.clientX - main.x) / main.w : (e.clientY - main.y) / main.h),
      v = clamp(raw, 25, 75);
    grip.setAttribute("aria-valuenow", Math.round(v));
    axis(grip).set(10 * (reduced() ? v : v + floeMotion.rubber(raw - v, 12)));
  };
  grip.ondblclick = () => ratio(grip, 50, floeCurve.MS.row);
  grip.onkeydown = (e) => {
    const step = { ArrowLeft: -5, ArrowUp: -5, ArrowRight: 5, ArrowDown: 5 }[e.key];
    if (step) {
      e.preventDefault();
      ratio(grip, Number(grip.getAttribute("aria-valuenow")) + step, floeCurve.MS.row);
    }
  };
}

/* ---------- dragging a tab ---------- */
const ghost = $("ghost"),
  carry = {
    x: S(0, () => drawGhost()),
    y: S(0, () => drawGhost()),
    s: S(1, () => drawGhost(), "ratio"),
    o: S(0, () => drawGhost(), "ratio"),
  };
function drawGhost() {
  put(ghost, {
    transform: `${at2(carry.x.value, carry.y.value)} scale(${carry.s.value.toFixed(4)})`,
    opacity: carry.o.value,
    visibility: carry.o.value > 0.002 ? "visible" : "hidden",
  });
}
function inViewport(e) {
  const left = TOP() ? main.x : Math.max(main.x, mix(RAIL, wideRail(), drawer.value));
  return (
    e.clientX >= left &&
    e.clientX < main.x + main.w &&
    e.clientY >= main.y &&
    e.clientY < main.y + main.h
  );
}
// The pointer's speed over its last 80 ms, in pixels per second.
function release({ trail }) {
  const a = trail[0],
    b = trail.at(-1),
    dt = a && b.t > a.t ? (b.t - a.t) / 1000 : 0;
  return dt ? [(b.x - a.x) / dt, (b.y - a.y) / dt] : [0, 0];
}
function pickUp() {
  const { cell } = drag,
    r = cell.select.getBoundingClientRect(),
    width = Math.max(TOP() ? r.width : 150, Math.min(222, r.width));
  ghost.replaceChildren(cell.mark.cloneNode(true), text("span", cell.label.textContent));
  ghost.firstChild.removeAttribute("style");
  ghost.style.width = width + "px";
  Object.assign(drag, { moved: true, width, grabX: Math.min(drag.x - r.x, width - 16), grabY: drag.y - r.y });
  carry.s.set(1);
  carry.s.to(reduced() ? 1 : 1.03, "press");
  carry.o.to(1, "press");
  cell.o.to(0.44, "menu");
  document.body.classList.add("dragging");
  hold(true);
  requestAnimationFrame(creep);
}
// Open the place in the list that the tab in the hand is nearest to.
function sortDrag() {
  if (!drag?.moved) return;
  if (drag.over || !cells.has(drag.id)) return rearrange(null);
  const list = tabList.getBoundingClientRect();
  rearrange(placeNear(drag.id, carry.x.value + drag.width / 2 - list.x, carry.y.value + 18 - list.y, carry.x.value - list.x));
}
// A long list scrolls while the tab is held near one of its ends.
function creep() {
  if (!drag?.moved) return;
  requestAnimationFrame(creep);
  const last = drag.trail.at(-1),
    list = $("scroll"),
    r = list.getBoundingClientRect(),
    top = TOP(),
    at = last && (top ? last.x : last.y),
    [from, to] = top ? [r.left, r.right] : [r.top, r.bottom],
    near = Math.min(36, (to - from) / 4);
  if (!last || drag.over) return;
  const push = at < from + near ? at - from - near : at > to - near ? at - to + near : 0,
    was = top ? list.scrollLeft : list.scrollTop;
  if (!push) return;
  list.scrollBy(top ? clamp(push / 3, -12, 12) : 0, top ? 0 : clamp(push / 3, -12, 12));
  if ((top ? list.scrollLeft : list.scrollTop) !== was) sortDrag();
}
// The list keeps its new order until the host has it as well.
let settling;
const flat = ({ grid, shelves, saved, rest }) => [...grid, ...shelves.flatMap((s) => s.ids), ...saved, ...rest];
const sameHome = (t, how) => t?.folder === how.folder && !!t.saved === !!how.saved;
// Whether the host has the list as it was let go.
const agreed = () =>
  String(state.tabs.map((t) => t.id)) === String(arranged.tabs) &&
  sameHome(state.tabs.find((t) => t.id === arranged.id), arranged);
function keepOrder(id) {
  const now = listed(state, null),
    block = now.blocks.find((b) => b.includes(id)) || [],
    tab = state.tabs.find((t) => t.id === id);
  if (!arranged || (String(arranged.tabs) === String(flat(now)) && String(arranged.split) === String(block) && sameHome(tab, arranged)))
    return void (arranged = null);
  const mine = arranged;
  const home = mine.folder !== null ? { folder: mine.folder } : mine.saved ? "saved" :
    tabHome(tab) === "grid" ? "grid" : "regular";
  send({ arrange: [mine.tabs, id, mine.split, home] });
  clearTimeout(settling);
  settling = setTimeout(() => {
    if (arranged !== mine || drag) return;
    arranged = null;
    renderTabs();
  }, 700);
}
function endDrag(dropped, sorted) {
  if (!drag) return;
  const d = drag;
  drag = null;
  document.body.classList.remove("dragging");
  hold(false);
  if (d.moved) {
    if (sorted) keepOrder(d.id);
    else arranged = null;
    const cell = d.cell,
      all = tabGeometry(),
      own = cells.get(d.id) === cell && all.get(d.id),
      // Into a closed folder it goes by way of its head.
      g = own && (own.f === 0 ? all.get(arranged?.folder ?? state.tabs.find((t) => t.id === d.id).folder) : own),
      list = tabList.getBoundingClientRect(),
      back = g && { x: list.x + g.x, y: list.y + g.y },
      [vx, vy] = release(d);
    carry.s.to(1, "press");
    if (dropped || !back) {
      cell.o.to(1, "menu");
      carry.o.to(0, "menu");
    } else {
      // Back to its row, then hand over to it.
      const home = Promise.all([
        carry.x.to(back.x, "release", vx),
        carry.y.to(back.y, "release", vy),
      ]);
      home.then((done) => {
        // Another tab may be in the hand by now. This one is still back.
        if (drag?.cell !== cell) cell.o.to(1, "press");
        if (!done.every(Boolean)) return;
        carry.o.to(0, "press");
      });
    }
    for (const h of heads.values()) h.n.classList.remove("aimed");
    listKey = ""; // the list may have changed while it was held
    renderTabs();
  }
  if (d.target.hasPointerCapture(d.pointer)) d.target.releasePointerCapture(d.pointer);
  layout();
  requestAnimationFrame(updateWidth);
}
const cancelDrag = () => endDrag(false);
tabList.onpointerdown = (e) => {
  const target = e.target.closest("[data-tab]");
  if (!target || e.button !== 0 || drag || state.setup) return;
  target.setPointerCapture(e.pointerId);
  const id = Number(target.dataset.tab);
  drag = {
    target,
    id,
    cell: cells.get(id),
    pointer: e.pointerId,
    x: e.clientX,
    y: e.clientY,
    trail: [],
    moved: false,
  };
};
tabList.onpointermove = (e) => {
  if (!drag || drag.pointer !== e.pointerId) return;
  drag.trail.push({ t: e.timeStamp, x: e.clientX, y: e.clientY });
  while (e.timeStamp - drag.trail[0].t > 80) drag.trail.shift();
  if (!drag.moved) {
    if (Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < 6) return;
    pickUp();
  }
  carry.x.set(e.clientX - drag.grabX);
  carry.y.set(e.clientY - drag.grabY);
  const over = inViewport(e),
    crossed = over !== drag.over;
  drag.over = over;
  sortDrag();
  if (crossed) layout();
};
tabList.onpointerup = (e) => {
  if (!drag || drag.pointer !== e.pointerId) return;
  const { moved, id, target } = drag,
    drop = moved && inViewport(e);
  if (moved) {
    const suppress = (ev) => {
      ev.stopImmediatePropagation();
      ev.preventDefault();
    };
    target.addEventListener("click", suppress, { once: true, capture: true });
    setTimeout(() => target.removeEventListener("click", suppress, true), 0);
  }
  const fits = drop && previewing() !== null;
  if (fits) {
    const held = { id, x: carry.x.value, y: carry.y.value };
    landing = held; // keep the zone open until the pane arrives
    setTimeout(() => {
      if (landing !== held) return;
      landing = null;
      layout();
    }, 600);
  }
  endDrag(fits, moved && !drop);
  if (drop) send({ dropTab: id });
};
tabList.onlostpointercapture = tabList.onpointercancel = () => cancelDrag();
window.addEventListener("blur", cancelDrag);

if (floating) {
  $("field").prepend(glyph("search"));
  $("find").replaceChildren(glyph("close"));
  $("find").title = "Dismiss";
  $("find").setAttribute("aria-label", "Dismiss");
  $("find").onclick = () => finish();
  send("showPalette");
} else {
  addEventListener("resize", () => {
    if (state) {
      measureTabs();
      updateWidth();
    }
  });
  // The native icon follows the same live appearance as the <picture> sources.
  const scheme = matchMedia("(prefers-color-scheme: dark)");
  const syncIcon = () => send({ darkMode: scheme.matches });
  scheme.addEventListener("change", syncIcon);
  syncIcon();
  send({motion: reduced()});
  send("init");
  matchMedia("(prefers-reduced-motion: reduce)").addEventListener("change",()=>send({motion:reduced()}));
}
