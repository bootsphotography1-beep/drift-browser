/* Window geometry. A few springs hold the whole picture: how far the sidebar is
   open, how much room the pages make for it, side or top tabs, and the four
   edges of every pane. Each frame is computed from their current values, so any
   change can be turned around without a jump.

   Web pages are native views. A page keeps the larger of its old and new sizes
   while anything moves, is clipped to what may be seen, and takes its final size
   once, when everything has landed. */
const RAIL = 54,
  HEAD = 50,
  STRIP = 44,
  EDGE = 8,
  UNIT = 1000; // one pane slot, so a spring rests within a fraction of a pixel
const wideRail = () => Math.min(238, innerWidth * 0.47);
const drawLater = batch(drawNow);
const drawer = S(0, drawLater, "ratio"),
  room = S(0, drawLater, "ratio"),
  tabsUp = S(0, drawLater, "ratio"),
  present = S(1, drawLater, "ratio"),
  away = S(0, drawLater, "ratio"),
  splitX = S(500, drawLater),
  splitY = S(500, drawLater);
let railMode = "hover",
  hovering = false,
  hoverTimer,
  started = false,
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
const docked = () => beat >= 2 && beat <= 4 && innerWidth >= 640;
function expanded() {
  return (
    docked() ||
    demonstrating ||
    containers.on ||
    ((beat === 5 || beat === 6) &&
      (railMode === "wide" ||
        (railMode === "hover" && hovering) ||
        sidebar.matches(":focus-within:has(:focus-visible)")))
  );
}
function updateWidth() {
  if (!state || floating) return;
  document.body.classList.toggle("wide", !TOP() && expanded());
  layout();
}
window.cycleSidebar = () => {
  if (TOP()) return;
  railMode = { hover: "wide", wide: "rail", rail: "hover" }[railMode];
  updateWidth();
};
sidebar.onpointerenter = () => {
  clearTimeout(hoverTimer);
  hoverTimer = setTimeout(() => {
    hovering = true;
    updateWidth();
  }, 80);
};
sidebar.onpointerleave = () => {
  clearTimeout(hoverTimer);
  hoverTimer = setTimeout(() => {
    hovering = false;
    if (!drag) updateWidth();
  }, 220);
};
sidebar.onfocusin = updateWidth;
sidebar.onfocusout = () => requestAnimationFrame(updateWidth);
window.addEventListener("blur", () => {
  if (!floating) {
    containers.close();
    hovering = false;
    updateWidth();
  }
});

/* ---------- panes ---------- */
// Edges are left, top, right, bottom in slot units. 0 to 2 is the page area.
let views = [];
const edges = (at) => at.map((v) => S(v * UNIT, drawLater));
const goals = (v) => v.e.map((s) => s.target / UNIT);
const values = (v) => v.e.map((s) => s.value / UNIT);
// Which way a pane comes from, and goes back to.
function outside([l, t, r, b], count) {
  if (count === 2) return l ? [l + 1, t, r + 1, b] : [l - 1, t, r - 1, b];
  if (b - t === 2) return [l - 1, t, r - 1, b];
  return t ? [l, t + 1, r, b + 1] : [l, t - 1, r, b - 1];
}
function newView(id, at) {
  const n = el('<div class="pane"></div>');
  n.dataset.pane = id;
  n.addEventListener("pointerdown", () => {
    if (state.active !== id && !state.setup) send({ select: id });
  });
  vertical.before(n);
  return { id, n, e: edges(at), W: 0, H: 0 };
}
function dropView(v) {
  v.page?.stop?.();
  v.n.remove();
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
  v.page = null;
  if (old) {
    old.stop?.();
    leave(old);
  }
  if (kind === "start") v.page = startPage(v.id);
  if (kind === "settings") {
    stay(settings);
    v.page = settings;
    settings.stop = sign2.stop;
    sign2.play(2, 900);
  }
  if (!v.page) return;
  v.n.append(v.page);
  if (!quietly) enter(v.page.querySelector(".beat,.in"), 8, "pane");
}
// Match the panes to the state. Every tab keeps its own pane, so a split,
// a close or a reorder moves the pages that stay.
function syncViews(prev) {
  if (state.setup) return;
  const ids = state.panes,
    slots = state.slots,
    here = views.filter((v) => !v.leaving),
    same = prev && prev.current === state.current,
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
      v = newView(id, arriving ? slots[i] : outside(slots[i], ids.length));
      if (!arriving) dropFrom(v, slots[i], ids.length);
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
        here.length,
      );
      v.e.forEach((s, k) => s.to(to[k] * UNIT, "pane"));
    }
  }
  const last = views.filter((v) => v.leaving && !v.stale && !next.includes(v));
  views = [...next, ...last];
  next.forEach((v, i) => {
    fillView(v, arriving);
    // Changing containers swaps the pages in place.
    if (!same) v.e.forEach((s, k) => s.set(slots[i][k] * UNIT));
    v.n.classList.toggle("focused", v.id === state.active && ids.length > 1);
  });
  if (landing && ids.includes(landing.id)) landing = null;
}
// A dropped tab becomes its pane where the pointer let go, at the same speed.
function dropFrom(v, slot, count) {
  if (landing?.id !== v.id) return;
  const down = count > 2,
    mid = (down ? main.h * splitY.value : main.w * splitX.value) / UNIT,
    size = down ? main.h : main.w,
    at = (down ? landing.y - main.y : landing.x - main.x) - mid,
    start = clamp(1 + at / (size - mid), 1.02, 2),
    speed = (UNIT * (down ? landing.vy : landing.vx)) / (size - mid),
    k = down ? 1 : 0;
  v.e[k].set(start * UNIT);
  v.e[k + 2].set((start + 1) * UNIT);
  v.drop = [0, 0, 0, 0];
  v.drop[k] = v.drop[k + 2] = clamp(speed, -9000, 9000);
  v.dropping = true;
}

