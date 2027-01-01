/* Containers. One menu that grows out of its label, one form that grows out of
   "New container", and the switcher in the top bar with its swipe. */
const space = $("space"),
  dock = $("dock"),
  lane = $("lane");
const boxName = ([, name, color]) => dab(`var(--box-${color})`) + text("span", name).outerHTML;

/* ---------- the form, in the menu and in Settings ---------- */
// A new container starts with the first color nobody uses.
const spareColor = () =>
  Object.keys(COLORS).find((c) => !state.spaces.some((s) => s[2] === c)) ||
  Object.keys(COLORS)[state.spaces.length % 8];
function boxForm(item, close) {
  const [id, name = "", mine] = item || [];
  let color = mine || spareColor(),
    erasing = false;
  const form = el(`<form class="boxform">
    <div class="who"><span class="ic"></span><input maxlength="40" autocomplete="off" spellcheck="false" aria-label="Container name" placeholder="Name"></div>
    <div class="hues" role="radiogroup" aria-label="Color">${Object.keys(COLORS)
      .map((c) => `<button type="button" role="radio" data-hue="${c}" aria-label="${c}" title="${c}">${dab(`var(--box-${c})`)}${I.check}</button>`)
      .join("")}</div>
    <p role="alert"></p>
    <div class="acts"><button type="button" class="erase">Delete</button><button type="button" class="cancel">Cancel</button><button class="save"></button></div></form>`);
  const one = (s) => form.querySelector(s),
    [who, input, hues, note, erase, save] = [".who .ic", "input", ".hues", "p", ".erase", ".save"].map(one);
  const paint = () => {
    who.innerHTML = dab(`var(--box-${color})`);
    for (const b of hues.children) {
      const on = b.dataset.hue === color;
      b.setAttribute("aria-checked", on);
      b.tabIndex = on ? 0 : -1;
    }
  };
  input.value = name;
  save.textContent = id ? "Save" : "Create";
  erase.hidden = !id || id === 1;
  input.oninput = () => (save.disabled = !erasing && !input.value.trim());
  input.oninput();
  paint();
  hues.onclick = (e) => {
    const b = e.target.closest("[data-hue]");
    if (!b) return;
    color = b.dataset.hue;
    paint();
  };
  hues.onkeydown = (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      return form.requestSubmit();
    }
    if (!e.key.startsWith("Arrow")) return;
    e.preventDefault();
    const all = [...hues.children],
      at = all.findIndex((b) => b.dataset.hue === color),
      next = all[(at + (/Right|Down/.test(e.key) ? 1 : -1) + all.length) % all.length];
    color = next.dataset.hue;
    paint();
    next.focus();
  };
  erase.onclick = () => {
    erasing = true;
    form.classList.add("erasing");
    note.textContent = `Delete “${name}”? This closes its tabs and erases its sign-ins, site data, imported history and saved passwords.`;
    save.textContent = "Delete container";
    save.disabled = false;
    sharpen(note);
    one(".cancel").focus();
  };
  one(".cancel").onclick = () => close();
  form.onsubmit = (e) => {
    e.preventDefault();
    const value = input.value.trim();
    if (!erasing && !value) return;
    close(erasing ? { deleteContainer: id } : id ? { editContainer: [id, value, color] } : { addWorkspace: [value, color] });
  };
  return form;
}

/* ---------- the menu ---------- */
// What lies under an open slab goes a little out of focus and away.
const hushed = {};
function hush(who, t) {
  hushed[who] = t;
  const most = Math.max(...Object.values(hushed));
  put($("scroll"), { filter: most ? `blur(${(2.4 * most).toFixed(2)}px)` : "", opacity: 1 - 0.5 * most });
}
/* The panel is cut to the label it came from and opens from there, so there is
   never a second surface that appears out of nowhere. "New container" does the
   same inside the panel: its row travels to the top and the form unfolds below. */
