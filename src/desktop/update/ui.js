/* A newer floe. The button is the last thing in the sidebar and only there when it can
   do something. Above it a card says so once for each version, and later that the
   update is done. Both lie beside the pages and never over one: with the sidebar
   away, the card waits for it, or for a new tab with room in its corner.

   The host decides everything. What is sent from here names no version and no file. */
const update = (() => {
  const TALL = 44, // the button
    GAP = 8,
    RISE = 280,
    SOFT = 28; // where the dots of a download thin out
  const ask = (action) => () => send({ update: action });
  const WHY = {
    offline: "GitHub couldn’t be reached.",
    nothing: "It has no file for this computer.",
    elsewhere: "The download led somewhere unknown.",
    unsigned: "The release isn’t signed by floe.",
    malformed: "The release can’t be read.",
    expired: "This release has expired.",
    older: "It isn’t newer than this one.",
    mismatch: "The file isn’t the one that was signed.",
    publisher: "The app isn’t signed by floe’s developer.",
    notarization: "Apple hasn’t notarized the app.",
    place: navigator.platform.includes("Mac") ? "Move floe to Applications first." : "This copy can’t replace itself.",
    storage: "There’s no room, or no access to the disk.",
    install: "The new version couldn’t be put in place.",
  };
  const SAFE = "Your tabs are safe.";
  // What the button says in each state, and what the menu and the palette call it.
  const SAYS = {
    available: ["Update floe", "Update now", "download"],
    downloading: ["Downloading", "", "download"],
    checking: ["Checking", "", "shield-check"],
    ready: ["Restart to update", "Restart to update", "refresh-cw"],
    failed: ["Update failed · Retry", "Retry update", "triangle-alert"],
  };
  const now = () => state?.update || { phase: "idle" };
  // Rows for the context menu, in the same words everywhere.
  function picks() {
    const { phase, later } = now(),
      say = SAYS[phase]?.[1];
    if (!SAYS[phase]) return [];
    return [
      ...(say ? [{ say, icon: SAYS[phase][2], act: { update: "press" } }] : []),
      ...(later ? [] : [{ say: "Install on next launch", icon: "history", act: { update: "nextLaunch" } }]),
      { say: "What’s new", icon: "external-link", act: { update: "notes" }, apart: true },
    ];
  }
  function commands() {
    const rows = picks().map(({ say, act }) => [say === "What’s new" ? "What’s new in floe " + now().version : say, act]);
    return rows.length ? rows : [["Check for updates", { update: "menu" }]];
  }
  if (floating) return { picks, commands, show() {}, place() {} };

  /* ---------- the button ---------- */
  const box = el(`<section id="update" aria-label="Update" hidden>
      <div class="part said"></div>
      <div class="part does"><button type="button">
        <span class="sea" aria-hidden="true"></span><span class="pale" aria-hidden="true"></span>
        <span class="face"><span class="ic"></span><b></b><span class="tail"></span></span>
        <span class="why"></span>
      </button></div>
    </section>`),
    [said, does] = box.children,
    go = does.firstElementChild,
    [sea, pale, face, why] = go.children,
    [icon, label, tail] = face.children,
    corner = el('<div id="update-corner"></div>'),
    // Heard, not seen. Only a new state is worth a word, never a percentage.
    voice = el('<div id="update-voice" role="status"></div>');
  sidebar.append(box);
  document.body.append(corner, voice);
  let phase = "idle",
    waits = false,
    wide = 0,
    water, // the canvas of a download
    edge = 0;
  // How much of the button is there, and how tall it is.
  const here = floeCurve.make(0, drawDoes),
    tall = floeCurve.make(TALL, drawDoes);
  function drawDoes() {
    const o = here.value;
    // Away is away, also for the pointer and for Tab.
    put(does, { display: o || here.target ? "" : "none", height: TOP() ? "" : o * (tall.value + GAP) + "px", opacity: o });
    put(go, { height: TOP() ? "" : tall.value + "px", transform: o < 1 ? `translateY(${((1 - o) * 6).toFixed(2)}px)` : "" });
  }
  drawDoes();
  const wave = floeCurve.make(0, (part) => {
    if (!water) return;
    const x = part * (wide + SOFT) - SOFT,
      much = (at) => 0.5 * clamp(1 - (at - x) / SOFT);
    dither.fill(water, much, Math.min(x, edge) - 2, Math.max(x, edge) + SOFT + 2);
    edge = x;
  });
  function pour(part) {
    const w = go.clientWidth;
    if (!w) return;
    if (!water || w !== wide) {
      wide = w;
      water = dither.canvas("water", w, 60, "#D9E9E8");
      sea.replaceChildren(water);
      edge = -SOFT;
      wave.set(wave.value);
      dither.fill(water, (at) => 0.5 * clamp(1 - (at - edge) / SOFT));
    }
    wave.to(part, 200);
  }
  function fade(node) {
    if (reduced()) node.animate({ opacity: [0, 1] }, { duration: 120 });
  }

  go.onclick = () => {
    if (now().reason === "place" && !state.mac) send({ update: "notes" });
    else send({ update: "press" });
  };
  function draw() {
    const next = now(),
      old = phase,
      on = !!SAYS[next.phase] && !state.setup;
    phase = next.phase;
    if (!on) {
      if (here.target) here.to(0, floeCurve.MS.quick).then((done) => done && !SAYS[phase] && place());
      return;
    }
    const later = next.later && phase === "ready",
      failed = phase === "failed",
      byHand = failed && next.reason === "place" && !state.mac,
      words = later ? "Installs on next launch" : byHand ? "Update by hand" : SAYS[phase][0],
      percent = Math.floor(clamp(next.part || 0) * 100) + "%",
      busy = phase === "downloading" || phase === "checking",
      reason = failed ? `${WHY[next.reason] || "Something went wrong."} ${SAFE}` : "";
    box.hidden = false;
    go.dataset.phase = phase;
    if (phase !== old || !icon.firstChild) icon.replaceChildren(glyph(SAYS[phase][2]));
    reword(label, words);
    const end = phase === "downloading" ? percent : failed ? "" : "v" + next.version;
    // Numbers that count do not fade into each other.
    if (phase === old) tail.textContent = end;
    else reword(tail, end);
    if (failed) why.textContent = reason;
    go.title = { available: `Update to floe ${next.version}`, ready: later ? "Or restart now" : "Your tabs come back" }[phase] || words;
    go.setAttribute("aria-label", `${words}${busy || later || failed ? "" : `, floe ${next.version}`}${reason && ". " + reason}`);
    go.setAttribute("aria-disabled", busy);
    if (!here.target) {
      here.to(1, RISE);
      fade(does);
    }
    // It grows upwards, because its lower edge is the one that stays.
    const high = failed && !TOP() ? why.offsetTop + why.offsetHeight + 11 : TALL;
    if (high !== tall.target) here.value < 1 ? tall.set(high) : tall.to(high, 240);
    if (busy) pour(phase === "checking" ? 1 : next.part || 0);
    else if (!failed && phase !== "ready") wave.set(0);
    if (phase !== old || later !== waits) {
      waits = later;
      voice.textContent = {
        available: `floe ${next.version} is available.`,
        downloading: `Downloading floe ${next.version}.`,
        checking: "",
        ready: later ? "The update installs on the next launch." : "The update is ready. Restart to update.",
        failed: `The update failed. ${reason}`,
      }[phase];
    }
  }

  /* ---------- the card ---------- */
  let card = null, // what is on it: a new version, or the one that runs now
    told = false;
  const open = floeCurve.make(0, drawSaid);
  function drawSaid() {
    const o = open.value,
      n = said.firstElementChild || corner.firstElementChild;
    if (!n) return;
    put(said, { height: n.parentNode === said ? o * (n.offsetHeight + GAP) + "px" : "0px" });
    put(n, { opacity: o, transform: o < 1 ? `translateY(${((1 - o) * 6).toFixed(2)}px)` : "" });
  }
  function make(kind, version) {
    const link = '<button type="button" class="news">What’s new</button>';
    const n = kind === "new"
      ? el(`<div class="update-card" role="group"><p><b></b> is ready</p><small>It takes a moment, and your tabs come back.</small>
          <div><button type="button" class="yes">Update now</button><button type="button" class="no">Later</button>${link}</div></div>`)
      : el(`<div class="update-card note" role="group"><p>Updated to <b></b> <i>·</i> ${link}</p><button type="button" class="no" aria-label="Dismiss" title="Dismiss"></button></div>`);
    n.querySelector("b").textContent = (kind === "new" ? "floe " : "v") + version;
    n.setAttribute("aria-label", kind === "new" ? "Update available" : "floe was updated");
    n.querySelector(".news").onclick = ask("notes");
    n.querySelector(".no").onclick = ask("later");
    if (kind === "new") n.querySelector(".yes").onclick = ask("press");
    else n.querySelector(".no").append(glyph("close"));
    return n;
  }
  function wanted() {
    const { prompt, version, updated, phase } = now();
    if (state.setup) return null;
    if (prompt && version) return ["new", version];
    return updated && phase === "idle" ? ["done", updated] : null;
  }
  // Where nothing but floe itself is drawn. A page would lie over the card.
  const bare = () => state.panes.length === 1 && active().url === "about:blank";
  /* Called with every change of the sidebar and of the panes. */
  function place() {
    if (!state) return;
    const want = wanted(),
      key = want && want.join(),
      n = said.firstElementChild || corner.firstElementChild;
    box.hidden = !SAYS[now().phase] && !here.value && !want && !open.value;
    if (!want) {
      if (n && open.target) {
        const held = n.contains(document.activeElement);
        open.to(0, floeCurve.MS.quick).then((done) => {
          if (!done) return;
          n.remove();
          card = null;
          place();
        });
        n.inert = true;
        if (held && !go.parentNode.hidden && here.target) go.focus({ preventScroll: true });
      }
      return;
    }
    const home = !TOP() && expanded() ? said : bare() ? corner : null;
    if (key !== card) {
      n?.remove();
      card = key;
      told = false;
      open.set(0);
      (home || said).append(make(...want));
    } else if (home && n.parentNode !== home) {
      home.append(n);
      open.set(0);
    }
    if (!home) return;
    if (!open.target) {
      const shown = home.firstElementChild;
      open.to(1, RISE);
      fade(shown);
    }
    // It counts once somebody could have read it.
    if (!told && want[0] === "new")
      requestAnimationFrame(() => {
        if (told || document.hidden || !home.firstElementChild?.offsetHeight) return;
        told = true;
        send({ update: "shown" });
      });
  }
  document.addEventListener("visibilitychange", place);
  function show() {
    draw();
    place();
  }
  window.receiveUpdate = (next) => {
    if (!state) return;
    state.update = next;
    show();
  };
  return { picks, commands, show, place };
})();
