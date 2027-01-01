/* "Save password?" and "Update password?" after a sign-in: one small editor that
   grows out of the key in the address field. The glass and the words move apart:
   the glass is on a spring that goes a little too far, the words never do. */
(() => {
  const { act, press, part, host, mark, status, steady, dots, MARGIN, MASK, verifier } = vaultUI;
  const DEPTH = 24; // room for the shade under the slab
  let ui = null;

  const busy = (d) => d.phase === "checking" || d.phase === "saving";
  const over = (d) => d.phase === "saved" || d.phase === "same";
  const update = (d) => d.mode === "update";
  function title(d) {
    if (d.phase === "same") return "Already saved";
    if (d.phase === "saved") return update(d) ? "Password updated" : "Password saved";
    return update(d) ? "Update password?" : "Save password?";
  }
  // Before the first check nobody knows if this login is there already.
  const verb = (d) => (d.phase === "ask" ? "Continue" : update(d) ? "Update password" : "Save password");
  // An update keeps the name, which stands above it already.
  const replaced = (d) => (d.replaces === d.user ? "Saved password" : d.replaces);
  const says = (d) =>
    busy(d) ? [`Waiting for ${verifier}`, "wait"]
      : d.phase === "failed" ? [vaultUI.failed(d.error) + " floe asks again the next time you sign in.", "bad"]
        : d.phase === "saved" ? ["Only this device can open it", "good"]
          : d.phase === "same" ? ["This login has not changed", "good"]
            : d.lookalike ? ["Looks like a site you saved, but it is another one", "bad"]
              : d.phase === "ask" ? [`Checks with ${verifier} first`, ""] : [`${verifier} asks once more to save`, ""];

  /* The submitted password is not in this view, so eight dots stand for any of
     them. Only a check of the device brings it here, for a few seconds. */
  function secret(d) {
    const value = text("span", MASK), row = part("secret", value);
    value.className = "bullets";
    value.setAttribute("aria-label", "Hidden password");
    let timer;
    const eye = press("Show password", () => (eye.on ? hide() : act({ peek: d.token })), "round", "eye");
    const swap = (words, on) => {
      clearTimeout(timer);
      eye.on = on;
      value.classList.toggle("bullets", !on);
      value.textContent = words;
      if (on) value.removeAttribute("aria-label");
      else value.setAttribute("aria-label", "Hidden password");
      eye.replaceChildren(glyph(on ? "eye-off" : "eye"));
      eye.title = on ? "Hide password" : "Show password";
      eye.setAttribute("aria-label", eye.title);
      value.animate({ opacity: [0, 1] }, { duration: 160, easing: floeCurve.CSS });
    };
    const hide = () => eye.on && swap(MASK, false);
    if (d.peek) row.append(eye);
    return { row, eye, hide, show: (words) => { swap(words, true); timer = setTimeout(hide, 15000); } };
  }
  const site = (d) => { const n = text("bdi", host(d.site)); n.className = "where"; n.title = d.site; return n; };
  const user = (name) => { const n = text("bdi", name || "No username"); n.className = "who"; n.title = name || ""; return n; };

  function build(d, k) {
    const head = part("head", mark(d.site), part("", k.title, site(d)));
    // Only an update has this row. It opens its own space.
    k.old = part("tuck", part("", part("field", text("span", "Replaces"), part("was", glyph("key-round"), (k.replaces = user(replaced(d)))))));
    k.fields = part("fields",
      part("field", text("span", "Username"), (k.user = user(d.user))),
      part("field", text("span", "Password"), k.secret.row),
      k.old);
    return [head, k.fields, k.status, part("go", k.go, k.stop), part("quiet", k.never, k.later)];
  }

  function open(d) {
    const root = el('<section class="vault vault-prompt" role="dialog" aria-labelledby="vault-title"></section>');
    const slab = part("slab"), pane = vaultUI.glass(.25), glass = pane.node, body = part("body");
    const heading = text("h2", title(d));
    heading.id = "vault-title";
    const k = (ui = { d, root, slab, pane, glass, body, title: heading, status: status(), secret: secret(d) });
    k.go = press(verb(d), () => act(d.known ? { accept: d.token } : { review: d.token }), "primary");
    k.stop = press("Cancel", () => act({ cancel: d.token }));
    k.later = press("Not now", () => finish({ vault: { later: d.token } }));
    k.never = press("Never for this site", () => finish({ vault: { never: d.token } }));
    k.grow = S(0, () => draw(k), "ratio");
    k.ink = S(0, (v) => put(body, { opacity: clamp(v), transform: v === 1 ? "none" : `translateY(${((v - 1) * 4).toFixed(2)}px)` }), "ratio");
    k.tall = S(0, (v) => { put(slab, { height: v.toFixed(1) + "px" }); draw(k); });
    // What stands under a row that opens follows it down, and stops where it belongs.
    // The row is only seen as far as that has made room for it.
    k.fall = S(0, (v) => {
      for (const n of k.under) put(n, { transform: v ? `translateY(${v.toFixed(2)}px)` : "none" });
      put(k.fields, { clipPath: v < 0 ? `inset(0 0 ${(-v).toFixed(2)}px 0 round 10px)` : "none" });
    });
    k.fit = (jump) => {
      const h = body.offsetHeight, room = (h) => act({ height: [d.token, Math.ceil(h) + MARGIN + DEPTH] });
      if (h === k.tall.target) return;
      if (jump) { k.tall.set(h); room(h); return; }
      if (h > k.tall.target) room(h);
      k.tall.to(h, "stretch").then((done) => done && ui === k && room(h));
    };
    body.append(...build(d, k));
    k.under = [...body.children].slice(2);
    slab.append(glass, (k.clip = part("clip", body)));
    root.append(slab);
    paint(d, k, true);
    return root;
  }

  function paint(d, k, first) {
    const was = !first && k.status.offsetTop;
    if (d.phase === "ready") d.known = true;
    if (d.phase === "ask") d.known = false;
    const words = title(d);
    if (first) k.title.textContent = words; else reword(k.title, words);
    const label = k.go.querySelector("span");
    if (first) label.textContent = verb(d); else reword(label, verb(d));
    if (k.root.dataset.phase !== d.phase) steady();
    k.root.dataset.phase = d.phase;
    k.status.say(...says(d));
    // The check can turn up the name that a form for a new password left out.
    const name = (n, words) => { n.textContent = words || "No username"; n.title = words || ""; };
    name(k.user, d.user);
    if (d.replaces != null) name(k.replaces, replaced(d));
    const old = update(d) && d.replaces != null && !over(d);
    k.old.classList.toggle("open", old);
    k.old.inert = !old;
    const wait = busy(d), done = over(d), failed = d.phase === "failed";
    k.secret.eye.hidden = wait || done;
    const had = k.root.contains(document.activeElement);
    const buttons = [k.go, k.stop, k.later, k.never], gone = buttons.filter((b) => b.hidden);
    // One check is for one password, and a failed one has used it up.
    k.go.disabled = k.go.hidden = wait || done || failed;
    k.stop.hidden = !wait;
    k.later.hidden = wait || done;
    k.never.hidden = wait || done || failed;
    if (!first) for (const b of gone) if (!b.hidden) b.animate({ opacity: [0, 1] }, { duration: 120, easing: floeCurve.CSS });
    k.later.querySelector("span").textContent = failed ? "Close" : "Not now";
    // A keyboard never falls off the card when its button makes room.
    if (had && !first) (wait ? k.stop : done ? null : failed ? k.later : k.go)?.focus({ preventScroll: true });
    if (wait || done) k.secret.hide();
    if (!first) {
      k.fit();
      const moved = was - k.status.offsetTop;
      if (moved) { k.fall.set(k.fall.value + moved); k.fall.to(0, "snap"); }
    }
    if (done) k.gone ??= setTimeout(() => ui === k && finish(), 1500);
  }

  // One frame of the glass. On macOS the system blurs the page behind it.
  function draw(k) {
    const at = k.grow.value, size = mix(.9, 1, at), seen = clamp(at * 1.8);
    // It stays in place while the glass grows, so it waits until they meet.
    if (k.shade) put(k.shade, { opacity: clamp(at * 2 - 1) });
    put(k.glass, { opacity: seen, transform: at === 1 ? "none" : `scale(${size.toFixed(4)})` });
    // The words keep their size and place, but are never seen outside of the glass.
    const cut = Math.max(0, 1 - size), px = (n) => (n * cut).toFixed(2) + "px";
    put(k.clip, { clipPath: cut && k.wide ? `inset(0 ${px(k.wide - k.tip)} ${px(k.tall.value)} ${px(k.tip)} round 18px)` : "none" });
    if (state?.mac && k.wide) underlay(MARGIN + k.tip * (1 - size), MARGIN, k.wide * size, k.tall.value * size, 18 * size, seen);
  }
  const fade = (k, opacity, duration, more) => k.slab.animate({ opacity }, { duration, easing: floeCurve.CSS, ...more }).finished.catch(() => {});
  function shown(d) {
    const k = ui;
    k.tip = (d.tip ?? innerWidth - 34) - MARGIN;
    k.root.style.setProperty("--tip", k.tip + "px");
    k.wide = k.slab.offsetWidth;
    const w = k.wide, side = (x) => Math.min(x, w - x);
    k.pane.light(w, k.tip);
    k.slab.prepend((k.shade = dots("shade", w, DEPTH, "#00000047", (x, y) => (1 - y / DEPTH) * .8 * clamp(side(x) / 40))));
    k.fit(true);
    if (reduced()) fade(k, [0, 1], 120);
    k.grow.to(1, "bloom");
    k.ink.to(1, "snap");
  }
  function leave() {
    const k = ui;
    if (!k) return Promise.resolve();
    ui = null;
    clearTimeout(k.gone);
    k.secret.hide();
    if (reduced()) return fade(k, [1, 0], 110, { fill: "forwards" }).then(() => k.grow.set(0));
    k.ink.to(0, "press");
    return k.grow.to(0, "press");
  }
  // Only after a check of its own, and only for the prompt that asked.
  window.vaultPeek = (token, value) => { if (ui?.d.token === token && ui.d.peek && !document.hidden) ui.secret.show(value); };
  document.addEventListener("visibilitychange", () => { if (document.hidden) ui?.secret.hide(); });
  window.addEventListener("blur", () => ui?.secret.hide());

  window.vaultFocus = () => ui && [ui.go, ui.stop, ui.later].find((b) => !b.hidden)?.focus();
  vaultFloat.kinds.prompt = { open, shown, leave, get pane() { return ui?.pane; }, update: (d) => ui && paint(d, ui) };
})();
