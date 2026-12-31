/* "Save password?" and "Update password?" after a sign-in: one editor with one
   behavior, in three looks. LOOK is the only thing that picks one.
     grown  a small editor that grows out of the key in the address field
     slip   the account first, slid in from the side of the key
     line   one sentence, and the details when somebody asks for them */
(() => {
  const LOOK = "grown";
  const { act, press, part, host, mark, status, steady, MASK, OUT, verifier } = vaultUI;
  const MARGIN = 8; // room for the shade around the slab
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
  const verb = (d) => (d.phase === "ask" ? "Continue" : !update(d) ? "Save password" : (d.look || LOOK) === "line" ? "Update" : "Update password");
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
  // A row that is only there for an update opens its own space.
  const tuck = (...inside) => { const n = part("tuck", part("", ...inside)); n.inert = true; return n; };

  /* ---------- the three looks ---------- */
  const LOOKS = {
    grown(d, k) {
      const head = part("head", mark(d.site), part("", k.title, site(d)));
      k.old = tuck(part("field", text("span", "Replaces"), part("was", glyph("key-round"), (k.replaces = user(replaced(d))))));
      const fields = part("fields",
        part("field", text("span", "Username"), (k.user = user(d.user))),
        part("field", text("span", "Password"), k.secret.row),
        k.old);
      return [head, fields, k.status, part("go", k.go, k.stop), part("quiet", k.never, k.later)];
    },
    slip(d, k) {
      k.old = tuck(part("then", part("thread"), user(replaced(d)), text("span", "Will be replaced")));
      k.replaces = k.old.querySelector("bdi");
      const now = part("now", mark(d.site), part("", (k.user = user(d.user)), k.secret.row));
      return [part("head", glyph("key-round"), k.title, site(d)), part("account", k.old, now), k.status,
        part("go", k.later, k.go, k.stop), part("quiet", k.never)];
    },
    line(d, k) {
      const words = part("words", k.title, part("about", (k.user = user(d.user)), " on ", site(d)));
      k.old = tuck(part("field", text("span", "Replaces"), (k.replaces = user(replaced(d)))));
      const inner = tuck(part("field", text("span", "Password"), k.secret.row));
      const more = press("Details", () => {
        const on = inner.classList.toggle("open");
        inner.inert = !on;
        more.setAttribute("aria-expanded", on);
        if (!on) k.secret.hide();
        k.fit();
      }, "plain details", "chevron-right");
      more.setAttribute("aria-expanded", false);
      return [words, part("fields", k.old, inner), part("aside", k.status, more), part("go", k.never, k.later, k.go, k.stop)];
    },
  };

  function open(d) {
    const look = LOOKS[d.look] ? d.look : LOOK;
    const root = el('<section class="vault vault-prompt" role="dialog" aria-labelledby="vault-title"></section>');
    root.dataset.look = look;
    const slab = part("slab-dark"), body = part("body");
    const heading = text("h2", title(d));
    heading.id = "vault-title";
    const k = (ui = { d, root, slab, body, title: heading, status: status(), secret: secret(d) });
    k.go = press(verb(d), () => act(d.known ? { accept: d.token } : { review: d.token }), "primary");
    k.stop = press("Cancel", () => act({ cancel: d.token }));
    k.later = press("Not now", () => finish({ vault: { later: d.token } }));
    k.never = press("Never for this site", () => finish({ vault: { never: d.token } }));
    // The slab follows what is in it. It never cuts its words while it grows.
    k.tall = floeCurve.make(0, (v) => { put(slab, { height: v.toFixed(1) + "px" }); under(k); });
    k.fit = (jump) => {
      const h = body.offsetHeight, room = Math.ceil(h) + 2 * MARGIN;
      if (h === k.tall.target) return;
      if (jump) { k.tall.set(h); act({ height: [d.token, room] }); return; }
      if (h > k.tall.target) act({ height: [d.token, room] });
      k.tall.to(h, 220).then((done) => done && ui === k && act({ height: [d.token, Math.ceil(k.tall.target) + 2 * MARGIN] }));
    };
    body.append(...LOOKS[look](d, k));
    slab.append(body);
    root.append(slab);
    paint(d, k, true);
    return root;
  }

  function paint(d, k, first) {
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
    if (!first) k.fit();
    if (done) k.gone ??= setTimeout(() => ui === k && finish(), 1500);
  }

  // On macOS the system blurs the page behind the slab, frame by frame.
  function under(k) {
    if (!state?.mac || !k.lit) return;
    underlay(MARGIN, MARGIN, k.slab.offsetWidth, k.tall.value, 18, k.lit);
  }
  const FROM = {
    grown: { opacity: 0, transform: "translateY(-4px) scale(.94)" },
    slip: { opacity: 0, transform: "translateX(18px)" },
    line: { opacity: 0, clipPath: "inset(0 0 100% 0 round 18px)" },
  };
  const TO = { grown: { opacity: 1, transform: "none" }, slip: { opacity: 1, transform: "none" }, line: { opacity: 1, clipPath: "inset(-8px -8px -8px -8px round 18px)" } };
  // The brief: 0.15 s and eased out. The bigger one that scales gets a little more.
  const TIME = { grown: 190, slip: 150, line: 180 };
  function shown(d) {
    const k = ui, look = k.root.dataset.look;
    k.root.style.setProperty("--tip", (d.tip ?? innerWidth - 34) - MARGIN + "px");
    k.lit = 1;
    k.fit(true);
    k.slab.animate(reduced() ? [{ opacity: 0 }, { opacity: 1 }] : [FROM[look], TO[look]], { duration: reduced() ? 120 : TIME[look], easing: OUT });
  }
  function leave() {
    const k = ui;
    if (!k) return Promise.resolve();
    ui = null;
    clearTimeout(k.gone);
    k.secret.hide();
    k.lit = 0;
    if (state?.mac) underlay(MARGIN, MARGIN, k.slab.offsetWidth, k.tall.value, 18, 0);
    const look = k.root.dataset.look;
    return k.slab.animate(reduced() ? [{ opacity: 1 }, { opacity: 0 }] : [TO[look], FROM[look]], { duration: 110, easing: floeCurve.CSS, fill: "forwards" }).finished.catch(() => {});
  }
  // Only after a check of its own, and only for the prompt that asked.
  window.vaultPeek = (token, value) => { if (ui?.d.token === token && ui.d.peek && !document.hidden) ui.secret.show(value); };
  document.addEventListener("visibilitychange", () => { if (document.hidden) ui?.secret.hide(); });
  window.addEventListener("blur", () => ui?.secret.hide());

  window.vaultFocus = () => ui && [ui.go, ui.stop, ui.later].find((b) => !b.hidden)?.focus();
  vaultFloat.kinds.prompt = { open, shown, leave, update: (d) => ui && paint(d, ui) };
})();
