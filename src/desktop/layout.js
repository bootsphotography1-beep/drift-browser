// One set of rectangles drives DOM pages, native clips and drop previews.
// While moving, reserve the larger backing size and commit once at rest.
let railMode = "hover",
  hovering = false,
  hoverTimer;
let currentFrame,
  targetFrame,
  lastLayout = "",
  backing = [];
const track = S(1, paintProgress, "ratio");
let origin,
  lastCount = 0;
// A slow native host only needs the newest pending frame.
let presenting = false,
  queued;
function present(boxes) {
  if (presenting) {
    queued = boxes;
    return;
  }
  presenting = true;
  send({ layout: boxes });
}
window.placed = () => {
  presenting = false;
  if (!queued) return;
  const latest = queued;
  queued = undefined;
  present(latest);
};
function paintProgress(t) {
  if (!origin) return;
  currentFrame = targetFrame.map((v, i) => mix(origin[i], v, t));
  paint(currentFrame, t === 1);
}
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
  const wide = !TOP() && expanded();
  document.body.classList.toggle("wide", wide);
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
window.previewWindow = () => {
  if (!drag) return;
  drag.detach = true;
  $("address").value = "New window";
  layout();
};
function previewZone(show) {
  document.body.classList.toggle("can-drop", show);
  layout();
}
function layout() {
  if (!state || floating) return;
  const wide = document.body.classList.contains("wide");
  const top = TOP() && beat > 1;
  const rail = beat === 0 || top ? 0 : wide ? Math.min(238, innerWidth * 0.47) : 54;
  const left = beat === 0 ? 0 : top ? 8 : docked() || prefs.sidebar_mode === "push" ? rail : 54;
  const bar = beat === 0 ? 0 : top ? 94 : 50;
  const w = innerWidth - left - (beat === 0 ? 0 : 8),
    h = innerHeight - bar - (beat === 0 ? 0 : 8);
  const over = document.body.classList.contains("can-drop") && !drag?.detach;
  const preview =
    over &&
    state.panes.length < 4 &&
    state.tabs.length > 1 &&
    (state.panes.length === 1 || !state.panes.includes(drag?.id));
  document.body.classList.toggle("full", over && state.panes.length === 4);
  const slots = state.slots.map((a) => a.slice());
  if (preview) {
    const idx = slots.length === 1 ? 0 : slots.length === 2 ? 1 : 0;
    slots[idx][slots.length === 1 ? 2 : 3] = 1;
  }
  const midX = (w * Number(vertical.getAttribute("aria-valuenow"))) / 100;
  const midY = (h * Number(horizontal.getAttribute("aria-valuenow"))) / 100;
  const target = [rail, left, bar, w, h];
  for (let i = 0; i < 4; i++) {
    const [l, t, r, b] = slots[i] || [0, 0, 2, 2];
    const x = l ? midX + 4 : 0,
      y = t ? midY + 4 : 0;
    target.push(x, y, (r === 1 ? midX - 4 : w) - x, (b === 1 ? midY - 4 : h) - y);
  }
  const count = state.panes.length;
  vertical.hidden = count < 2 || state.setup;
  horizontal.hidden = count < 3 || state.setup;
  horizontal.style.left = count === 3 ? "var(--x)" : "0";
  const zone = $("zone");
  zone.hidden = !preview;
  if (preview) zone.textContent = state.tabs.find((t) => t.id === drag.id)?.title;
  if (preview)
    Object.assign(zone.style, {
      left: count <= 2 ? midX + 4 + "px" : "0",
      top: count > 1 ? midY + 4 + "px" : "0",
      right: count === 3 ? w - midX + 4 + "px" : "0",
      bottom: "0",
    });
  if (targetFrame && target.every((v, i) => v === targetFrame[i])) {
    paint(currentFrame, track.value === 1);
    return;
  }
  const token =
    targetFrame?.[2] !== bar
      ? "shift"
      : targetFrame?.[0] !== rail
        ? wide
          ? "sidebarIn"
          : "sidebarOut"
        : "pane";
  targetFrame = target;
  origin = (currentFrame || target).slice();
  // Never reveal a newly inserted surface at the previous whole-page size.
  if (lastCount && count === lastCount + 1) {
    const k = 5 + lastCount * 4;
    origin.splice(k, 4, ...target.slice(k, k + 4));
    if (count === 2) origin[k] = w;
    else origin[k + 1] = h;
  }
  lastCount = count;
  backing = sections.map((_, i) => {
    const k = i * 4 + 7;
    return [Math.max(origin[k], target[k]), Math.max(origin[k + 1], target[k + 1])];
  });
  if (!currentFrame || panes.classList.contains("resizing") || reduced()) track.set(1);
  else {
    track.set(0);
    track.to(1, token);
  }
}
function paint(frame, settled) {
  const [rail, left, bar, w, h] = frame.map(Math.round);
  const cut = Math.max(0, rail - left);
  root.style.setProperty("--rail", rail + "px");

  const px = (r) => Math.round(r) + "px";
  const rect = (n, x, y, width, height) =>
    Object.assign(n.style, { left: px(x), top: px(y), width: px(width), height: px(height) });
  rect(panes, left, bar, w, h);
  panes.style.clipPath = "inset(0 0 0 " + cut + "px)";
  const boxes = sections.map((n, i) => {
    const k = 5 + 4 * i;
    const [x, y, cw, ch] = frame.slice(k, k + 4).map(Math.round);
    rect(n, x, y, cw, ch);
    const commit = settled && $("zone").hidden;
    const width = commit ? cw : Math.max(cw, Math.round(backing[i][0]));
    const height = commit ? ch : Math.max(ch, Math.round(backing[i][1]));
    return {
      x: left + x,
      y: bar + y,
      width,
      height,
      clip: [
        dialog.open ? cw : clamp(cut - x, 0, cw),
        0,
        width - clamp(w - x, 0, cw),
        height - clamp(h - y, 0, ch),
      ],
    };
  });
  const serialized = JSON.stringify(boxes);
  if (lastLayout !== serialized) {
    lastLayout = serialized;
    present(boxes);
  }
}