/* ---------- targets ---------- */
function aim(spring, to, token, speed) {
  if (spring.target === to) return;
  started ? spring.to(to, token, speed) : spring.set(to);
}
let drag = null,
  landing = null; // a tab let go over the drop zone, until its pane exists
const zone = $("zone"),
  zoned = S(0, drawLater, "ratio");
panes.prepend(zone); // under every pane, so an arriving page covers it
let zoneSlot;
function previewing() {
  const id = landing?.id ?? (drag?.over && !drag.detach ? drag.id : null);
  if (id === null || state.setup) return null;
  const count = state.panes.length;
  return count < 4 && state.tabs.length > 1 && (count === 1 || !state.panes.includes(id)) ? id : null;
}
function layout() {
  if (!state || floating) return;
  const wide = document.body.classList.contains("wide"),
    top = TOP(),
    token = wide ? "sidebarIn" : "sidebarOut";
  if (!top && tabsUp.value === 1) {
    drawer.set(wide ? 1 : 0);
    room.set(wide && (docked() || prefs.sidebar_mode === "push") ? 1 : 0);
  }
  aim(tabsUp, top ? 1 : 0, "shift");
  if (!top) {
    aim(drawer, wide ? 1 : 0, token);
    aim(room, wide && (docked() || prefs.sidebar_mode === "push") ? 1 : 0, token);
  } else if (!started || tabsUp.value === 1) {
    drawer.set(0);
    room.set(0);
  }
  const slots = state.slots.map((a) => a.slice()),
    guest = previewing(),
    count = slots.length;
  if (guest !== null) {
    // Show the exact place the page will take.
    const covered = count === 2 ? 1 : 0;
    slots[covered][count === 1 ? 2 : 3] = 1;
    zoneSlot = count === 1 ? [1, 0, 2, 2] : count === 2 ? [1, 1, 2, 2] : [0, 1, 1, 2];
    const title = state.tabs.find((t) => t.id === guest)?.title;
    if (zone.textContent !== title) zone.textContent = title;
  }
  aim(zoned, guest !== null || views.some((v) => v.dropping) ? 1 : 0, "menu");
  document.body.classList.toggle("full", !!drag?.over && !drag.detach && count === 4);
  if (!state.setup)
    views.forEach((v, i) => {
      if (v.leaving || !slots[i]) return;
      slots[i].forEach((x, k) => aim(v.e[k], x * UNIT, v.drop ? "drop" : "pane", v.drop?.[k]));
      v.drop = null;
    });
  vertical.hidden = count < 2 || state.setup;
  horizontal.hidden = count < 3 || state.setup;
  started = true;
  drawNow();
}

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
function area(open, up, wide) {
  const x = mix(RAIL, EDGE, up) + (wide - RAIL) * open * (1 - up),
    y = HEAD + STRIP * up;
  return { x, y, w: innerWidth - x - EDGE, h: innerHeight - y - EDGE };
}
const veils = [$("veil-side"), $("veil-bar")],
  sideMat = $("mat-side"),
  sideSeam = sideMat.firstElementChild,
  topMat = $("mat-top");