const containers = (() => {
  const PAD = 6,
    ROW = 36,
    n = el(
      `<div class="drop"><div class="slab"></div><div class="panel"><div class="ls" role="listbox" id="boxes" aria-label="Containers"><i class="hl" aria-hidden="true"></i></div><div class="fm" inert><button type="button" class="cap"></button><div class="rest"></div></div><div class="seed" aria-hidden="true"></div></div></div>`,
    ),
    [slab, panel] = n.children,
    [ls, fm, seed] = panel.children,
    [cap, rest] = fm.children,
    hl = S(0, (y) => put(ls.firstChild, { transform: `translateY(${y.toFixed(2)}px)` }));
  let rows = [],
    items = [],
    act = 0,
    from = { x: 0, y: 0, w: 100, h: ROW },
    size = { w: 232, list: 0, form: 0 },
    seat = { x: 0, y: 0 }, // the row that holds the name from the label
    spot,
    capAt = 0,
    writing = false,
    typed = "",
    tt;
  const draw = batch(() => {
    const v = p.value,
      f = morph.value,
      t = clamp(v),
      // The row sits inside six pixels of padding and a one-pixel border.
      radius = mix(8, 8 + PAD + 1, t).toFixed(1) + "px",
      tall = mix(size.list, size.form, f),
      full = Math.max(size.list, size.form);
    put(n, { visibility: v > 0.004 ? "visible" : "hidden" });
    if (v <= 0.004) {
      if (!floating) hush("boxes", 0);
      else if (state?.menu && !state.menu.about && !state.menu.downloads) underlay(0, 0, 0, 0, 0, 0);
      return;
    }
    const cut = [
      mix(from.y, 0, t),
      mix(size.w - from.x - from.w, 0, t),
      full - mix(from.y + from.h, tall, t),
      mix(from.x, 0, t),
    ];
    if (!floating) hush("boxes", t);
    put(slab, {
      transform: at2(cut[3], cut[0]),
      width: Math.max(0, size.w - cut[1] - cut[3]) + "px",
      height: Math.max(0, full - cut[0] - cut[2]) + "px",
      borderRadius: radius,
    });
    if (floating) {
      const w = size.w - cut[1] - cut[3], h = full - cut[0] - cut[2];
      underlay(6 + cut[3], 2 + cut[0], Math.max(0, w), Math.max(0, h), parseFloat(radius), clamp(reduced() ? t : t * 6));
    }
    slab.style.setProperty("--on", reduced() ? t : clamp(t * 6).toFixed(3));
    put(panel, {
      height: full + "px",
      clipPath: `inset(${cut.map((c) => Math.max(0, c).toFixed(2) + "px").join(" ")} round ${radius})`,
      opacity: reduced() ? t : clamp(t * 6),
    });
    // The name travels between the label and its row. It is never there twice.
    const home = floating ? { x: from.x - 3, y: from.y } : { x: from.x, y: from.y + 6 };
    put(seed, {
      transform: `${at2(mix(home.x, seat.x, t), mix(home.y, seat.y, t))} scale(${(floating ? 1 : mix(0.86, 1, t)).toFixed(4)})`,
      visibility: t < 1 ? "" : "hidden",
    });
    rows.forEach((r, i) => {
      const o = i === seat.i ? (t < 1 ? 0 : 1) : clamp(t * 2.2 - 0.7 - Math.min(Math.abs(i - seat.i), 8) * 0.09);
      put(r, {
        opacity: o * clamp(1 - f * 2.4),
        filter: o > 0 && o < 1 ? `blur(${((1 - o) * 6).toFixed(1)}px)` : "",
        transform: o < 1 ? `translateY(${((o - 1) * 8).toFixed(2)}px)` : "",
      });
    });
    put(ls.firstChild, { opacity: clamp(t * 2 - 0.8) });
    put(ls, { filter: f && f < 1 ? `blur(${(f * 5).toFixed(1)}px)` : "", visibility: f > 0.6 ? "hidden" : "" });
    put(fm, { visibility: writing || f > 0.004 ? "" : "hidden" });
    put(cap, { transform: at2(0, mix(capAt, 0, f)) });
    put(rest, { opacity: clamp(f * 2 - 1) * t, transform: at2(0, mix(capAt, 0, f)) }); // it hangs from its heading
    const turn = cap.firstChild;
    if (turn?.dataset.i === "plus") put(turn, { transform: `rotate(${(45 * f).toFixed(1)}deg)` });
  });
  const p = S(0, draw, "ratio"),
    morph = floeCurve.make(0, draw);

  function measure() {
    // Placed first: before that the panel is only as wide as its words.
    if (floating) put(n, { left: "6px", right: "6px" });
    else put(n, { left: "12px", right: "12px" });
    size = { w: panel.offsetWidth, list: ls.offsetHeight + PAD * 2 + 2, form: writing ? fm.offsetHeight + PAD * 2 + 2 : size.form };
    const bottom = innerHeight - 10;
    if (floating) {
      from = { x: state.menu.x - 6, y: 2, w: state.menu.width, h: ROW };
      put(n, { top: "2px" });
    } else {
      const side = sidebar.getBoundingClientRect(),
        r = (spot ||= space.getBoundingClientRect()),
        y = r.y - side.y,
        top = clamp(y, 8, Math.max(8, bottom - Math.max(size.list, size.form)));
      from = { x: 0, y: y - top, w: r.width, h: r.height };
      put(n, { top: top + "px" });
    }
    ls.style.maxHeight = Math.max(80, innerHeight - 40) + "px";
  }
  const d = {
    n,
    p,
    on: false,
    done: Promise.resolve(true),
    move(i, jump) {
      act = clamp(i, 0, rows.length - 1);
      const r = rows[act];
      space.setAttribute("aria-activedescendant", r.id);
      jump ? hl.set(r.offsetTop) : hl.to(r.offsetTop, "press");
      if (d.on) r.scrollIntoView({ block: "nearest" });
    },
    open(write) {
      if (d.on) return;
      d.on = true;
      if (!floating) updateWidth();
      items = state.spaces.map((s) => ({ v: s[0], item: s, html: boxName(s) + I.check }));
      if (state.containers) items.push({ v: "new", html: I.plus + "<span>New container</span>" });
      ls.replaceChildren(
        ls.firstChild,
        ...items.map((x, i) =>
          el(
            `<div class="o${x.v === "new" ? " sep" : ""}" role="option" id="box-${i}" aria-selected="${x.v === state.current}">${x.html}</div>`,
          ),
        ),
      );
      rows = [...ls.querySelectorAll(".o")];
      seed.innerHTML = boxName(state.spaces.find((s) => s[0] === state.current));
      writing = false;
      fm.inert = true;
      ls.inert = false;
      morph.set(0);
      spot = null;
      measure();
      sit(items.findIndex((x) => x.v === state.current));
      space.setAttribute("aria-expanded", true);
      d.move(Math.max(0, items.findIndex((x) => x.v === state.current)), true);
      if (write && state.containers) d.write();
      d.done = p.to(1, "unfold");
    },
    // Turn the row into the form for a new container, or for the one it names.
    write(item) {
      const row = rows[items.findIndex((x) => (item ? x.v === item[0] : x.v === "new"))];
      capAt = row.offsetTop;
      cap.innerHTML = item ? boxName(item) : glyph("plus").outerHTML + "<span>New container</span>";
      cap.title = "Back";
      rest.replaceChildren(
        boxForm(item, (action) => {
          if (action) return finishMenu(action);
          d.back();
        }),
      );
      writing = true;
      fm.inert = false;
      ls.inert = true;
      measure();
      morph.to(1, 300);
      put(fm, { visibility: "" }); // a hidden field cannot take the keyboard
      rest.querySelector("input").focus({ preventScroll: true });
      rest.querySelector("input").select();
      draw();
    },
    back() {
      if (!writing) return d.close();
      writing = false;
      fm.inert = true;
      ls.inert = false;
      morph.to(0, 240);
      space.focus({ preventScroll: true });
    },
    close() {
      if (!d.on) return;
      d.on = false;
      space.setAttribute("aria-expanded", false);
      space.removeAttribute("aria-activedescendant");
      if (n.contains(document.activeElement)) document.activeElement.blur();
      fm.inert = true;
      d.done = p.to(0, "fold");
      if (floating) queueMicrotask(() => finish()); // a pick in this turn goes first
      else updateWidth();
    },
    reset() {
      d.on = false;
      p.set(0);
      morph.set(0);
    },
    take() {
      const { v } = items[act];
      if (v === "new") return d.write();
      for (const r of rows) r.setAttribute("aria-selected", r === rows[act]);
      // The row that was picked goes back to be the label.
      seed.innerHTML = boxName(items[act].item);
      sit(act);
      finishMenu(v === state.current ? null : { workspace: v });
    },
  };
  function sit(i) {
    const r = rows[Math.max(0, i)];
    seat = { i: Math.max(0, i), x: 7, y: 7 + r.offsetTop - ls.scrollTop };
  }
  function finishMenu(action) {
    if (floating) {
      d.close();
      finish(action || "dismiss");
    } else {
      d.close();
      if (action) send(action);
    }
  }
  cap.onclick = () => d.back();
  space.setAttribute("aria-controls", "boxes");
  space.addEventListener("click", () => (d.on ? d.close() : d.open()));
  space.addEventListener("keydown", (e) => {
    const k = e.key;
    if (!d.on) {
      if (k === "ArrowDown" || k === "ArrowUp") {
        e.preventDefault();
        d.open();
      }
      return;
    }
    const step = { ArrowDown: 1, ArrowUp: -1 }[k];
    if (step) d.move((act + step + rows.length) % rows.length);
    else if (k === "Home" || k === "End") d.move(k === "Home" ? 0 : rows.length - 1);
    else if (k === "Enter" || k === " ") d.take();
    else if (k === "Escape") {
      e.stopPropagation();
      d.close();
    } else if (k === "Tab") return d.close();
    else if (k.length === 1) {
      typed += k.toLowerCase();
      clearTimeout(tt);
      tt = setTimeout(() => (typed = ""), 600);
      const i = rows.findIndex((r) => r.textContent.trim().toLowerCase().startsWith(typed));
      if (i >= 0) d.move(i);
    } else return;
    e.preventDefault();
  });
  fm.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    e.stopPropagation();
    d.back();
  });
  const rowAt = (e) => rows.indexOf(e.target.closest(".o"));
  ls.addEventListener("pointermove", (e) => {
    const i = rowAt(e);
    if (i >= 0 && i !== act) d.move(i);
  });
  ls.addEventListener("pointerdown", (e) => e.preventDefault());
  ls.addEventListener("click", (e) => {
    if ((act = rowAt(e)) >= 0) d.take();
    else act = 0;
  });
  ls.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    const item = items[rowAt(e)]?.item;
    if (item && state.containers) d.write(item);
  });
  document.addEventListener("pointerdown", (e) => {
    if (d.on && !n.contains(e.target) && !space.contains(e.target)) d.close();
  });
  ice(slab, { lens: false, touch: false });
  p.set(0);
  return d;
})();
sidebar.append(containers.n);