function ratio(grip, value) {
  const v = Math.max(25, Math.min(75, value));
  panes.style.setProperty(grip === vertical ? "--x" : "--y", v + "%");
  grip.setAttribute("aria-valuenow", Math.round(v));
  if (state) layout();
}
for (const grip of [vertical, horizontal]) {
  grip.onpointerdown = (e) => {
    if (e.button !== 0) return;
    grip.setPointerCapture(e.pointerId);
    panes.classList.add("resizing");
  };
  grip.onlostpointercapture = () => {
    panes.classList.remove("resizing");
    layout();
  };
  grip.onpointermove = (e) => {
    if (!grip.hasPointerCapture(e.pointerId)) return;
    const r = panes.getBoundingClientRect();
    ratio(
      grip,
      100 * (grip === vertical ? (e.clientX - r.left) / r.width : (e.clientY - r.top) / r.height),
    );
  };
  grip.ondblclick = () => ratio(grip, 50);
  grip.onkeydown = (e) => {
    const step = { ArrowLeft: -5, ArrowUp: -5, ArrowRight: 5, ArrowDown: 5 }[e.key];
    if (step) {
      e.preventDefault();
      ratio(grip, Number(grip.getAttribute("aria-valuenow")) + step);
    }
  };
}

function inViewport(e) {
  const r = panes.getBoundingClientRect();
  return (
    e.clientX >= (TOP() ? r.left : Math.max(r.left, sidebar.getBoundingClientRect().right)) &&
    e.clientX < r.right &&
    e.clientY >= r.top &&
    e.clientY < r.bottom
  );
}
function cancelDrag() {
  if (!drag) return;
  const current = drag;
  drag = null;
  current.target.classList.remove("moving");
  if (current.detach) $("address").value = locationText();
  renderTabs();
  document.body.classList.remove("dragging", "can-drop");
  if (current.target.hasPointerCapture(current.pointer))
    current.target.releasePointerCapture(current.pointer);
  previewZone(false);
  requestAnimationFrame(updateWidth);
}
$("tabs").onpointerdown = (e) => {
  const target = e.target.closest("[data-tab]");
  if (!target || e.button !== 0 || drag || state.setup) return;
  target.setPointerCapture(e.pointerId);
  drag = {
    target,
    pointer: e.pointerId,
    x: e.clientX,
    y: e.clientY,
    id: Number(target.dataset.tab),
    moved: false,
  };
};
$("tabs").onpointermove = (e) => {
  if (!drag || drag.pointer !== e.pointerId) return;
  if (!drag.moved && Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < 7) return;
  if (!drag.moved && state.mac) send("dragStart");
  drag.moved = true;
  drag.target.classList.add("moving");
  document.body.classList.add("dragging");
  previewZone(inViewport(e));
};
$("tabs").onpointerup = (e) => {
  if (!drag || drag.pointer !== e.pointerId) return;
  const { moved, id, target } = drag;
  const drop = moved && inViewport(e);
  if (moved) {
    const suppress = (ev) => {
      ev.stopImmediatePropagation();
      ev.preventDefault();
    };
    target.addEventListener("click", suppress, { once: true, capture: true });
    setTimeout(() => target.removeEventListener("click", suppress, true), 0);
  }
  cancelDrag();
  if (drop) send({ dropTab: id });
};
$("tabs").onlostpointercapture = $("tabs").onpointercancel = cancelDrag;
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
      updateWidth();
      layout();
    }
  });
  // The native icon follows the same live appearance as the <picture> sources.
  const scheme = matchMedia("(prefers-color-scheme: dark)");
  const syncIcon = () => send({ darkMode: scheme.matches });
  scheme.addEventListener("change", syncIcon);
  syncIcon();
  send("init");
}
