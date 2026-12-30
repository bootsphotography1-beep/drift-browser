// macOS only. Tells the host where the field is that somebody just used, so that
// floe can hang its own card under it. This runs in a script world of its own:
// the page shares the document with it, but none of its objects, functions or
// message handlers. Nothing is added to the page. The host treats the numbers as
// a hint and keeps the card inside the page whatever they say.
(() => {
  const FIELD =
    "input, textarea, select, button, a[href], summary, label, [role=button], [role=link], [contenteditable=''], [contenteditable=true]",
    BUTTON = "button, [role=button]";
  const port = webkit.messageHandlers.floeAnchor,
    // A form can have a field called "getBoundingClientRect". The prototypes cannot.
    box = Element.prototype.getBoundingClientRect,
    near = Element.prototype.closest,
    every = Element.prototype.querySelectorAll,
    root = Node.prototype.getRootNode,
    parent = Object.getOwnPropertyDescriptor(Node.prototype, "parentNode").get,
    focused = Object.getOwnPropertyDescriptor(Document.prototype, "activeElement").get;
  let last = null, // the field that was used last: itself, what it is in, and its place
    pressed = -Infinity, // and when, if by a press
    since = 0, // when the host last asked for a field
    held = null, // the one that the card hangs from
    lost = 0, // when that went away
    said = "",
    turn = 0;

  const shape = (n) => {
    const r = n && box.call(n);
    return r && r.width >= 1 && r.height >= 1 ? { x: r.x, y: r.y, w: r.width, h: r.height, left: scrollX, top: scrollY } : null;
  };
  // A component can keep its button in a tree of its own.
  function field(n) {
    for (; n instanceof Element; n = root.call(n).host) {
      const at = near.call(n, FIELD);
      if (at) return at;
    }
    return null;
  }
  function note(n) {
    const seen = shape(n);
    if (!seen) return null;
    const around = [],
      there = new WeakSet();
    let wide = null;
    for (let up = parent.call(n); up && around.length < 5; up = parent.call(up) ?? up.host) {
      if (up === document.body || up === document) break;
      around.push(new WeakRef(up));
      if (up instanceof Element) wide = up;
    }
    if (wide) for (const b of every.call(wide, BUTTON)) if (shape(b)) there.add(b);
    return { node: new WeakRef(n), around, there, seen };
  }
  const used = (e) => {
    if (!e.isTrusted || (e.type === "keydown" && e.key !== "Enter" && e.key !== " ")) return;
    const now = performance.now();
    if (e.type !== "focusin") pressed = now;
    // A page often moves the focus when its button is pressed. The button counts.
    else if (now - pressed < 1000) return;
    last = note(field(e.composedPath()[0]));
  };
  for (const type of ["pointerdown", "keydown", "focusin"]) addEventListener(type, used, { capture: true, passive: true });

  function pick() {
    const on = focused.call(document);
    // It is inside another document, which does not say where.
    if (on instanceof HTMLIFrameElement || on instanceof HTMLFrameElement) return null;
    if (shape(last?.node.deref())) return last;
    return note(field(on)) ?? (performance.now() - pressed < 10000 ? last : null);
  }
  // Many pages take the button away once it was pressed and show another one, to
  // try again. That is in the same part of the page and close by, and it could not
  // be seen before.
  function successor({ around, there, seen }) {
    const now = shifted(seen);
    for (const ref of around) {
      const up = ref.deref();
      if (!up?.isConnected || !(up instanceof Element)) continue;
      let best = null,
        far = 240;
      for (const n of every.call(up, BUTTON)) {
        if (there.has(n)) continue;
        const at = shape(n),
          by = at && Math.abs(at.y - now.y);
        if (at && by < far && at.x < now.x + now.w && now.x < at.x + at.w) [best, far] = [n, by];
      }
      if (best) return note(best);
    }
    return null;
  }
  // Where that is after the page has scrolled.
  const shifted = (at) => ({ ...at, x: at.x + at.left - scrollX, y: at.y + at.top - scrollY });

  function place() {
    if (!held) return null;
    const at = shape(held.node.deref());
    if (at) {
      lost = 0;
      return (held.seen = at);
    }
    lost ||= performance.now();
    const next = performance.now() - lost < 2000 && successor(held);
    if (next) {
      [held, lost] = [next, 0];
      return held.seen;
    }
    return shifted(held.seen);
  }
  function read() {
    const at = place();
    if (!at) return null;
    const v = visualViewport,
      by = v?.scale ?? 1,
      x = at.x - (v?.offsetLeft ?? 0),
      y = at.y - (v?.offsetTop ?? 0);
    return [x * by, y * by, at.w * by, at.h * by].map((n) => Math.round(n * 2) / 2);
  }
  // The press that puts the card away can be on the same button again, or on the
  // one that the page put there instead. That is a new request.
  function again() {
    const at = pressed > since && place();
    if (!at || !last) return false;
    const on = shifted(last.seen),
      x = on.x + on.w / 2 - at.x,
      y = on.y + on.h / 2 - at.y;
    return x >= 0 && y >= 0 && x <= at.w && y <= at.h;
  }

  function tell() {
    const now = read(),
      key = String(now);
    if (!now || key === said) return;
    said = key;
    port.postMessage(now);
  }
  function follow() {
    if (!held) return;
    tell();
    turn = requestAnimationFrame(follow);
  }
  addEventListener("scroll", tell, { capture: true, passive: true });
  addEventListener("resize", tell, { passive: true });

  globalThis.floeAnchor = {
    // Where the field is, and from now on where it goes.
    hold() {
      cancelAnimationFrame(turn);
      since = performance.now();
      lost = 0;
      held = pick();
      const now = read();
      said = String(now);
      if (held) turn = requestAnimationFrame(follow);
      return now;
    },
    drop() {
      cancelAnimationFrame(turn);
      if (!again()) pressed = -Infinity;
      held = null;
    },
    // Whether somebody pressed something in the page since the card was put away.
    again: () => performance.now() - pressed < 5000,
  };
})();
