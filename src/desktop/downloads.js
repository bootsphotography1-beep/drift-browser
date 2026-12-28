/* Downloads. A ring around one button, and a slab of glass that grows out of it.
   The host owns the files and sends the whole list, and what is on screen is
   changed in place. With side tabs the slab stands on the button. With top tabs
   the page is right below, so it lives in the floating view. */
const downloads = (() => {
  const GAP = 6, // between the button and the slab
    TALLEST = 420,
    FAR = 40, // how long a name may be for a screen reader's label
    mac = navigator.platform.includes("Mac"),
    PLACE = mac ? "Show in Finder" : "Show in Explorer",
    // Finder counts in thousands, Explorer in 1024s.
    STEP = mac ? 1000 : 1024,
    opener = $("downloads"),
    n = el(
      `<div class="drop" id="files"><div class="slab"></div><div class="panel" role="dialog" aria-label="Downloads" tabindex="-1" inert><div class="files"><header><h2>Downloads</h2><button type="button">Clear completed</button></header><div class="list" role="list"></div><p>Files you download appear here.</p></div></div></div>`,
    ),
    [slab, panel] = n.children,
    files = panel.firstChild,
    [head, box, empty] = files.children,
    clear = head.lastChild,
    rows = new Map();
  let list = null,
    from = { x: 0, y: 0, w: 32, h: 32 },
    wide = 232;

  /* ---------- the button ---------- */
  const ring = el(
    `<svg class="ring" viewBox="0 0 32 32" aria-hidden="true"><circle cx="16" cy="16" r="13"/><circle class="arc" cx="16" cy="16" r="13" pathLength="100"/></svg>`,
  );
  opener.prepend(ring);
  function drawRing(finished) {
    const running = (list || []).filter((d) => d.state === "in_progress"),
      sized = running.filter((d) => d.total),
      sum = (key) => sized.reduce((all, d) => all + d[key], 0),
      part = sized.length ? clamp(sum("received") / sum("total")) : 0,
      says = running.length
        ? `Downloads, ${running.length} in progress` + (sized.length ? `, ${Math.floor(part * 100)}%` : "")
        : "Downloads";
    opener.classList.toggle("busy", !!running.length);
    opener.classList.toggle("blind", !!running.length && !sized.length);
    // It stays full while it fades away.
    if (sized.length) ring.style.setProperty("--part", (part * 100).toFixed(1));
    else if (finished) ring.style.setProperty("--part", 100);
    if (opener.title !== says) {
      opener.title = says;
      opener.setAttribute("aria-label", says);
    }
    if (!finished) return;
    if (!d.on) opener.classList.add("fresh");
    if (reduced()) return;
    ring.animate(
      { opacity: [1, 0], transform: ["scale(1)", "scale(1.28)"] },
      { duration: 600, easing: floeCurve.CSS, id: "pulse" },
    );
  }

  /* ---------- rows ---------- */
  function size(bytes, like = bytes) {
    let k = 0;
    while (k < 4 && like >= STEP ** (k + 1)) k++;
    const value = bytes / STEP ** k;
    return [k && value < 10 ? value.toFixed(1).replace(".0", "") : Math.round(value), ["bytes", "KB", "MB", "GB", "TB"][k]];
  }
  function detail(d) {
    if (d.gone) return "Moved or deleted";
    if (d.state === "failed") return "Didn’t finish";
    if (d.state === "canceled") return "Canceled";
    if (d.state === "in_progress" && d.total) return `${size(d.received, d.total)[0]} of ${size(d.total).join(" ")}`;
    return size(d.received).join(" ");
  }
  const running = (d) => d.state === "in_progress";
  function newRow(d) {
    // The end of a name says what it is, so only the start is cut short.
    const dot = d.name.lastIndexOf("."),
      cut = dot > 0 && d.name.length - dot <= 8 ? dot : d.name.length,
      row = el(
        `<div class="dl" role="listitem"><div class="what"><div class="name"><span></span><span></span></div><div class="much"></div></div><div class="acts"></div><div class="bar" role="progressbar" aria-valuemin="0" aria-valuemax="100"><i></i></div></div>`,
      ),
      [what, acts, bar] = row.children,
      [name, much] = what.children;
    row.dataset.id = d.id;
    name.title = d.name;
    name.firstChild.textContent = d.name.slice(0, cut);
    name.lastChild.textContent = d.name.slice(cut);
    bar.setAttribute("aria-label", d.name);
    return { n: row, much, acts, bar, key: "" };
  }
  function act(d, name, icon, label) {
    const b = button(label, () => send({ download: [name, d.id] }));
    b.type = "button";
    b.dataset.act = name;
    b.setAttribute("aria-label", `${label}: ${d.name.slice(0, FAR)}`);
    b.append(glyph(icon));
    return b;
  }
  function fill(row, d, quietly) {
    const key = d.state + d.gone;
    // Numbers count on in place. A new state crossfades with the old one.
    if (row.key && row.key !== key && !quietly) reword(row.much, detail(d));
    else row.much.textContent = detail(d);
    row.bar.classList.toggle("blind", !d.total);
    if (d.total) {
      const part = clamp(d.received / d.total);
      row.bar.firstChild.style.transform = `scaleX(${part.toFixed(4)})`;
      row.bar.setAttribute("aria-valuenow", Math.floor(part * 100));
    } else row.bar.removeAttribute("aria-valuenow");
    if (row.key === key) return;
    row.key = key;
    row.n.dataset.state = d.gone ? "gone" : d.state;
    const held = row.acts.contains(document.activeElement);
    row.acts.replaceChildren(
      ...(running(d)
        ? [act(d, "cancel", "close", "Cancel")]
        : d.state === "completed" && !d.gone
          ? [act(d, "open", "external-link", "Open"), act(d, "show", "folder", PLACE)]
          : []),
    );
    // The button that had the keyboard is gone. Its successor gets it.
    if (held) (row.acts.firstChild || panel).focus({ preventScroll: true });
    if (!quietly) for (const b of row.acts.children) b.animate({ opacity: [0, 1] }, FADE);
  }
  const glide = { duration: floeCurve.MS.row, easing: floeCurve.CSS };
  function render(quietly) {
    const seats = new Map([...rows].map(([id, row]) => [id, row.n.offsetTop])),
      kept = new Set(list.map((d) => d.id)),
      moves = !quietly && !reduced();
    for (const [id, row] of rows) {
      if (kept.has(id)) continue;
      rows.delete(id);
      if (quietly) {
        row.n.remove();
        continue;
      }
      row.n.style.top = seats.get(id) + "px";
      row.n.classList.add("going");
      leave(row.n);
    }
    // The newest is on top.
    let at = box.firstElementChild;
    for (const d of list) {
      while (at?.classList.contains("going")) at = at.nextElementSibling;
      let row = rows.get(d.id);
      const fresh = !row;
      if (fresh) rows.set(d.id, (row = newRow(d)));
      if (at === row.n) at = at.nextElementSibling;
      else box.insertBefore(row.n, at);
      fill(row, d, quietly || fresh);
      if (fresh && !quietly) row.n.animate({ opacity: [0, 1] }, reduced() ? FADE : glide);
    }
    if (moves)
      for (const [id, y] of seats) {
        const row = rows.get(id),
          by = row && y - row.n.offsetTop;
        if (by) row.n.animate({ transform: [`translateY(${by}px)`, "none"] }, glide);
      }
    const none = !list.length;
    if (none && empty.hidden && !quietly) empty.animate({ opacity: [0, 1] }, reduced() ? FADE : glide);
    empty.hidden = !none;
    clear.inert = !list.some((d) => !running(d));
  }

  /* ---------- the slab ---------- */
  const draw = batch(() => {
    const t = clamp(p.value),
      h = tall.value,
      shown = d.on || t > 0.004, // a hidden panel cannot keep the keyboard
      seen = clamp(t * 6),
      up = floating ? from.h + GAP : -h; // where its top edge comes to rest
    put(n, { visibility: shown ? "visible" : "hidden" });
    if (!floating) hush("files", shown ? t : 0);
    if (!shown) {
      if (floating && state?.menu?.downloads) underlay(0, 0, 0, 0, 0, 0);
      return;
    }
    const x = mix(from.x, 0, t),
      y = mix(from.y, up, t),
      w = mix(from.w, wide, t),
      high = mix(from.h, h, t),
      radius = mix(8, 15, t);
    put(slab, { transform: at2(x, y), width: w + "px", height: high + "px", borderRadius: radius.toFixed(1) + "px" });
    slab.style.setProperty("--on", seen.toFixed(3));
    if (floating) underlay(n.offsetLeft + x, y, w, high, radius, seen);
    const cut = [y - up, wide - x - w, up + h - y - high, x];
    put(panel, {
      transform: at2(0, up),
      height: h + "px",
      clipPath: `inset(${cut.map((c) => c.toFixed(2) + "px").join(" ")} round ${radius.toFixed(1)}px)`,
    });
    const words = clamp(t * 2.2 - 1.2);
    put(files, { opacity: words, transform: words < 1 ? `translateY(${((1 - words) * (floating ? -8 : 8)).toFixed(2)}px)` : "" });
  });
  const p = floeCurve.make(0, draw),
    tall = floeCurve.make(120, draw);
  function measure(jump) {
    wide = n.offsetWidth;
    const top = floating ? from.h + GAP : 0,
      free = floating ? innerHeight - top - 16 : n.offsetTop - 8;
    box.style.maxHeight = Math.max(52, Math.min(TALLEST, free) - head.offsetHeight - 14) + "px";
    const h = files.offsetHeight + 2;
    jump ? tall.set(h) : tall.to(h, floeCurve.MS.row);
  }
  const d = {
    n,
    on: false,
    done: Promise.resolve(true),
    get list() {
      return list;
    },
    open() {
      if (d.on || !list) return;
      containers.close();
      d.on = true;
      opener.classList.remove("fresh");
      opener.setAttribute("aria-expanded", true);
      if (floating) from = { x: state.menu.x - 6, y: 0, w: state.menu.width, h: 32 };
      else {
        updateWidth();
        const a = n.getBoundingClientRect(),
          b = opener.getBoundingClientRect();
        from = { x: b.x - a.x, y: b.y - a.y, w: b.width, h: b.height };
      }
      render(true);
      box.scrollTop = 0;
      measure(true);
      panel.inert = false;
      d.done = p.to(1, floeCurve.MS.peek);
      put(n, { visibility: "visible" });
      panel.focus({ preventScroll: true });
      send("downloadList"); // files may have been moved since
    },
    close(back) {
      if (!d.on) return;
      d.on = false;
      opener.setAttribute("aria-expanded", false);
      const held = n.contains(document.activeElement);
      if (back) opener.focus({ preventScroll: true });
      else if (held) document.activeElement.blur();
      panel.inert = true;
      d.done = p.to(0, floeCurve.MS.hide);
      if (floating) queueMicrotask(() => finish());
      else updateWidth();
    },
    reset() {
      d.on = false;
      panel.inert = true;
      opener.setAttribute("aria-expanded", false);
      p.set(0);
    },
  };

  window.receiveDownloads = (next) => {
    const was = new Map((list || []).map((x) => [x.id, x.state])),
      finished = !!list && next.some((x) => x.state === "completed" && was.get(x.id) !== "completed");
    list = next;
    drawRing(finished);
    if (!d.on) return;
    render();
    measure();
  };
  window.openDownloads = () => {
    if (floating || !state || state.setup) return;
    if (!TOP()) return d.open();
    opener.classList.remove("fresh");
    const r = opener.getBoundingClientRect();
    send({ downloadMenu: { x: Math.round(r.x), y: Math.round(r.y), width: Math.round(r.width) } });
  };
  opener.onclick = () => (d.on ? d.close() : openDownloads());
  clear.onclick = () => {
    panel.focus({ preventScroll: true }); // the button goes with them
    send("clearDownloads");
  };
  // First in line, wherever the keyboard is.
  document.addEventListener(
    "keydown",
    (e) => {
      if (!d.on || e.key !== "Escape") return;
      e.stopImmediatePropagation();
      e.preventDefault();
      d.close(true);
    },
    true,
  );
  document.addEventListener("pointerdown", (e) => {
    if (d.on && !panel.contains(e.target) && !opener.contains(e.target)) d.close();
  });
  ice(slab, { lens: false, touch: false });
  p.set(0);
  return d;
})();
sidebar.append(downloads.n);