const mark = $("mark"),
  vec = $("vec");
let artBox;
function drawNow() {
  if (!state || floating || !started) return;
  const p = drawer.value,
    t = tabsUp.value,
    a = present.value,
    wide = wideRail(),
    side = mix(RAIL, wide, p) * (1 - t);
  main = area(room.value, t, wide);

  // Side tabs leave in the first third, top tabs arrive in the last half.
  const up = t >= 0.45;
  if (up !== document.body.classList.contains("top")) {
    document.body.classList.toggle("top", up);
    for (const c of cells.values()) for (const k of ["x", "y", "w"]) c[k].set(0);
    for (const s of [lit.x, lit.y, lit.w, rule.x, rule.y, newShift]) s.set(0);
    put(sidebar, { width: up ? "" : wide + "px" }); // measured next, so it comes first
    measureTabs();
  }
  if (t === 1 && drawer.value) {
    drawer.set(0);
    room.set(0);
  }
  drawTabs(p, wide, side);
  const shown = up ? clamp((t - 0.55) / 0.45) : 1 - clamp(t / 0.35);
  put(sidebar, {
    width: up ? "" : wide + "px",
    opacity: shown,
    transform: up
      ? shown < 1 ? at2(0, -16 * (1 - shown)) : ""
      : t ? at2(-20 * (1 - shown), STRIP * t) : "",
    clipPath: up || side === wide ? "" : `inset(0 ${(wide - side).toFixed(2)}px 0 0)`,
  });

  // The material shows wherever the canvas is cut away.
  const cutSide = `inset(0 ${(wide - side).toFixed(2)}px 0 0)`;
  put(sideMat, { width: wide + "px", top: main.y + "px", clipPath: cutSide });
  put(sideSeam, { transform: at2(side - 1, 0) });
  put(topMat, { transform: at2(0, -STRIP * (1 - t)), visibility: t ? "visible" : "hidden" });
  put($("surface"), { clipPath: `inset(${(STRIP * t).toFixed(2)}px 0 0 ${side.toFixed(2)}px)` });
  put(topBar, {
    transform: t ? at2(0, STRIP * t) : "",
    paddingLeft: t ? `calc(var(--inset) * ${(1 - t).toFixed(4)} + ${(10 * t).toFixed(2)}px)` : "",
    paddingRight: t ? `calc(var(--controls) * ${(1 - t).toFixed(4)} + ${(10 * t).toFixed(2)}px)` : "",
  });
  for (const v of veils) put(v, { opacity: 1 - a, visibility: a < 1 ? "visible" : "hidden" });
  put(veils[0], { top: main.y + "px", width: side + "px" });
  put(veils[1], { height: main.y + "px" });
  drawMark(a, t);
  drawPages(side, wide);
  film.place(side);
}
// The welcome artwork and the small logo are one mark in two places.
function drawMark(a, t) {
  put($("logo-slot"), { transform: t ? at2(0, -3 * t) : "" });
  put(vec, { opacity: clamp((a - 0.6) / 0.4) });
  put(mark, { visibility: a < 1 ? "visible" : "hidden" });
  if (a === 1) return;
  if (!beats[0].hidden) {
    const r = art.getBoundingClientRect();
    if (r.width) artBox = { x: r.x - (reduced() ? 0 : beatAt(0) * 88), y: r.y, w: r.width };
  }
  if (!artBox) return;
  const slot = vec.getBoundingClientRect(),
    b = brush.value;
  put(mark, {
    transform: `${at2(mix(artBox.x, slot.x, a), mix(artBox.y, slot.y, a))} scale(${mix(artBox.w / 536, slot.width / 536, a).toFixed(4)})`,
    opacity: 1 - clamp((a - 0.7) / 0.3),
    maskImage: b < 1 ? "linear-gradient(90deg,#000 45%,transparent 55%)" : "",
    maskSize: b < 1 ? "220% 100%" : "",
    maskPosition: b < 1 ? `${((1 - b) * 100).toFixed(2)}% 0` : "",
  });
}
const gripping = () => panes.classList.contains("resizing");
function drawPages(side, wide) {
  const slide = state.setup || inPlay.size > 1 ? beatAt(6) : 0,
    passing = inPlay.has(6) && slide !== 0;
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
  const moving = views.flatMap((v) => v.e),
    held =
      zoned.target === 1 ||
      !still(drawer, room, tabsUp, away, splitX, splitY, ...moving) ||
      passing;
  const goal = area(TOP() ? 0 : room.target, tabsUp.target, wide),
    dpr = devicePixelRatio || 1,
    snap = held ? (x) => Math.round(x * dpr) / dpr : Math.round,
    right = main.x + main.w,
    bottom = main.y + main.h;
  // Place a box and cut it to the page area and to the sidebar's edge.
  const box = (v, r, size) => {
    const live = gripping() && !v.leaving;
    v.W = live ? r.w : held ? Math.max(v.W, size.w) : size.w;
    v.H = live ? r.h : held ? Math.max(v.H, size.h) : size.h;
    const x = main.x + r.x,
      y = main.y + r.y,
      l = Math.max(x, main.x, side),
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
        ? `inset(${cut.map((c) => c.toFixed(2) + "px").join(" ")} round ${b.l > b.x + 0.6 ? "0 11px 11px 0" : "11px"})`
        : "",
    });
    // A centered page stays centered in what can be seen of it.
    return { x: (r.w - v.W) / 2, y: (r.h - v.H) / 2 };
  };
  const boxes = [];
  for (const v of views) {
    const r = rectOf(values(v), main, splitX.value / UNIT, splitY.value / UNIT),
      size = v.leaving
        ? { w: v.W, h: v.H }
        : rectOf(goals(v), goal, splitX.target / UNIT, splitY.target / UNIT),
      web = v.kind === "web",
      b = box(v, r, size),
      mid = dress(v.n, v, r, b);
    if (v.page) {
      const d = passing ? slide : 0,
        shift = v.kind === "start" ? mid : { x: Math.max(28, r.w / 2 - 350) - Math.max(28, v.W / 2 - 350), y: 0 },
        body = v.page.querySelector(".col,.in");
      put(body, {
        transform: d || Math.abs(shift.x) > 0.3 || Math.abs(shift.y) > 0.3 ? at2(shift.x + d * 88, shift.y) : "",
        opacity: d ? seen(d) : "",
      });
      const sign = v.page.querySelector(".sign");
      if (sign) put(sign, { transform: mid.x || mid.y ? at2(mid.x, 2 * mid.y) : "", opacity: d ? seen(d) : "" });
    }
    if (web) {
      // A native page cannot fade. It slides past the setup and dialogs.
      const dx = passing ? clamp(slide) * main.w : 0,
        dy = away.value * main.h,
        x = Math.round(b.x + dx),
        y = Math.round(b.y + dy),
        W = Math.round(v.W),
        H = Math.round(v.H),
        l = clamp(Math.round(b.l) - x, 0, W),
        u = clamp(Math.round(b.u) - y, 0, H),
        e = clamp(Math.round(Math.min(b.e + dx, right)) - x, l, W),
        d = clamp(Math.round(Math.min(b.d + dy, bottom)) - y, u, H);
      boxes.push({ id: v.id, x, y, width: W, height: H, clip: [l, u, W - e, H - d] });
    }
  }
  const serialized = JSON.stringify(boxes);
  if (lastLayout !== serialized) {
    lastLayout = serialized;
    place(boxes);
  }
  if (!stage.hidden) {
    const r = { x: 0, y: 0, w: main.w, h: main.h },
      mid = dress(stage, stageBox, r, box(stageBox, r, goal));
    put(part(".col"), { transform: mid.x || mid.y ? at2(mid.x, mid.y) : "" });
    put(part(".anch"), { transform: mid.x || mid.y ? at2(mid.x, 2 * mid.y) : "" });
    // The first page is centered in the window, not in the page area.
    if (inPlay.has(0))
      put(beats[0], {
        translate: at3(innerWidth / 2 - main.x - main.w / 2, innerHeight / 2 - main.y - main.h / 2),
      });
  }
  drawZone();
  put(vertical, {
    transform: at2(main.x + (main.w * splitX.value) / UNIT - 4, main.y),
    height: main.h + "px",
  });
  const from = state.panes.length === 3 ? (main.w * splitX.value) / UNIT : 0;
  put(horizontal, {
    transform: at2(main.x + from, main.y + (main.h * splitY.value) / UNIT - 4),
    width: main.w - from + "px",
  });
}
const stageBox = { W: 0, H: 0 };
const at3 = (x, y) => `${x.toFixed(2)}px ${y.toFixed(2)}px`;
// The zone rides the edge that uncovers it and stays until the page covers it.
function drawZone() {
  const o = zoned.value;
  put(zone, { opacity: o, visibility: o > 0.002 ? "visible" : "hidden" });
  if (!o || !zoneSlot) return;
  const full = rectOf(zoneSlot, main, splitX.value / UNIT, splitY.value / UNIT),
    sideways = zoneSlot[3] - zoneSlot[1] === 2,
    host = views[zoneSlot[0] && !sideways ? 1 : 0];
  let gap = 0;
  if (host && !host.leaving) {
    const r = rectOf(values(host), main, splitX.value / UNIT, splitY.value / UNIT);
    gap = sideways ? r.x + r.w + 8 - full.x : r.y + r.h + 8 - full.y;
  }
  gap = Math.max(0, gap);
  put(zone, {
    width: full.w + "px",
    height: full.h + "px",
    transform: at2(main.x + full.x + (sideways ? gap : 0), main.y + full.y + (sideways ? 0 : gap)),
    clipPath: gap > 0.5 ? `inset(0 ${sideways ? gap : 0}px ${sideways ? 0 : gap}px 0 round 11px)` : "",
  });
}

