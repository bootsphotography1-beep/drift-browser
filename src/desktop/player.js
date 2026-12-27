/* The mini player at the foot of the sidebar. It belongs to the tab that makes
   sound, in any container, and leaves with it. */
const player = (() => {
  const n = $("player"),
    body = n.querySelector(".in"),
    mark = n.querySelector(".mark"),
    label = n.querySelector(".label"),
    [jump, toggle, next, mute] = n.querySelectorAll("button"),
    GAP = 1200; // between two tracks a page is silent for a moment
  let now = null,
    later,
    slab; // laid when something plays for the first time
  toggle.append(glyph("pause"));
  mute.append(glyph("muted"));
  // A slab fades by --on, because a fading parent would hide its backdrop.
  const on = floeCurve.make(0, (o) => {
    put(n, { transform: o < 1 ? `translateY(${((1 - o) * 10).toFixed(2)}px)` : "" });
    put(body, { opacity: o });
    slab?.style.setProperty("--on", o.toFixed(3));
  });
  on.set(0);
  const say = (node, words) => {
    if (node.title === words) return;
    node.title = words;
    node.setAttribute("aria-label", words);
  };
  const press = (action) => () => now && send({ media: [now.id, action] });
  jump.onclick = () => now && send({ select: now.id });
  toggle.onclick = press("toggle");
  next.onclick = press("next");
  mute.onclick = press("mute");
  function hide() {
    clearTimeout(later);
    later = 0;
    now = null;
    n.inert = true;
    on.to(0, floeCurve.MS.hide).then((done) => {
      if (done && !now) n.hidden = true;
    });
  }
  function show(sound) {
    if (!sound) {
      if (!now) return;
      const open = state.tabs.some((t) => t.id === now.id);
      if (!open) hide();
      else later ||= setTimeout(hide, GAP);
      return;
    }
    clearTimeout(later);
    later = 0;
    now = sound;
    const title = sound.title || hostOf(sound.url);
    drawMark(mark, sound, false);
    if (label.textContent !== title) label.textContent = title;
    label.title = title;
    say(jump, "Go to " + title);
    say(toggle, sound.playing ? "Pause" : "Play");
    say(mute, sound.muted ? "Unmute" : "Mute");
    n.classList.toggle("playing", sound.playing);
    n.classList.toggle("muted", sound.muted);
    n.hidden = n.inert = false;
    if (!slab) {
      slab = ice(n, { band: 10, bend: 12 });
      slab.style.setProperty("--on", 0);
    }
    on.to(1, floeCurve.MS.row);
  }
  return { show };
})();
