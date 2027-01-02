/* The menus of the list and of the panes. Each grows out of the place it was
   asked for: the pointer over a tab, a folder or empty space, or the three dots
   of a pane. Beside the list it is drawn here. Over a page it is drawn by the
   floating view, from the same code. */
const TURNED = { left: "top", top: "left", right: "bottom", bottom: "right" };
const upright = (shape) => shape === "top" || shape === "bottom";
function menuFor(about) {
  const [kind, id] = typeof about === "string" ? [about] : Object.entries(about)[0],
    make = (tab) => [
      { say: "Create Folder", icon: "folder-plus", act: { addFolder: [false, tab] } },
      { say: "Pin Folder", icon: "pin", act: { addFolder: [true, tab] } },
    ];
  if (kind === "update") return update.picks();
  if (kind === "list") return [{ say: "New tab", icon: "plus", act: "new" }, ...make(null)];
  if (kind === "folder") {
    const f = state.folders.find((x) => x.id === id);
    if (!f) return [];
    return [
      { say: "Rename Folder", icon: "pencil", act: { nameFolder: id } },
      { say: f.pinned ? "Unpin Folder" : "Pin Folder", icon: "pin", act: { pinFolder: [id, !f.pinned] } },
      { say: "Create Folder", icon: "folder-plus", act: { addFolder: [false, null] } },
      { say: "Delete Folder", icon: "trash-2", act: { deleteFolder: id }, apart: true, note: f.pinned ? "Its tabs stay pinned" : "Its tabs stay in the list" },
    ];
  }
  const tab = state.tabs.find((t) => t.id === id);
  if (!tab) return [];
  const closes = !tab.pinned || savedRow(tab);
  if (kind === "pane") {
    const { panes, shape } = state,
      at = panes.indexOf(id),
      n = panes.length;
    if (at < 0 || n < 2) return [];
    const swapped = [...panes],
      other = (at + 1) % n;
    [swapped[at], swapped[other]] = [panes[other], id];
    return [
      { say: n === 2 ? "Swap panes" : "Swap with next pane", icon: "arrow-left-right", act: { tile: [swapped, shape] } },
      ...(n < 4
        ? [
            {
              say: upright(shape) ? "Switch to horizontal" : "Switch to vertical",
              icon: upright(shape) ? "columns-2" : "rows-2",
              act: { tile: [panes, TURNED[shape]] },
            },
          ]
        : []),
      // Of two panes this one stays on screen. Of more, it leaves the others.
      { say: "Unsplit", icon: "square", act: n === 2 ? "split" : { unsplit: id }, apart: true },
      ...(closes ? [{ say: "Close pane", icon: "x", act: { close: id } }] : []),
    ];
  }
  const inside = state.folders.find((f) => f.id === tab.folder);
  return [
    ...(!savedRow(tab) ? [{ say: tab.pinned ? "Unpin tab" : "Pin tab", icon: "pin", act: { pin: id } }] : []),
    ...(!tab.saved ? [{ say: "Move to Saved", icon: "pin", act: { shelve: [id, "saved"] } }] : []),
    ...(inside || tab.saved ? [{ say: "Move to regular tabs", icon: "folder-open", act: { shelve: [id, "regular"] } }] : []),
    paned(id)
      ? { say: "Take out of Split View", icon: "square", act: { unsplit: id } }
      : { say: "Open in Split View", icon: "columns-2", act: { dropTab: id } },
    ...make(id).map((x, i) => ({ ...x, apart: !i })),
    ...state.folders.filter((f) => f !== inside).map((f) => ({ say: `Move to “${f.name}”`, icon: "folder", act: { shelve: [id, { folder: f.id }] } })),
    ...(closes ? [{ say: "Close tab", icon: "x", act: { close: id }, apart: true,
      note: savedRow(tab) ? "Keep the row and unload the page" : undefined }] : []),
    ...(savedRow(tab) ? [{ say: tab.saved ? "Remove from Saved" : "Remove from pinned folder",
      icon: "trash-2", act: { removePin: id } }] : []),
  ];
}
const menus = (() => {
  const WIDE = 212,
    PAD = 6,
    n = el('<div class="drop pick"><div class="slab"></div><div class="panel"><div class="ls" role="menu" tabindex="-1"><i class="hl" aria-hidden="true"></i></div></div></div>'),
    [slab, panel] = n.children,
    ls = panel.firstChild,
    hl = S(0, (y) => put(ls.firstChild, { transform: `translateY(${y.toFixed(2)}px)` }));
  let items = [],
    rows = [],
    act = -1,
    tall = 0,
    from = { x: 0, y: 0, w: 1, h: 1 }, // where it grows from, inside the panel
    spot = { x: 0, y: 0 },
    back = null;
  const draw = batch(() => {
    const t = clamp(p.value);
    // One that opens has the keyboard already, and a hidden list would lose it.
    put(n, { visibility: d.on || t > 0.004 ? "visible" : "hidden" });
    if (t <= 0.004 && !d.on) {
      if (floating && state?.menu?.about) underlay(0, 0, 0, 0, 0, 0);
      return;
    }
    const cut = [mix(from.y, 0, t), mix(WIDE - from.x - from.w, 0, t), mix(tall - from.y - from.h, 0, t), mix(from.x, 0, t)],
      w = Math.max(0, WIDE - cut[1] - cut[3]),
      h = Math.max(0, tall - cut[0] - cut[2]),
      radius = mix(Math.min(from.w, from.h) / 2, 15, clamp(t * 1.6)),
      on = clamp(t * 5);
    put(slab, { transform: at2(cut[3], cut[0]), width: w + "px", height: h + "px", borderRadius: radius.toFixed(1) + "px" });
    slab.style.setProperty("--on", on.toFixed(3));
    if (floating) underlay(spot.x + cut[3], spot.y + cut[0], w, h, radius, on);
    put(panel, {
      height: tall + "px",
      opacity: on,
      clipPath: `inset(${cut.map((c) => Math.max(0, c).toFixed(2) + "px").join(" ")} round ${radius.toFixed(1)}px)`,
    });
    // The rows nearest to where it began come first.
    const up = from.y > tall / 2;
    // Each row starts a little later than the one before. A long menu shares the
    // same time between more of them, or its last rows would never get there.
    const lag = Math.min(0.07, 0.5 / Math.max(1, rows.length - 1));
    rows.forEach((r, i) => {
      const o = clamp(t * 2.4 - 0.9 - (up ? rows.length - 1 - i : i) * lag);
      put(r, { opacity: o, transform: o < 1 ? `translateY(${((1 - o) * (up ? 6 : -6)).toFixed(2)}px)` : "" });
    });
    put(ls.firstChild, { opacity: act < 0 ? 0 : clamp(t * 2 - 1) });
  });
  const p = floeCurve.make(0, draw);
  const d = {
    n,
    p,
    on: false,
    about: null,
    done: Promise.resolve(true),
    // `at` is the rectangle it grows from, and `room` what it has to fit into.
    open(about, at, room) {
      items = menuFor(about);
      if (!items.length) return false;
      if (d.on) d.on = false;
      else back = document.activeElement;
      d.on = true;
      d.about = about;
      ls.replaceChildren(
        ls.firstChild,
        ...items.map((x, i) => {
          const r = el(`<div class="o${x.apart ? " apart" : ""}" role="menuitem" id="pick-${i}"></div>`);
          r.append(glyph(x.icon), text("span", x.say));
          if (x.note) r.title = x.note;
          return r;
        }),
      );
      rows = [...ls.querySelectorAll(".o")];
      ls.setAttribute("aria-label", { pane: "Pane", tab: "Tab", folder: "Folder", update: "Update" }[typeof about === "string" ? about : Object.keys(about)[0]] || "Tabs");
      put(n, { width: WIDE + "px" });
      ls.style.maxHeight = Math.max(80, room.h - PAD * 2 - 2) + "px";
      tall = ls.offsetHeight + PAD * 2 + 2;
      const middle = typeof about !== "string" && "pane" in about;
      spot = {
        x: clamp(middle ? at.x + at.w / 2 - WIDE / 2 : at.x, room.x, Math.max(room.x, room.x + room.w - WIDE)),
        y: at.y + tall <= room.y + room.h ? at.y : Math.max(room.y, Math.min(at.y + at.h, room.y + room.h) - tall),
      };
      from = { x: clamp(at.x - spot.x, 0, WIDE - at.w), y: clamp(at.y - spot.y, 0, tall - at.h), w: at.w, h: at.h };
      put(n, { left: spot.x + "px", top: spot.y + "px" });
      act = -1;
      ls.removeAttribute("aria-activedescendant");
      p.set(0);
      if (!floating) updateWidth();
      put(n, { visibility: "visible" });
      ls.focus({ preventScroll: true });
      d.done = p.to(1, floeCurve.MS.row);
      draw();
      return true;
    },
    move(i, jump) {
      const first = act < 0;
      act = (i + rows.length) % rows.length;
      const r = rows[act];
      rows.forEach((x) => x.classList.toggle("chosen", x === r));
      ls.setAttribute("aria-activedescendant", r.id);
      jump || first ? hl.set(r.offsetTop) : hl.to(r.offsetTop, "press");
      r.scrollIntoView({ block: "nearest" });
      draw();
    },
    close() {
      if (!d.on) return;
      d.on = false;
      if (n.contains(document.activeElement)) {
        document.activeElement.blur();
        if (!floating && back?.isConnected && back !== document.body) back.focus({ preventScroll: true });
      }
      back = null;
      d.done = p.to(0, floeCurve.MS.quick);
      if (floating) queueMicrotask(() => finish()); // a pick in this turn goes first
      else {
        updateWidth();
        if (!TOP() && !sidebar.matches(":hover")) leaveSidebar();
      }
    },
    reset() {
      d.on = false;
      p.set(0);
    },
    take() {
      const x = items[act];
      if (!x) return;
      d.close();
      if (floating) finish(x.act);
      else send(x.act);
    },
  };
  const rowAt = (e) => rows.indexOf(e.target.closest(".o"));
  ls.addEventListener("pointermove", (e) => {
    const i = rowAt(e);
    if (i >= 0 && i !== act) d.move(i);
  });
  ls.addEventListener("pointerdown", (e) => e.preventDefault());
  ls.addEventListener("click", (e) => {
    const i = rowAt(e);
    if (i < 0) return;
    if (i !== act) d.move(i, true);
    d.take();
  });
  n.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    e.stopPropagation();
  });
  ls.addEventListener("keydown", (e) => {
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) d.move(act < 0 ? (step > 0 ? 0 : -1) : act + step);
    else if (e.key === "Home" || e.key === "End") d.move(e.key === "Home" ? 0 : -1);
    else if (e.key === "Enter" || e.key === " ") d.take();
    else if (e.key === "Escape" || e.key === "Tab") d.close();
    else if (e.key.length === 1) {
      const i = items.findIndex((x) => x.say.toLowerCase().startsWith(e.key.toLowerCase()));
      if (i >= 0) d.move(i);
    } else return;
    e.preventDefault();
    e.stopPropagation();
  });
  document.addEventListener("pointerdown", (e) => {
    if (d.on && !n.contains(e.target)) d.close();
  });
  ice(slab, { lens: false, touch: false });
  p.set(0);
  return d;
})();
(floating ? document.body : sidebar).append(menus.n);