/* ---------- dividers ---------- */
const axis = (grip) => (grip === vertical ? splitX : splitY);
function ratio(grip, value, token) {
  const v = clamp(value, 25, 75);
  grip.setAttribute("aria-valuenow", Math.round(v));
  if (token) axis(grip).to(v * 10, token);
  else axis(grip).set(v * 10);
}
for (const grip of [vertical, horizontal]) {
  grip.onpointerdown = (e) => {
    if (e.button !== 0) return;
    grip.setPointerCapture(e.pointerId);
    panes.classList.add("resizing");
  };
  // 1:1 while held, soft past the limits, then back to the nearest one.
  grip.onlostpointercapture = () => {
    panes.classList.remove("resizing");
    ratio(grip, axis(grip).value / 10, "snap");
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
  grip.ondblclick = () => ratio(grip, 50, "snap");
  grip.onkeydown = (e) => {
    const step = { ArrowLeft: -5, ArrowUp: -5, ArrowRight: 5, ArrowDown: 5 }[e.key];
    if (step) {
      e.preventDefault();
      ratio(grip, Number(grip.getAttribute("aria-valuenow")) + step, "snap");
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
window.previewWindow = () => {
  if (!drag) return;
  drag.detach = true;
  $("address").value = ghost.lastChild.textContent = "New window";
  layout();
};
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
  Object.assign(drag, { moved: true, grabX: drag.x - r.x, grabY: drag.y - r.y });
  carry.s.set(1);
  carry.s.to(reduced() ? 1 : 1.03, "press");
  carry.o.to(1, "press");
  cell.o.to(0.44, "menu");
  document.body.classList.add("dragging");
  if (state.mac) send("dragStart");
}
function endDrag(dropped) {
  if (!drag) return;
  const d = drag;
  drag = null;
  document.body.classList.remove("dragging");
  if (d.detach) $("address").value = locationText();
  if (d.moved) {
    const cell = d.cell,
      back = cells.get(d.id) === cell && cell.n.getBoundingClientRect(),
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
        if (!done.every(Boolean)) return;
        cell.o.to(1, "press");
        carry.o.to(0, "press");
      });
    }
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
  const over = inViewport(e);
  if (over === drag.over) return;
  drag.over = over;
  layout();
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
    const [vx, vy] = release(drag),
      held = { id, vx, vy, x: carry.x.value, y: carry.y.value };
    landing = held; // keep the zone open until the pane arrives
    setTimeout(() => {
      if (landing !== held) return;
      landing = null;
      layout();
    }, 600);
  }
  const detach = drag.detach;
  endDrag(fits || (drop && detach));
  if (drop) send({ dropTab: id });
};
tabList.onlostpointercapture = tabList.onpointercancel = cancelDrag;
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
  part(".col").addEventListener("scroll", drawLater, { passive: true });
  // The native icon follows the same live appearance as the <picture> sources.
  const scheme = matchMedia("(prefers-color-scheme: dark)");
  const syncIcon = () => send({ darkMode: scheme.matches });
  scheme.addEventListener("change", syncIcon);
  syncIcon();
  send("init");
}