// In the top bar the pages are right below, so the menu needs a view of its own.
function openTopMenu(create = false) {
  const r = dock.querySelector("[aria-pressed=true]").getBoundingClientRect();
  send({ containerMenu: { x: Math.round(r.x), width: Math.round(r.width), create } });
}
// "New container" from anywhere else opens the form where containers live.
window.editContainer = () => {
  if (!state.containers) return;
  if (views.some((v) => v.kind === "settings" && !v.leaving)) {
    settingsPart("boxes");
    const row = settings.querySelector('[data-box=""]');
    openRow(row, true);
  } else if (TOP()) openTopMenu(true);
  else {
    hovering = true;
    updateWidth();
    containers.open(true);
  }
};

/* ---------- the switcher in the top bar ---------- */
/* Every container is a drop of its color. The one in use shows its name, and one
   highlight slides between them. `swipe` counts containers in thousandths, and
   everything is drawn from it: highlight, names and the strips of tabs. */
const UNITS = 1000;
let plates = [],
  asked = null, // a container this window switched to, until the host confirms it
  held = false; // fingers are on it
const swipe = (() => {
  const draw = () => {
      tabDirty = true;
      drawLater();
    },
    spring = S(0, draw), // carries the speed of the fingers on
    curve = floeCurve.make(0, draw); // a step from rest: slow in, slow out
  let now = spring;
  return {
    get value() { return now.value; },
    get target() { return now.target; },
    get velocity() { return now === curve ? +curve.moving : spring.velocity; },
    set(v) {
      curve.set(v);
      spring.set(v);
      now = spring;
    },
    to(v, token, speed) {
      if (now === curve ? speed === undefined : token === "pane" && still(spring)) {
        if (now !== curve) curve.set(spring.value);
        now = curve;
        return curve.to(v, floeCurve.MS.page);
      }
      if (now === curve) this.set(curve.value);
      return spring.to(v, token, speed);
    },
  };
})();
const boxAt = () => state.spaces.findIndex((s) => s[0] === state.current);
const last = () => state.spaces.length - 1;
const pitch = () => clamp(200 / Math.max(1, last()), 16, 30);
const plateWidth = (i, near = 1) => mix(pitch(), 38 + (plates[i]?.wide || 0), near);
// Room the switcher takes when container i is in use.
const dockWidth = (i) => last() * pitch() + plateWidth(i);
const ruler = document.createElement("canvas").getContext("2d");
function showDock() {
  const cap = innerWidth < 640 ? 64 : 132;
  ruler.font = `600 14px ${getComputedStyle(root).getPropertyValue("--fu")}`;
  dock.replaceChildren(
    el('<i class="slide" aria-hidden="true"></i>'),
    ...state.spaces.map((s, i) => {
      const b = button("", () => (s[0] === state.current && !held ? openTopMenu() : goTo(i)));
      b.innerHTML = `${boxName(s)}`;
      b.dataset.at = i;
      return b;
    }),
  );
  plates = [...dock.querySelectorAll("button")].map((n) => {
    const label = n.lastChild;
    const wide = Math.min(cap, Math.ceil(ruler.measureText(label.textContent).width) + 2);
    label.style.width = wide + "px";
    return { n, label, wide };
  });
}
function drawDock() {
  const s = swipe.value / UNITS,
    end = last(),
    at = clamp(s, 0, end),
    a = Math.min(Math.floor(at), Math.max(0, end - 1)),
    t = at - a,
    over = s - at; // past the first or the last one
  let x = 0;
  const spots = plates.map(({ n, label }, i) => {
    const near = clamp(1 - Math.abs(at - i)),
      w = plateWidth(i, near),
      spot = { x, w };
    put(n, { transform: at2(x, 0), width: w.toFixed(2) + "px" });
    put(label, { opacity: clamp(near * 2.2 - 1.2), filter: near && near < 1 ? `blur(${((1 - near) * 3).toFixed(1)}px)` : "" });
    x += w;
    return spot;
  });
  put(dock, { width: x.toFixed(2) + "px" });
  if (!spots.length) return;
  const p = spots[a],
    q = spots[Math.min(a + 1, end)],
    squeeze = Math.min(14, Math.abs(over) * 60);
  put(dock.firstChild, {
    transform: at2(mix(p.x, q.x, t) + (over > 0 ? squeeze : 0), 0),
    width: (mix(p.w, q.w, t) - squeeze).toFixed(2) + "px",
  });
}
function goTo(i, speed) {
  const to = clamp(i, 0, last()),
    id = state.spaces[to][0];
  // Nothing beyond the ends. A key press there nudges the strip and lets go.
  if (to !== i && speed === undefined) speed = Math.sign(i - to) * 1600;
  if (across()) swipe.to(to * UNITS, speed === undefined ? "pane" : "snap", speed);
  if (id !== (asked ?? state.current)) {
    asked = id;
    send({ workspace: id });
  }
}
// Follow the host. A switch that this window asked for is already on its way.
let dockKey = "";
function syncDock(first) {
  if (!TOP()) return;
  const key = JSON.stringify([state.spaces.map((s) => s.slice(0, 3)), innerWidth < 640, prefs.font, document.fonts.size]);
  if (key !== dockKey) {
    dockKey = key;
    showDock();
  }
  if (asked !== null && asked !== state.current) return;
  asked = null;
  const goal = boxAt() * UNITS;
  plates.forEach(({ n }, i) => {
    const on = i * UNITS === goal,
      name = state.spaces[i][1];
    n.setAttribute("aria-pressed", on);
    n.setAttribute("aria-label", on ? `Container, ${name}` : `Switch to ${name}`);
    n.title = on ? "Containers" : name;
    n.tabIndex = on ? 0 : -1;
  });
  if (first || !across()) swipe.set(goal);
  else if (!held && swipe.target !== goal) swipe.to(goal, "pane");
}

