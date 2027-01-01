/* The menu belongs to one field. Only the host can hand it the keyboard. Its glass
   is on a spring, like that of the prompt, and its words are not. */
(() => {
  const { act, press, steady, part, mark, status, verifier, symbol: checks, cardName, ends, MARGIN } = vaultUI;
  const TIP = 28; // it grows out of the start of its field
  const ease = { duration: 180, easing: floeCurve.CSS };
  let menu;

  function open(d) {
    const root = el('<section class="vault vault-menu" role="dialog" aria-label="Autofill"></section>'),
      slab = part("slab"), pane = vaultUI.glass(.5, d.up), clip = part("clip"), card = d.for === "card", site = vaultUI.host(d.site),
      what = card ? "cards" : "logins", token = d.token;
    root.classList.toggle("above", d.up);
    slab.append(pane.node, clip);
    root.append(slab);
    let body, phase, keys, chosen, input, list, sheet, options = [], current, confirm, closing;
    let room = 0, pointer, rows, query, warned, late;

    // The words keep their size and place, but are never seen outside of the glass.
    function draw() {
      if (!root.isConnected) return;
      const h = tall.value, at = grow.value, size = mix(.9, 1, at), seen = clamp(at * 1.8), w = slab.offsetWidth;
      const cut = Math.max(0, 1 - size), px = n => (n * cut).toFixed(2) + "px";
      put(slab, { height: h.toFixed(1) + "px" });
      put(pane.node, { opacity: seen, transform: at === 1 ? "none" : `scale(${size.toFixed(4)})` });
      put(clip, { clipPath: cut ? `inset(${px(d.up ? h : 0)} ${px(w - TIP)} ${px(d.up ? 0 : h)} ${px(TIP)} round 18px)` : "none" });
      if (state?.mac) underlay(MARGIN + TIP * (1 - size), d.up ? innerHeight - MARGIN - h * size : MARGIN, w * size, h * size, 18 * size, seen);
    }
    const tall = S(0, draw), grow = S(0, draw, "ratio"),
      ink = S(0, v => put(clip, { opacity: clamp(v), transform: v === 1 ? "none" : `translateY(${((v - 1) * 4).toFixed(2)}px)` }), "ratio");
    function fit() {
      if (closing || !root.isConnected) return;
      const h = body.offsetHeight;
      if (h === tall.target) return;
      const report = () => act({ height: [token, room = h + 16] });
      if (h + 16 > room) report();
      // The glass is there at its full size from the first frame.
      if (!tall.target) { tall.set(h); return report(); }
      tall.to(h, "stretch").then(done => {
        if (done && root.isConnected && !closing && h === tall.target && room !== h + 16) report();
      });
    }
    const resize = new ResizeObserver(() => { fit(); draw(); pane.light(slab.offsetWidth, TIP); });
    function clearCode() {
      if (!input) return;
      input.value = "";
      input.oninput();
    }
    function hide() { if (document.hidden) clearCode(); }
    // The host may replace the whole floating view without a closing animation.
    function dispose() {
      removed.disconnect();
      resize.disconnect();
      clearCode();
      clip.replaceChildren();
      pane.drop();
      d.rows = [];
      d.filter = "";
      d.site = "";
      document.removeEventListener("visibilitychange", hide);
      window.removeEventListener("blur", clearCode);
      window.removeEventListener("keydown", key, true);
      if (menu?.root === root) menu = null;
    }
    const removed = new MutationObserver(() => { if (!root.isConnected) dispose(); });

    const title = row => card ? cardName(row) : row.user || "No username";
    const detail = row => card ? ends(row) : row.name || site;
    const words = (name, line) => part("entry-words", text("bdi", name), line);
    const symbol = row => row ? mark(d.site, card) : part("site", glyph("lock"));
    function notice(message, tone) {
      const n = status();
      n.say(message, tone);
      return n;
    }
    function single() {
      if (phase === "failed") return part("entry", notice(vaultUI.failed(d.error), "bad"),
        press("Try again", () => act({ suggest: token })));
      if (phase === "locked") {
        const b = press("", () => act({ suggest: token }), "entry unlock");
        b.replaceChildren(symbol(), words("Unlock to fill", notice(`Use ${verifier} to see your ${what}`)), glyph(checks));
        return b;
      }
      const row = phase === "filling" && chosen;
      return part("entry", symbol(row), words(row ? title(row) : "Unlock to fill", notice("Waiting for " + verifier, "wait")),
        press("Cancel", () => act({ cancel: token })));
    }

    function code() {
      const back = press("Back", () => paint("open"), "round", "chevron-right"),
        head = part("entry", symbol(chosen), words(title(chosen), text("bdi", detail(chosen))), back),
        field = el('<input id="vault-code" type="password" inputmode="numeric" autocomplete="off" maxlength="4" spellcheck="false">'),
        valid = () => (chosen.brand === "amex" ? /^\d{4}$/ : /^\d{3}$/).test(field.value),
        fill = press("Fill card", submit, "primary");
      function submit() {
        if (!valid() || field !== input) return;
        try { act({ fillCard: [token, chosen.index, field.value] }); }
        finally { clearCode(); }
      }
      input = field;
      field.oninput = () => { fill.disabled = !valid(); };
      field.oninput();
      field.onkeydown = e => {
        if (e.isTrusted && !e.isComposing && e.key === "Enter") { e.preventDefault(); submit(); }
      };
      return part("card-step", head, el('<label for="vault-code">Security code</label>'),
        part("code-line", field, fill), text("small", "Never stored."));
    }

    function select(option, scroll) {
      if (!option) return;
      current?.button.setAttribute("aria-selected", "false");
      current = option;
      const b = option.button;
      b.setAttribute("aria-selected", "true");
      list.setAttribute("aria-activedescendant", b.id);
      sheet.style.transform = at2(0, b.offsetTop);
      sheet.style.height = b.offsetHeight + "px";
      if (scroll) {
        if (b.offsetTop < list.scrollTop) list.scrollTop = b.offsetTop;
        else if (b.offsetTop + b.offsetHeight > list.scrollTop + list.clientHeight)
          list.scrollTop = b.offsetTop + b.offsetHeight - list.clientHeight;
      }
    }
    function arm(option) {
      if (confirm) {
        confirm.line.textContent = detail(confirm.row);
        confirm.line.classList.remove("again");
      }
      confirm = option;
      if (option) {
        option.ready = performance.now() + 500;
        option.line.replaceChildren(glyph("triangle-alert"), text("span", "Press again to fill on " + site));
        option.line.classList.add("again");
        option.line.animate({ opacity: [0, 1] }, FADE);
      }
      select(current, true);
      fit();
    }
    function choose(option) {
      if (!option || !options.includes(option) || performance.now() < option.ready) return;
      select(option, true);
      if (d.lookalike && confirm !== option) return arm(option);
      chosen = option.row;
      if (card) paint("code");
      else act({ fill: [token, chosen.index] });
    }
    function entry(row, i) {
      const line = text("bdi", detail(row)), delay = reduced() ? 0 : Math.min(i, 5) * 24,
        option = { row, line, ready: performance.now() + delay + 500 },
        b = option.button = press("", e => {
          if (!e.detail || !option.early) choose(option);
        }, "entry");
      b.onpointerdown = () => { option.early = performance.now() < option.ready; };
      b.onpointermove = e => {
        // Scrolling under a stationary mouse can also send a move.
        if (!e.isTrusted || e.pointerType !== "mouse" || !options.includes(option)) return;
        if (pointer?.x === e.clientX && pointer.y === e.clientY) return;
        pointer = { x: e.clientX, y: e.clientY };
        select(option);
      };
      b.onmousedown = e => e.preventDefault();
      b.tabIndex = -1;
      b.id = "vault-option-" + row.index;
      b.setAttribute("role", "option");
      b.setAttribute("aria-selected", "false");
      b.replaceChildren(symbol(row), words(title(row), line));
      b.animate(reduced() ? { opacity: [0, 1] } : { opacity: [0, 1], transform: ["translateY(4px)", "none"] },
        { ...ease, delay, fill: "backwards" });
      return option;
    }
    function edges() {
      list.classList.toggle("more-above", list.scrollTop > 0);
      list.classList.toggle("more-below", list.scrollTop + list.clientHeight < list.scrollHeight - 1);
    }
    function fade(node) {
      node.inert = true;
      node.setAttribute("aria-hidden", "true");
      node.classList.add("departing");
      node.animate({ opacity: [+getComputedStyle(node).opacity, 0] }, { ...ease, duration: 120 })
        .finished.catch(() => {}).then(() => { node.remove(); if (list) edges(); });
    }
    function matches() {
      const query = (d.filter || "").toLowerCase();
      return d.rows.filter(row => (card ? [row.brand, cardName(row), row.last4] : [title(row), row.user])
        .some(value => String(value).toLowerCase().includes(query)));
    }
    function filter(rows) {
      if (confirm) arm(null);
      const kept = new Map(options.map(o => [o.row, o])), positions = new Map();
      for (const o of options) positions.set(o, o.button.getBoundingClientRect().top);
      options = rows.map((row, i) => {
        const o = kept.get(row) || entry(row, i);
        kept.delete(row);
        return o;
      });
      const top = list.getBoundingClientRect().top;
      for (const o of kept.values()) {
        const { button } = o;
        button.removeAttribute("id");
        button.style.top = positions.get(o) - top + "px";
        fade(button);
      }
      for (const o of options) list.append(o.button);
      list.scrollTop = 0;
      select(options[0], true);
      edges();
      if (!reduced()) for (const o of options) {
        if (!positions.has(o)) continue;
        const by = positions.get(o) - top - o.button.offsetTop;
        // A row on its way still counts as something to scroll to.
        if (by) o.button.animate({ transform: [at2(0, by), "none"] }, ease).finished.catch(() => {}).then(() => { if (list) edges(); });
      }
      fit();
    }
    function paint(next) {
      const focus = d.keys || root.contains(document.activeElement), previous = phase;
      clearCode();
      if (body) {
        resize.unobserve(body);
        if (next === "locked" || next === "failed") clip.replaceChildren();
        else if (input) body.remove();
        else fade(body);
      }
      if (next === "locked" || next === "failed") d.rows = [];
      if (next !== "code" && next !== "filling") chosen = null;
      phase = next;
      steady();
      options = [];
      list = input = current = confirm = null;
      body = part("menu-body");
      clip.append(body);
      if (phase === "open") {
        if (d.lookalike) {
          const warning = notice("Looks like a site you saved, but is another one: " + site, "bad");
          body.append(warning);
        }
        const rows = matches();
        if (rows.length) {
          list = el('<div class="vault-options" role="listbox" tabindex="0" aria-label="Autofill suggestions"></div>');
          list.append(sheet = part("selection"));
          list.onscroll = () => { if (list) edges(); };
          body.append(list);
          filter(rows);
        } else body.append(notice(d.rows.length ? "No match for what you typed" : `No ${what} saved for ${site}`));
      } else if (phase === "code") body.append(code());
      else body.append(single());
      if (previous && !list) body.animate({ opacity: [0, 1] }, FADE);
      resize.observe(body);
      fit();
      if (focus || input) (input || list || body.querySelector("button"))?.focus({ preventScroll: true });
    }
    function update() {
      if (closing) return;
      const changed = rows !== d.rows || warned !== d.lookalike;
      if (phase === "code" && d.phase === "open" && !changed) return;
      if (phase !== d.phase || (phase === "open" && changed)) paint(d.phase);
      else if (phase === "open" && query !== d.filter) {
        const found = matches();
        if (list && found.length) filter(found);
        else paint("open");
      }
      rows = d.rows;
      query = d.filter;
      warned = d.lookalike;
      if (d.keys && !keys) {
        select(options[0], true);
        (list || body.querySelector("button"))?.focus({ preventScroll: true });
      }
      keys = d.keys;
    }
    function key(e) {
      if (!root.isConnected || closing || e.isComposing) return;
      if (e.key === "Escape") {
        e.stopImmediatePropagation();
        e.preventDefault();
        if (e.isTrusted) { clearCode(); act({ later: token }); }
        return;
      }
      if (!d.keys || !list || !e.isTrusted) return;
      const i = options.indexOf(current), n = options.length;
      const at = { Home: 0, End: n - 1, ArrowDown: (i + 1) % n, ArrowUp: (i + n - 1) % n }[e.key];
      if (at === undefined && e.key !== "Enter" && e.key !== " ") return;
      e.preventDefault();
      if (at !== undefined) select(options[at], true);
      else if (!e.repeat) choose(current);
    }
    function shown() {
      removed.observe(document.body, { childList: true });
      window.addEventListener("keydown", key, true);
      window.addEventListener("blur", clearCode);
      document.addEventListener("visibilitychange", hide);
      update();
      pane.light(slab.offsetWidth, TIP);
      ink.set(0);
      // On Windows the pictures of what is behind it come a moment later. The glass
      // waits for them, but not for long, so that it does not open dark and then clear.
      const enter = () => {
        clearTimeout(late);
        pane.seen = null;
        if (closing || !root.isConnected) return;
        if (reduced()) slab.animate({ opacity: [0, 1] }, { ...ease, duration: 120 });
        grow.to(1, "bloom");
        ink.to(1, "snap");
      };
      pane.seen = enter;
      if (state?.mac || !document.body.classList.contains("glass")) enter();
      else late = setTimeout(enter, 120);
    }
    function leave() {
      if (closing) return closing;
      clearCode();
      root.inert = true;
      resize.disconnect();
      clearTimeout(late);
      ink.to(0, "press");
      const fadeOut = reduced() ? slab.animate({ opacity: [1, 0] }, { ...ease, duration: 120, fill: "forwards" }).finished.catch(() => {}) : grow.to(0, "press");
      return closing = fadeOut.then(() => { grow.set(0); dispose(); });
    }
    menu = { root, pane, shown, update, leave };
    return root;
  }
  vaultFloat.kinds.menu = { open, shown: () => menu.shown(), update: () => menu?.update(), leave: () => menu?.leave(), get pane() { return menu?.pane; } };
})();
