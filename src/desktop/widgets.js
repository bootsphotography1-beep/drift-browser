// One layout per profile, one mount per visible New Tab (including split panes).
const widgets = (() => {
  const pages = new Set();
  const registry = new Map();

  function button(icon, name, run) {
    const b = el('<button type="button" class="widget-action"></button>');
    b.title = name;
    b.setAttribute("aria-label", name);
    b.append(glyph(icon));
    b.onclick = run;
    return b;
  }

  function save(key, position) {
    const layout = { ...prefs.widgets };
    if (position) layout[key] = position;
    else delete layout[key];
    choose("widgets", layout);
  }

  function placeCard(page, form, card, grip, key) {
    let drag, x, y, dx, dy;
    // Coordinates are local to the pane, unaffected by window or slide offsets.
    // Reserve a gap around the field and the lower right Customize control.
    const pad = 16;
    function move(left, top) {
      const w = card.offsetWidth, h = card.offsetHeight;
      dx = Math.max(0, page.clientWidth - w - 2 * pad);
      dy = Math.max(0, page.clientHeight - h - 2 * pad);
      x = clamp(left, 0, dx);
      y = clamp(top, 0, dy);
      const f = form.offsetTop, l = form.offsetLeft;
      const above = f - h - 2 * pad, below = f + form.offsetHeight;
      if (x < l + form.offsetWidth && x > l - w - 2 * pad && y > above && y < below) {
        const options = [[x, above], [x, below], [l - w - 2 * pad, y], [l + form.offsetWidth, y]]
          .filter(([a,b]) => a >= 0 && a <= dx && b >= 0 && b <= dy);
        const distance = ([a,b]) => Math.hypot(a - x, b - y);
        if (options.length) [x,y] = options.sort((a,b) => distance(a) - distance(b))[0];
      }
      if (x > dx - 126 && y > dy - 50) {
        if (dy - 50 >= below) y = dy - 50;
        else if (dx >= 126) x = dx - 126;
      }
      card.style.transform = at2(pad + x, pad + y);
    }
    function restore() {
      if (drag || !card.isConnected) return;
      const [u,v] = prefs.widgets[key];
      move((page.clientWidth - card.offsetWidth - 2 * pad) * u / 1000,
           (page.clientHeight - card.offsetHeight - 2 * pad) * v / 1000);
    }
    function commit() {
      save(key, [Math.round(x * 1000 / (dx || 1)), Math.round(y * 1000 / (dy || 1))]);
    }
    function end(cancel) {
      if (!drag) return;
      const { id } = drag;
      drag = null;
      if (grip.hasPointerCapture(id)) grip.releasePointerCapture(id);
      hold(false);
      card.classList.remove("moving");
      if (cancel) restore();
      else commit();
    }
    grip.onpointerdown = e => {
      if (e.button || !e.isPrimary) return;
      e.preventDefault();
      restore();
      grip.setPointerCapture(e.pointerId);
      drag = { id: e.pointerId, x: e.clientX - x, y: e.clientY - y };
      hold(true);
      card.classList.add("moving");
    };
    grip.onpointermove = e => {
      if (drag?.id === e.pointerId) move(e.clientX - drag.x, e.clientY - drag.y);
    };
    grip.onpointerup = e => { if (drag?.id === e.pointerId) end(false); };
    grip.onlostpointercapture = grip.onpointercancel = () => end(true);
    grip.onkeydown = e => {
      const step = e.shiftKey ? 80 : 16;
      const delta = { ArrowLeft: [-step,0], ArrowRight: [step,0], ArrowUp: [0,-step], ArrowDown: [0,step] }[e.key];
      if (!delta) return;
      e.preventDefault();
      const previous = y;
      move(x + delta[0], y + delta[1]);
      if (previous === y && delta[1]) {
        // An arrow can cross the search field in one step.
        move(x, delta[1] > 0 ? form.offsetTop + form.offsetHeight : form.offsetTop - card.offsetHeight - 2 * pad);
      }
      commit();
    };
    const escape = e => { if (drag && e.key === "Escape") end(true); };
    const cancel = () => end(true);
    window.addEventListener("keydown", escape, true);
    window.addEventListener("blur", cancel);
    const observer = new ResizeObserver(restore);
    for (const n of [page, form, card]) observer.observe(n);
    return {
      restore,
      stop() {
        observer.disconnect();
        window.removeEventListener("keydown", escape, true);
        window.removeEventListener("blur", cancel);
        card.remove();
        cancel();
      }
    };
  }

  function mount(page, form) {
    const trigger = button("settings", "Customize", () => toggle(true));
    trigger.className = "customize";
    trigger.append("Customize");
    ice(trigger, { lens: false });
    const picker = el('<section class="widget-picker" aria-label="Widgets" inert><div class="widget-head">Widgets</div><div class="widget-options"></div></section>');
    const head = picker.firstChild, list = picker.lastChild;
    const close = button("close", "Close widgets", () => toggle(false));
    head.append(close);
    ice(picker, { lens: false });
    page.append(trigger, picker);
    const cards = new Map(), choices = new Map();
    function toggle(open, focus = true) {
      picker.inert = !open;
      trigger.inert = open;
      trigger.setAttribute("aria-expanded", open);
      picker.classList.toggle("expanded", open);
      if (focus) (open ? close : trigger).focus({ preventScroll: true });
    }
    toggle(false, false);
    const outside = e => {
      if (!picker.inert && !picker.contains(e.target) && !trigger.contains(e.target)) toggle(false, false);
    };
    document.addEventListener("pointerdown", outside);
    page.addEventListener("keydown", e => {
      if (!picker.inert && e.key === "Escape") {
        e.stopPropagation();
        toggle(false);
      }
    });
    for (const [key, widget] of registry) {
      const choice = el('<div class="widget-option"><i class="widget-sign" aria-hidden="true"></i><b></b></div>');
      const action = button("plus", "Add widget", () => {
        toggle(false);
        save(key, prefs.widgets[key] ? null : widget.start);
      });
      const [sign, name] = choice.children;
      sign.style.setProperty("--sign", `var(--box-${widget.color})`);
      sign.append(glyph(widget.icon));
      name.textContent = widget.name;
      choice.append(action, widget.preview());
      choices.set(key, action);
      list.append(choice);
    }
    function sync() {
      form.querySelector("input").placeholder = ENGINES[prefs.search] + " or address";
      for (const [key, widget] of registry) {
        const existing = cards.get(key), pos = prefs.widgets[key];
        const action = choices.get(key);
        const name = pos ? "Remove" : "Add widget";
        if (action.title !== name || !action.textContent) {
          action.title = name;
          action.setAttribute("aria-label", name + " · " + widget.name);
          action.classList.toggle("quiet", !!pos);
          action.replaceChildren(glyph(pos ? "minus" : "plus"), name);
        }
        if (!pos) {
          existing?.stop();
          cards.delete(key);
          continue;
        }
        if (existing) {
          existing.restore();
          continue;
        }
        const card = el('<section class="home-widget"><div class="widget-head"><button class="widget-grip" type="button"></button></div><div class="widget-body"></div></section>');
        const header = card.firstChild, grip = header.firstChild;
        card.setAttribute("aria-label", widget.name);
        grip.textContent = widget.name;
        grip.title = "Drag or use arrow keys to move";
        grip.setAttribute("aria-label", "Move " + widget.name);
        ice(card);
        page.insertBefore(card, trigger);
        const placement = placeCard(page, form, card, grip, key);
        const stop = widget.mount(header, card.lastChild, button, placement.restore);
        cards.set(key, { restore: placement.restore, stop() { stop(); placement.stop(); } });
        placement.restore();
        card.animate({ "--on": [0, 1] }, { duration: 240, easing: floeCurve.CSS });
        for (const child of [header,card.lastChild]) child.animate({ opacity: [0,1] }, FADE);
      }
    }
    pages.add(sync);
    page.stop = () => {
      document.removeEventListener("pointerdown", outside);
      pages.delete(sync);
      for (const card of cards.values()) card.stop();
    };
  }
  return { registry, mount, sync() { for (const update of pages) update(); } };
})();