/* ---------- swiping ---------- */
// The strip follows the fingers one to one and gives way softly past the ends.
let raw = 0,
  origin = 0; // where the strip was when the fingers took it, maybe on its way
function take() {
  held = true;
  raw = origin = swipe.value;
  measureTabs();
}
function pull(d) {
  raw += d;
  const end = last() * UNITS,
    inside = clamp(raw, 0, end);
  swipe.set(reduced() ? inside : inside + floeMotion.rubber(raw - inside, 420));
}
function letGo(from, speed) {
  held = false;
  const far = raw - origin,
    flick = Math.abs(speed) > 700 && Math.sign(speed) === Math.sign(far),
    step = Math.abs(far) > 420 ? Math.round(far / UNITS) || Math.sign(far) : flick || Math.abs(far) > 200 ? Math.sign(far) : 0,
    to = clamp(from + step, 0, last()),
    rest = to * UNITS - raw;
  // `snap` passes its goal when it arrives faster than 22 times what is left.
  // Between containers that would show as a bounce.
  if (rest && Math.sign(speed) === Math.sign(rest)) speed = Math.sign(rest) * Math.min(Math.abs(speed), Math.abs(rest) * 22);
  goTo(to, clamp(speed, -6000, 6000));
  return step;
}
const wheel = { on: false, spent: false, from: 0, peak: 0, top: 0, low: 0, since: 0, size: 0, speed: 0, t: 0, idle: 0 };
function wheelEnd() {
  clearTimeout(wheel.idle);
  if (wheel.on) {
    wheel.on = false;
    // Without a step the fingers may only have paused, and what comes counts.
    if (letGo(wheel.from, wheel.speed)) spend();
  }
}
// This stroke has switched. What is left of it is only momentum.
function spend() {
  Object.assign(wheel, { spent: true, top: wheel.peak, low: wheel.size, since: wheel.t });
  wheel.idle = setTimeout(() => (wheel.spent = false), 600);
}
function onWheel(e) {
  if (state.mac && (e.deltaX || e.deltaMode === 0)) return; // AppKit owns precise horizontal gestures.
  if (last() < 1 || drag || naming) return;
  const upright = Math.abs(e.deltaY) > Math.abs(e.deltaX) && !e.shiftKey,
    d = upright ? 0 : e.deltaX || e.deltaY;
  if (upright) {
    // A plain mouse wheel over the switcher steps through it.
    if (!e.target.closest("#dock") || wheel.spent) return;
    e.preventDefault();
    wheel.spent = true;
    setTimeout(() => (wheel.spent = false), 180);
    return goTo(Math.round(swipe.target / UNITS) + Math.sign(e.deltaY));
  }
  if (!d) return;
  // More tabs than fit scroll first.
  const strip = $("scroll"),
    left = strip.scrollWidth - strip.clientWidth - strip.scrollLeft;
  if (!wheel.on && !wheel.spent && e.target.closest("#scroll") && (d > 0 ? left > 1 : strip.scrollLeft > 1)) return;
  e.preventDefault();
  const now = e.timeStamp,
    size = Math.abs(d);
  clearTimeout(wheel.idle);
  // What is left of a flick after it has switched is only momentum.
  if (wheel.spent) {
    // It may still grow for a while, and a busy page gets it with gaps. A new
    // stroke picks up again after the last had clearly faded, and not right
    // away. After a gap it only has to be more than what was left.
    wheel.top = Math.max(wheel.top, size);
    const { top, low } = wheel,
      again =
        now - wheel.t > 85
          ? size > low + 2 || size >= top * 0.5
          : low < top * 0.5 && now - wheel.since > 180 && size > low * 1.7 + 6;
    wheel.low = Math.min(low, size);
    wheel.t = now;
    wheel.idle = setTimeout(() => (wheel.spent = false), 600);
    if (!again) return;
    clearTimeout(wheel.idle);
    wheel.spent = false;
  }
  if (!wheel.on) {
    Object.assign(wheel, { on: true, from: clamp(Math.round(swipe.target / UNITS), 0, last()), peak: 0, speed: 0, t: now - 16 });
    take();
  }
  const units = (d / Math.max(240, strip.parentNode.clientWidth)) * UNITS,
    dt = Math.max(4, now - wheel.t);
  wheel.speed = mix(wheel.speed, (units / dt) * 1000, 0.4);
  wheel.t = now;
  wheel.size = size;
  wheel.peak = Math.max(wheel.peak, size);
  pull(units);
  const far = Math.abs(raw - origin);
  // The fingers have left, or the next container already fills most of the bar.
  if ((size < wheel.peak * 0.55 && far > 40) || far > 620) {
    wheel.on = false;
    spend();
    letGo(wheel.from, wheel.speed);
  } else wheel.idle = setTimeout(wheelEnd, 90);
}
// Only the top bar swipes. The list at the side scrolls without waiting for this.
const swipes = (on) => (on ? sidebar.addEventListener : sidebar.removeEventListener).call(sidebar, "wheel", onWheel, { passive: false });