// A menu over the pages goes to the floating view, which lies above them.
function openMenu(about, r) {
  if (state.setup) return;
  const pane = typeof about !== "string" && "pane" in about;
  if (!TOP() && !pane) {
    const side = sidebar.getBoundingClientRect();
    menus.open(about, { x: r.x - side.x, y: r.y - side.y, w: r.width, h: r.height }, { x: 8, y: 8, w: side.width - 16, h: side.height - 16 });
  } else {
    send({
      containerMenu: { x: Math.round(r.x), y: Math.round(r.y), width: Math.round(r.width), height: Math.round(r.height), about },
    });
  }
}
sidebar.addEventListener("keydown", (e) => {
  const row = e.target.closest(".tab");
  if (!row || !(e.key === "ContextMenu" || (e.shiftKey && e.key === "F10"))) return;
  e.preventDefault();
  openMenu({ tab: Number(row.querySelector("[data-tab]").dataset.tab) }, row.getBoundingClientRect());
});
sidebar.addEventListener("contextmenu", (e) => {
  if (e.target.closest("input,#bar,#controls,#foot,#dock,.drop,.update-card")) return;
  e.preventDefault();
  if (drag?.moved || state.setup) return;
  const go = e.target.closest("#update button");
  if (go) {
    const r = go.getBoundingClientRect(),
      keyed = e.clientX === 0 && e.clientY === 0;
    return openMenu("update", { x: (keyed ? r.x + 24 : e.clientX) - 12, y: (keyed ? r.y + 18 : e.clientY) - 12, width: 24, height: 24 });
  }
  const node = e.target.closest("[data-tab],[data-folder],.tab,.folder"),
    row = node?.closest(".tab,.folder"),
    tab = row?.querySelector("[data-tab]")?.dataset.tab,
    folder = row?.querySelector("[data-folder]")?.dataset.folder,
    box = row?.getBoundingClientRect(),
    // The menu key opens it on the row that has the keyboard.
    keyed = e.clientX === 0 && e.clientY === 0 && box,
    x = keyed ? box.x + 24 : e.clientX,
    y = keyed ? box.y + 18 : e.clientY;
  openMenu(tab ? { tab: Number(tab) } : folder ? { folder: Number(folder) } : "list", { x: x - 12, y: y - 12, width: 24, height: 24 });
});
