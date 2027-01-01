(() => {
  const { act, press, part, host, mark, status, cardName, ends, MASK, verifier } = vaultUI;
  const section = settings.querySelector("[data-section=passwords]");
  const search = el('<input aria-label="Search vault" placeholder="Search" autocomplete="off" spellcheck="false">');
  const tabs = el('<div role="tablist" aria-label="Saved items"></div>');
  const list = el('<div class="vault-list" role="listbox" aria-label="Saved items"></div>');
  const highlight = part("selection");
  const add = press("", () => edit(null), "plain", "plus");
  const lock = press("Lock vault", close, "round", "lock");
  const left = part("vault-left", part("vault-search", glyph("search"), search), tabs, list, part("vault-tools", add, lock));
  const panel = part("vault-panel"), message = status();
  const right = part("vault-right", panel, message);
  const pane = vaultUI.glass(0), slab = part("vault-slab vault-book", pane.node, left, right);
  const screen = part("vault vault-screen", vaultUnlock.tile, slab);
  section.querySelector("h2").after(screen, text("h3", "Earlier saved logins"));
  settings.querySelector("[data-to=passwords]").addEventListener("click", e => {
    if (!e.isTrusted) e.stopPropagation();
  });
  if (softens) screen.classList.add("softens");
  // The glass is on the spring of the other surfaces. Its words only fade.
  const bloom = floeMotion.sample("bloom").filter((_, i) => i < 490 && i % 12 === 0).map((v) => v.toFixed(3));
  const spring = `linear(${bloom}, 1)`;
  if (CSS.supports("transition-timing-function", spring)) screen.style.setProperty("--bloom", spring);

  let here = false, session = null, cards = false, narrow = false, selected = -1, visible = [];
  let idle, hold, lastUse, maskTimer, feedback, secret, shown, copying, conceal, asked = false, editing = false;
  const buttons = ["Passwords", "Cards"].map((name, i) => {
    const button = press(name, () => switchTo(i), "plain");
    button.setAttribute("role", "tab");
    tabs.append(button);
    return button;
  });
  function switchTo(i) {
    cards = !!i;
    for (const b of buttons) {
      b.tabIndex = b === buttons[i] ? 0 : -1;
      b.setAttribute("aria-selected", b === buttons[i]);
    }
    add.lastChild.textContent = cards ? "Add card" : "Add password";
    filter();
  }

  /* The only copy of a revealed value is in the field itself. */
  function mask() {
    clearTimeout(maskTimer);
    secret?.hide();
  }
  function resetPanel() {
    mask();
    clearTimeout(feedback);
    copying = secret = conceal = shown = null;
    editing = false;
    for (const input of panel.querySelectorAll("input")) input.value = "";
    panel.replaceChildren();
    message.say("");
    right.scrollTop = 0;
  }
  function clear() {
    clearTimeout(idle);
    clearTimeout(hold);
    resetPanel();
    asked = false;
    session = null;
    visible = [];
    selected = -1;
    search.value = "";
    list.replaceChildren();
    slab.inert = true;
    screen.classList.remove("opened", "detail");
    vaultUnlock.tile.inert = false;
  }
  function close() {
    const wasOpen = !!session, held = slab.contains(document.activeElement);
    const checking = vaultUnlock.tile.dataset.phase === "checking";
    clear();
    vaultUnlock.set("locked");
    if (wasOpen) act("lock");
    else if (checking) act("stop");
    if (held && here) vaultUnlock.tile.querySelector(".primary").focus({ preventScroll: true });
  }
  window.vaultPage = (show) => {
    show = show && !document.hidden;
    if (show === here) return;
    here = show;
    if (here) act("open");
    else close();
  };
  settings.stop = () => window.vaultPage(false);
  document.addEventListener("visibilitychange", () => window.vaultPage(!section.hidden && screen.isConnected && !settings.inert));
  window.addEventListener("blur", () => {
    // The system check itself can take focus. Already visible values go away.
    if (secret?.shown) mask();
    // Somebody may fetch the very password that goes in here.
    conceal?.();
  });
  section.addEventListener("focusout", e => {
    if (editing && e.relatedTarget && !section.contains(e.relatedTarget)) cancel(false, true);
  });
  document.addEventListener("pointerdown", e => {
    if (editing && !section.contains(e.target)) cancel(false, true);
  }, true);
  new ResizeObserver(() => {
    if (!screen.offsetWidth) return;
    for (const { node, light } of [pane, vaultUnlock.pane]) light(node.offsetWidth);
    if (!settings.inert && !section.hidden) window.vaultPage(true);
    const small = screen.offsetWidth < 620;
    if (small === narrow) return;
    narrow = small;
    if (session) {
      if (!small && !panel.childElementCount) select(selected);
      else layout(small && panel.contains(document.activeElement));
    }
  }).observe(screen);
  function arm() {
    clearTimeout(idle);
    idle = setTimeout(close, 30000);
  }
  function use(e) {
    if (!session || !e.isTrusted || slab.inert) return;
    arm();
    const now = performance.now();
    if (now - lastUse < 10000) return;
    lastUse = now;
    act({ stay: session.token });
  }
  for (const event of ["pointerdown", "pointermove", "keydown", "wheel", "scroll"])
    slab.addEventListener(event, use, { capture: true, passive: true });

  window.vaultScreen = data => {
    if (!here || document.hidden) return;
    // After a change the entry it was about stays in view. A new one comes last.
    const refresh = !!session, kind = cards, many = session?.rows.length, was = visible[selected]?.index;
    clear();
    if (data.phase !== "open") {
      cards = false;
      vaultUnlock.set(data.phase, data.error);
      return;
    }
    session = data;
    arm();
    lastUse = performance.now();
    narrow = screen.offsetWidth < 620;
    if (refresh) {
      show(kind);
      const added = data.rows.length > many, at = data.rows.length < many ? -1
        : visible.findIndex(row => row.index === (added ? many : was));
      if (at >= 0) select(at);
      list.querySelector("[aria-selected=true]")?.scrollIntoView({ block: "nearest" });
    } else {
      vaultUnlock.done();
      hold = setTimeout(show, 450, false); // the check is drawn by then
    }
  };
  function show(kind) {
    switchTo(kind ? 1 : 0);
    vaultUnlock.tile.inert = true;
    screen.classList.add("opened");
    slab.inert = false;
    search.focus({ preventScroll: true });
  }
  clear();
  vaultUnlock.set("locked");

  /* Keep the highlight in the same scroll box as its rows. */
  function filter() {
    const term = search.value.trim().toLowerCase();
    visible = session.rows.filter(row => cards === ("brand" in row) &&
      [host(row.site), ...(cards ? [cardName(row), ends(row)] : [row.user])].some(s => s.toLowerCase().includes(term)))
      .sort((a, b) => host(a.site).localeCompare(host(b.site)));
    list.replaceChildren(highlight);
    list.scrollTop = 0;
    visible.forEach((row, i) => {
      const b = press("", () => select(i, true), "vault-item");
      b.setAttribute("role", "option");
      b.replaceChildren(mark(row.site, cards), part("vault-words", text("bdi", cards ? cardName(row) : host(row.site)),
        text("bdi", cards ? ends(row) : row.user)));
      list.append(b);
    });
    if (!visible.length) {
      const empty = status();
      empty.say(term ? `Nothing found for “${search.value.trim()}”` : cards ? "No cards yet" : "No passwords yet");
      list.append(empty);
    }
    // What somebody looks at stays, for as long as it matches.
    select(visible.length ? Math.max(0, visible.indexOf(shown)) : -1);
  }
  search.oninput = filter;
  /* The system asks about one thing at a time, and the line says that it does. */
  function ask(command) {
    if (asked) return false;
    asked = true;
    clearTimeout(feedback);
    act(command);
    return true;
  }
  const waiting = () => message.say("Waiting for " + verifier, "wait");
  function layout(detail) {
    const over = narrow && detail;
    if (narrow && !over) resetPanel();
    screen.classList.toggle("detail", over);
    left.inert = over;
    right.inert = narrow && !over;
  }
  function push(detail) {
    layout(detail);
    if (right.inert) return;
    const back = press("Back", () => cancel(true, true), "round", "chevron-right");
    back.classList.add("vault-back");
    panel.prepend(back);
    panel.animate(reduced() || !detail ? { opacity: [0, 1] } : { transform: ["translateX(24px)", "none"], opacity: [0, 1] },
      { duration: detail ? 280 : 120, easing: floeCurve.CSS });
    if (narrow) back.focus({ preventScroll: true });
  }
  function cancel(focus = true, back = false) {
    select(selected, !back && narrow && selected >= 0);
    if (focus && !left.inert) (list.querySelector('[aria-selected=true]') || add).focus();
  }
  function select(i, detail = false) {
    const same = !narrow && !editing && shown && visible[i] === shown;
    if (!same) resetPanel();
    selected = i;
    highlight.hidden = i < 0;
    for (const [j, button] of list.querySelectorAll("button").entries()) {
      button.tabIndex = i === j ? 0 : -1;
      button.setAttribute("aria-selected", i === j);
      if (i === j) highlight.style.transform = `translateY(${button.offsetTop}px)`;
    }
    if (same) return;
    layout(detail);
    if (i < 0 || right.inert) return;
    describe(shown = visible[i]);
    push(detail);
  }
  slab.addEventListener("keydown", e => {
    if (!e.isTrusted || !session) return;
    if (e.key === "Escape") {
      if (search.value) {
        search.value = "";
        filter();
        search.focus();
      } else if (editing || left.inert) cancel(true, true);
      else return;
    } else if (tabs.contains(e.target) && ["ArrowLeft", "ArrowRight"].includes(e.key)) {
      switchTo(+!cards);
      buttons[+cards].focus();
    } else if ((list.contains(e.target) || e.target === search) && visible.length && ["ArrowDown", "ArrowUp"].includes(e.key)) {
      const move = e.target === search ? 0 : e.key === "ArrowDown" ? 1 : -1;
      select(clamp(selected + move, 0, visible.length - 1));
      list.querySelector('[aria-selected=true]').focus();
    } else if (e.target === search && e.key === "Enter" && selected >= 0) select(selected, true);
    else return;
    e.preventDefault();
    e.stopPropagation();
  });

  function eyeLabel(button, on, name) {
    button.title = (on ? "Hide " : "Show ") + name;
    button.setAttribute("aria-label", button.title);
    button.replaceChildren(glyph(on ? "eye-off" : "eye"));
  }
  function describe(row) {
    // The switch may turn to the other kind while this one is still open.
    const card = cards;
    const title = text("strong", host(row.site));
    const sub = text("bdi", card ? cardName(row) + " " + ends(row) : row.user);
    const fields = part("vault-fields"), actions = part("vault-actions");
    panel.append(part("vault-head", mark(row.site, card), part("", title, sub)), fields);
    const command = (name, ...args) => ask({ [name]: [session.token, row.index, ...args] });
    const name = card ? "card number" : "password";
    const eye = press("Show " + name, () => {
      if (secret.shown) return mask();
      if (!command("reveal")) return;
      secret.waiting = true;
      waiting();
    }, "round", "eye");
    function field(label, value, copy, reveal) {
      const words = text("bdi", value), tools = part("vault-tools");
      const line = part("vault-field", text("span", label), words, tools);
      fields.append(line);
      if (reveal) tools.append(eye);
      if (copy) {
        const button = press("Copy " + label.toLowerCase(), () => {
          if (!command("copy", copy)) return;
          copying = button;
          waiting();
        }, "round", "copy");
        tools.append(button);
      }
      return words;
    }
    const holder = card ? field("Name on card", MASK, "holder") : field("Username", row.user, "user");
    const dots = card ? "•••• •••• •••• " + row.last4 : MASK;
    const value = field(card ? "Card number" : "Password", dots, card ? "number" : "password", true);
    const expiry = card ? field("Expires", "••/••••") : null;
    value.className = "vault-value";
    if (!card) field("Website", row.site);
    else panel.append(text("p", "The security code is never stored. floe asks for it when it fills."));
    const drain = part("vault-drain");
    secret = {
      hide() {
        if (this.waiting) message.say("");
        this.waiting = false;
        if (!this.shown) return;
        this.shown = false;
        value.textContent = dots;
        if (card) {
          holder.textContent = MASK;
          expiry.textContent = "••/••••";
        }
        drain.remove();
        eyeLabel(eye, false, name);
      },
      show(data) {
        this.waiting = false;
        this.shown = true;
        message.say("");
        if (card) {
          holder.textContent = data.name;
          expiry.textContent = String(data.month).padStart(2, "0") + "/" + data.year;
        }
        reword(value, card ? data.number : data.password);
        eyeLabel(eye, true, name);
        value.parentNode.append(drain);
        maskTimer = setTimeout(mask, 30000);
      },
    };
    if (row.eligible === false) panel.append(text("p", "This address can no longer be filled. You can still see or delete it."));
    panel.append(actions);
    const remove = press("Delete", () => {
      mask();
      const keep = press("Keep", () => { normal(); remove.focus(); });
      const confirm = press("Delete", () => { if (command("delete")) waiting(); normal(); remove.focus(); }, "plain danger");
      actions.replaceChildren(text("span", card ? "Delete this card?" : "Delete this login?"), confirm, keep);
      keep.focus();
    });
    function normal() {
      actions.replaceChildren(remove);
      if (row.eligible !== false) actions.prepend(press("Edit", () => edit(row)));
    }
    normal();
  }
  window.vaultSecret = (token, index, data) => {
    const mine = secret, since = performance.now();
    if (session?.token === token) asked = false;
    // The system's own dialog may still be handing the focus back.
    (function late() {
      if (session?.token !== token || secret !== mine || !mine?.waiting || visible[selected]?.index !== index) return;
      if (!document.hidden && document.hasFocus()) mine.show(data);
      else if (performance.now() - since > 1500) mask();
      else setTimeout(late, 50);
    })();
  };
  window.vaultDone = (token, result, error) => {
    if (!session || session.token !== token) return;
    asked = false;
    if (result === "failed" || result === "canceled") {
      clearTimeout(feedback);
      for (const icon of panel.querySelectorAll(".drawn")) icon.replaceWith(glyph("copy"));
      mask();
      copying = null;
      message.say(result === "failed" ? vaultUI.failed(error) : "Canceled", result === "failed" ? "bad" : "");
      return;
    }
    if (result === "copied" && copying) {
      clearTimeout(feedback);
      const button = copying;
      copying = null;
      for (const icon of panel.querySelectorAll(".drawn")) icon.replaceWith(glyph("copy"));
      button.replaceChildren(vaultUI.check());
      message.say("Copied", "good");
      feedback = setTimeout(() => {
        button.replaceChildren(glyph("copy"));
        message.say("");
      }, 1400);
    } else if (result === "saved" || result === "deleted") {
      message.say(result === "saved" ? "Saved" : "Deleted", "good");
      feedback = setTimeout(() => message.say(""), 2400);
    }
  };

  /* A replacement is always complete. No saved secret goes into an editor. */
  function validNumber(number) {
    if (!/^\d{12,19}$/.test(number)) return false;
    let sum = 0, twice = false;
    for (let i = number.length - 1; i >= 0; i--, twice = !twice) {
      const digit = +number[i] * (twice ? 2 : 1);
      sum += digit > 9 ? digit - 9 : digit;
    }
    return sum % 10 === 0;
  }
  function origin(value) {
    try {
      const url = new URL(value);
      if (url.protocol === "https:" && !url.username && !url.password) return url.origin;
    } catch {}
    return "";
  }
  function edit(row) {
    const card = cards;
    resetPanel();
    editing = true;
    const checks = [], fields = part("vault-editor");
    panel.append(text("strong", (row ? "Edit " : "Add ") + (card ? "card" : "password")), fields);
    function input(label, validate, numeric = false) {
      const box = el('<input autocomplete="off" spellcheck="false">');
      const note = status(), line = part("vault-input", box);
      const id = "vault-input-" + checks.length;
      const name = text("label", label);
      name.htmlFor = box.id = id;
      note.id = id + "-error";
      box.setAttribute("aria-describedby", note.id);
      if (numeric) box.inputMode = "numeric";
      fields.append(part("", name, line, note));
      function check() {
        const problem = validate(box.value);
        note.say(problem || "", "bad");
        box.setAttribute("aria-invalid", !!problem);
        return problem ? box : null;
      }
      box.onblur = check;
      box.oninput = () => { if (box.getAttribute("aria-invalid") === "true") check(); };
      checks.push(check);
      return box;
    }
    const site = row ? null : input("Website", s => !origin(s) && "Enter a secure address starting with https://.");
    if (row) fields.append(part("vault-fixed", text("span", "Website"), text("bdi", row.site)));
    const user = input(card ? "Name on card" : "Username", s => !s.trim() && (card ? "Enter the name on the card." : "Enter a username."));
    if (row && !card) user.value = row.user;
    const digits = s => s.replace(/[ -]/g, "");
    const password = card ? input("Card number", s => !validNumber(digits(s)) && "Check the card number.", true)
      : input(row ? "New password" : "Password", s => !s && "Enter a password.");
    password.type = "password";
    const what = card ? "card number" : "password";
    const turn = on => {
      password.type = on ? "text" : "password";
      eyeLabel(eye, on, what);
    };
    const eye = press("Show " + what, () => turn(password.type === "password"), "round", "eye");
    conceal = () => turn(false);
    password.parentNode.append(eye);
    if (row) fields.append(text("small", "Not changing it? Enter the current one again."));
    let month, year;
    if (card) {
      month = input("Month", s => !/^(0?[1-9]|1[012])$/.test(s) && "Enter a month from 1 to 12.", true);
      year = input("Year", s => (!/^\d{4}$/.test(s) || +s < new Date().getFullYear()) && "Enter this year or later in four digits.", true);
      fields.append(part("vault-dates", month.closest(".vault-input").parentNode, year.closest(".vault-input").parentNode));
    }
    function save() {
      const wrong = checks.map(check => check()).find(Boolean);
      if (wrong) return wrong.focus();
      const key = (row ? "edit" : "add") + (card ? "Card" : "Login");
      if (!ask({ [key]: [session.token, row ? row.index : origin(site.value), user.value.trim(),
        ...(card ? [digits(password.value), +month.value, +year.value] : [password.value])] })) return;
      cancel();
      waiting();
    }
    fields.onkeydown = e => {
      if (e.isTrusted && e.key === "Enter" && e.target.tagName === "INPUT" && !e.isComposing) {
        e.preventDefault();
        save();
      }
    };
    const actions = part("vault-actions", press("Save", save, "primary"), press("Cancel", () => cancel()));
    // A blur error must not move the button between pointer down and up.
    actions.onmousedown = e => { if (e.button === 0) e.preventDefault(); };
    panel.append(actions);
    push(true);
    (site || user).focus({ preventScroll: true });
  }
})();