/* One finished stroke on a Mac trackpad. The host leaves momentum out. No hand
   makes two strokes within STROKE ms, so a second one there is an echo. At the
   side nothing moves until the host has switched: `renderTabs` then slides both
   lists at once. */
const STROKE = 120;
let stroke = -Infinity;
window.containerStep = (step) => {
  if (!state || state.setup || state.menu || containers.on || menus.on || naming || tileDrag || mode || drag || held || last() < 1) return;
  const now = performance.now();
  if (now - stroke < STROKE) return;
  // A quick second stroke counts from where the first one is going.
  const going = state.spaces.findIndex((s) => s[0] === asked),
    next = (going < 0 ? boxAt() : going) + step;
  if (next < 0 || next > last()) return;
  stroke = now;
  goTo(next);
};
// With a mouse or a finger, the highlight itself can be dragged.
let grab = null;
dock.onpointerdown = (e) => {
  if (e.button || last() < 1) return;
  grab = { id: e.pointerId, x: e.clientX, from: Math.round(swipe.target / UNITS), trail: [], moved: false };
};
dock.onpointermove = (e) => {
  if (!grab || grab.id !== e.pointerId) return;
  const dx = e.clientX - grab.x;
  if (!grab.moved) {
    if (Math.abs(dx) < 5) return;
    grab.moved = true;
    grab.last = e.clientX;
    take();
    dock.setPointerCapture(e.pointerId);
  }
  pull(((e.clientX - grab.last) / Math.max(24, pitch() * 1.6)) * UNITS);
  grab.last = e.clientX;
  grab.trail.push({ t: e.timeStamp, x: raw, y: 0 });
  while (e.timeStamp - grab.trail[0].t > 80) grab.trail.shift();
};
dock.onpointerup = dock.onpointercancel = (e) => {
  if (!grab || grab.id !== e.pointerId) return;
  const { moved, from, trail } = grab;
  grab = null;
  if (!moved) return;
  dock.addEventListener("click", (ev) => ev.stopImmediatePropagation(), { once: true, capture: true });
  letGo(from, release({ trail })[0]);
};
dock.onkeydown = (e) => {
  const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
  if (step) {
    e.preventDefault();
    const at = Math.round(swipe.target / UNITS) + step;
    goTo(at);
    plates[clamp(at, 0, last())].n.focus();
  } else if (e.key === "ArrowDown") {
    e.preventDefault();
    openTopMenu();
  }
};

/* The neighbours' tabs, drawn only while something moves. They are pictures of
   strips. The real one takes over in the same place once the host has switched. */
const strips = new Map();
function drawSwipe() {
  if (!across() || !plates.length) {
    if (strips.size) clearStrips();
    put($("scroll"), { transform: "" });
    return;
  }
  drawDock();
  const s = swipe.value / UNITS,
    mine = boxAt(),
    wide = lane.clientWidth + 12,
    moving = held || !still(swipe) || mine !== s;
  lane.classList.toggle("swiping", moving);
  const off = moving ? (mine - s) * wide : 0;
  put($("scroll"), { transform: off ? at2(off, 0) : "" });
  if (!moving) return clearStrips();
  const want = new Set();
  for (const i of [Math.floor(s), Math.ceil(s)]) {
    if (i === mine || !state.spaces[i]) continue;
    const id = state.spaces[i][0];
    want.add(id);
    if (!strips.has(id)) {
      const near = state.near.find((n) => n[0] === id);
      if (!near) continue;
      const strip = stripOf(near, i);
      strips.set(id, strip);
      lane.append(strip);
    }
    put(strips.get(id), { transform: at2((i - s) * wide, 0) });
  }
  for (const [id, n] of strips)
    if (!want.has(id)) {
      n.remove();
      strips.delete(id);
    }
  return off;
}
function clearStrips() {
  for (const n of strips.values()) n.remove();
  strips.clear();
}

let currentSpaces = "",
  marked = "";
function showContainers(first) {
  const item = state.spaces.find((s) => s[0] === state.current);
  root.style.setProperty("--container", `var(--box-${item[2]})`);
  syncDock(first);
  showBoxes();
  const key = JSON.stringify([state.current, state.spaces.map((s) => s.slice(0, 3))]);
  if (currentSpaces === key) return;
  const named = currentSpaces && space.textContent !== item[1];
  currentSpaces = key;
  space.innerHTML = dab("var(--container)") + text("span", item[1]).outerHTML + I.chev;
  // The dots stay, so the long one can shrink while the next one grows.
  const spaces = JSON.stringify(state.spaces.map((s) => s.slice(0, 3)));
  if (spaces !== marked) {
    marked = spaces;
    $("marks").replaceChildren(
      ...state.spaces.map(([id, name, color]) => {
        const b = button(name, () => send({ workspace: id }));
        b.style.setProperty("--dot", `var(--box-${color})`);
        return b;
      }),
    );
  }
  state.spaces.forEach(([id], i) => $("marks").children[i].setAttribute("aria-pressed", id === state.current));
  space.title = "Container, " + item[1];
  space.setAttribute("aria-label", space.title);
  if (named) sharpen(space.querySelector("span"), 1);
}
