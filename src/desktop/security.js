/* Settings, "How we secure your data". A request goes from a click to a website and
   back, in four steps. Every sentence describes something the code enforces, or says
   plainly what it cannot do. docs/architecture.md names the source of each claim, so
   change both together. */
const security = (() => {
  const MAC = navigator.platform.includes("Mac"),
    VAULT = MAC ? "Keychain" : "Windows Credential Manager";
  // Name on the diagram, time on stage in ms, title, what happens, and the facts.
  const STEPS = [
    ["You", 8000, "You click or type",
      "A request starts on your device. Suggestions in the address bar come from your own tabs and history, so what you type there is not sent until you open it.",
      [
        ["check", "No floe analytics", "floe does not collect or send usage data."],
        ["lock", "Websites are kept out", "A page cannot run floe’s own commands, or read your settings, history or list of downloads."],
      ]],
    ["floe", 10000, "Ads and trackers stop here",
      "With the blocker on, floe stops matching third-party requests before they leave your device. The page request goes over HTTPS wherever the site has it.",
      [
        ["shield-check", "Checked on your device", "The list comes with floe. No lookups or list downloads. Use the shield in the address bar to pause blocking for one site."],
        ["lock", "HTTPS first", "The web engine checks site certificates. A site that has no HTTPS opens without it, and the address bar says “Not secure”."],
        ["check", "Referrers between sites", "By default, another site can see which site sent you, without the page path or search terms. Pages can set their own policy."],
      ]],
    ["Encrypted", 11000, "It crosses the network, encrypted",
      "HTTPS uses TLS to encrypt the request and the reply while they travel, so someone listening on the same Wi-Fi cannot read them.",
      [
        ["lock", "Hidden on the way", "The page, the forms you fill in, passwords and cookies."],
        ["eye", "Still visible", "The name of the site can show in DNS lookups and in the start of the connection (SNI)."],
        ["globe", "The website reads what you send it", "Encryption protects the trip, not what a site does afterwards."],
      ]],
    ["Stored", 10000, "What stays is on your device",
      "The page opens, and floe keeps what it needs to bring you back.",
      [
        ["key-round", "Encrypted password vault", `Passwords you save or import go into a separate encrypted file. ${VAULT} holds its device key. Your device verifies each use.`],
        ["globe", "Sign-ins stay in their container", "Tabs share cookies and site data within a container. Sites decide how long sign-ins last. Temporary sign-ins can end when a tab unloads or floe quits."],
        ["hard-drive", "Local profile encryption", `XChaCha20-Poly1305 protects floe’s own history, tabs, pins, settings, download records and login index. ${VAULT} holds the key.`],
      ]],
  ];
  const LIMITS = [
    ["globe", "Your network can see where you go", "DNS and SNI can reveal the names of sites, and sites see your IP address. floe is not a VPN."],
    ["shield", "Some tracking still works", "Sites can track you directly. The list misses some trackers and exempts common sign-in services. Your browser may start a connection before a request is blocked."],
    ["hard-drive", "Protect your device account", "Anyone using your unlocked account can open floe. Downloads and the web engine’s separate history, cookies, caches and site data are outside profile encryption."],
    ["key-round", "Device checks apply inside floe", "On Windows, add a vault passphrase to protect the file from programs that can read your device key. Move earlier logins from the system store."],
    ["download", "Update checks", "On supported builds, floe checks GitHub soon after opening and every four hours. GitHub sees your IP address. Installation requires a signed release and your confirmation in a system dialog. Windows builds disable these checks by default."],
    ["settings-2", "The system makes requests of its own", MAC
      ? "macOS and its web engine connect for things like certificate checks. floe does not control those."
      : "Windows and its web engine connect for things like updates. floe turns SmartScreen off, so it does not warn you about known dangerous sites."],
  ];
  const fact = ([icon, name, more]) =>
    `<li><span class="ic">${glyph(icon).outerHTML}</span><span><b>${name}</b>${more}</span></li>`;
  const node = (i, inside) =>
    `<button type="button" role="tab" id="hop-${i}" class="hop h${i}" aria-controls="told-${i}" aria-selected="false" aria-label="Step ${i + 1}: ${STEPS[i][2]}" tabindex="-1"><span class="tag">${i === 2 ? glyph("lock").outerHTML : ""}${STEPS[i][0]}</span>${inside ? `<span class="node">${inside}</span>` : ""}</button>`;

  const part = settings.querySelector("[data-section=security]");
  part.querySelector("h2").textContent = "How we secure your data";
  part.append(
    ...el(`<div><p>What happens between your click and a website, and what floe does on the way.</p>
<div class="row protection">
  ${lineOf(glyph("shield-check").outerHTML, 'Ad &amp; tracker blocker<small></small>', '<i class="switch"></i>', false)}
</div>
<div class="row site-shield" hidden>
  ${lineOf(glyph("globe").outerHTML, "", "", false)}
</div>
<div class="journey">
  <div class="route">
    <span class="zone">Your device</span><span class="zone far">The internet</span>
    <i class="device"></i><i class="wire"></i><i class="bend"></i><i class="tunnel"></i>
    <span class="parcel" aria-hidden="true"><i></i>${glyph("lock").outerHTML}</span>
    <div role="tablist" aria-label="Steps of a request">
      ${node(0, glyph("mouse-pointer-click").outerHTML)}
      ${node(1, glyph("shield-check").outerHTML)}
      ${node(2, "")}
      ${node(3, glyph("hard-drive").outerHTML)}
    </div>
    <span class="hop site"><span class="tag">Website</span><span class="node">${glyph("globe").outerHTML}</span></span>
    <span class="intercept" aria-hidden="true"><i></i><b><span>Tracker </span>blocked</b>${glyph("x").outerHTML}</span>
    <span class="seen" data-at="1" aria-hidden="true">http${glyph("arrow-right").outerHTML}<b>https</b></span>
    <span class="seen" data-at="2" aria-hidden="true">${glyph("eye").outerHTML}<b>example.org</b>visible</span>
    <button type="button" class="pace"></button>
  </div>
  <div class="told">${STEPS.map(([, , title, text, facts], i) =>
    `<div role="tabpanel" id="told-${i}" aria-labelledby="hop-${i}"><h3>${title}</h3><p>${text}</p><ul>${facts.map(fact).join("")}</ul></div>`).join("")}</div>
</div>
<h3>What floe cannot hide</h3><ul>${LIMITS.map(fact).join("")}</ul></div>`).childNodes,
  );
  const journey = part.querySelector(".journey"),
    route = journey.querySelector(".route"),
    parcel = route.querySelector(".parcel"),
    pace = route.querySelector(".pace"),
    hops = [...route.querySelectorAll("[role=tab]")],
    panels = [...journey.querySelectorAll("[role=tabpanel]")];

  const master = part.querySelector(".protection .line"),
    local = part.querySelector(".site-shield .line"),
    shield = $("shield"),
    tally = master.querySelector("small");
  master.setAttribute("role", "switch");
  master.setAttribute("aria-label", "Ad & tracker blocker");
  master.onclick = () => send({ blocking: !state.shield.enabled });
  local.onclick = shield.onclick = () => {
    if (active().coming) return;
    const { target, host, paused } = state.shield;
    send({ pauseSite: [target, host, !paused] });
  };
  function update({ host, target, enabled, paused, exempt, count, updating }) {
    const shown = [state.active, target, host, enabled, paused, exempt, updating].join("/");
    if (master.dataset.shown === shown) {
      showCount(count);
      return;
    }
    master.dataset.shown = shown;
    journey.classList.toggle("unfiltered", !enabled);
    const heading = enabled ? STEPS[1][2] : "The blocker is off";
    panels[1].querySelector("h3").textContent = heading;
    hops[1].setAttribute("aria-label", "Step 2: " + heading);
    master.disabled = updating;
    master.setAttribute("aria-checked", enabled);
    const inSettings = target !== state.active;
    local.parentNode.hidden = !inSettings || !host;
    shield.hidden = inSettings || !host;
    local.disabled = !enabled || exempt || updating;
    local.querySelector(".name").textContent = host || "";
    local.querySelector(".value").textContent = exempt ? "Sign-in service" : !enabled ? "Off" : paused ? "Resume blocking" : "Pause blocking";
    shield.disabled = !enabled || exempt || updating;
    const on = enabled && !paused && !exempt;
    const title = !enabled ? "Blocker off in Settings" : exempt ? "Sign-in service exempt" :
      `${paused ? "Resume" : "Pause"} blocking on ${host}`;
    local.title = title;
    shield.setAttribute("aria-checked", on);
    shield.setAttribute("aria-label", shield.disabled ? title : "Block ads and trackers on " + host);
    shield.dataset.action = title;
    const mark = on ? "shield-check" : "shield";
    if (shield.firstChild.dataset.i !== mark) {
      shield.querySelector("svg")?.remove();
      shield.prepend(glyph(mark));
    }
    showCount(count);
  }
  function showCount(count) {
    const text = count.toLocaleString() + " blocked this session";
    if (tally.textContent !== text) tally.textContent = text;
    const title = shield.dataset.action + " · " + text;
    if (shield.title !== title) shield.title = title;
    const short = shield.getAttribute("aria-checked") === "true" ? (count > 999 ? "999+" : String(count)) : "–";
    if (shield.lastChild.textContent !== short) shield.lastChild.textContent = short;
  }
  // Native count changes should never rebuild the tab strip or page layout.
  window.blocked = (count) => {
    if (!state?.shield) return;
    state.shield.count = count;
    showCount(count);
  };

  /* ---------- the parcel ---------- */
  // Across in hundredths of the route, down in px from the middle of the tunnel. It
  // changes between open and sealed under the floe node, where nobody sees it.
  const at = (x, y, offset) => ({ transform: `translate(${x}cqi,${y}px)`, offset, easing: floeCurve.CSS });
  const OUT = -11, BACK = 11, LOW = 82;
  const REST = [[22.5, 0], [45, OUT], [61, OUT], [21, LOW]];
  const MOVES = [
    [[at(11, 0, 0), at(22.5, 0, 1)], 1100],
    [[at(22.5, 0, 0), at(34, 0, 0.42), at(34, OUT, 0.52), at(45, OUT, 1)], 2000],
    [[at(45, OUT, 0), at(88, OUT, 0.36), at(88, BACK, 0.46), at(34, BACK, 0.84), at(34, OUT, 0.88), at(45, OUT, 1)], 4800, 2],
    [[at(34, 0, 0), at(34, LOW, 0.45), at(21, LOW, 1)], 1800],
  ];
  let step = 0,
    auto = !reduced(),
    held = false, // the pointer or the keyboard is on it
    seen = false, // it is on screen
    running = [];
  const paused = () => held || !seen || document.hidden;
  const pacing = () => {
    for (const a of running) if (a.playState !== "finished") paused() ? a.pause() : a.play();
  };
  function label() {
    const name = auto ? "Pause" : "Play";
    pace.replaceChildren(glyph(auto ? "pause" : "play"));
    pace.setAttribute("aria-label", `${name} the steps`);
    pace.hidden = reduced();
  }
  function show(next, still = false) {
    step = next;
    for (const a of running) a.cancel();
    running = [];
    journey.dataset.step = step;
    hops.forEach((n, i) => {
      n.setAttribute("aria-selected", i === step);
      n.tabIndex = i === step ? 0 : -1;
    });
    panels.forEach((n, i) => (n.inert = i !== step));
    // Without motion the parcel simply lies where the step is explained.
    const quiet = still || reduced(),
      [x, y] = quiet || step !== 2 ? REST[step] : REST[1];
    parcel.style.transform = at(x, y).transform;
    parcel.classList.toggle("sealed", step === 1 || step === 2);
    if (quiet) return;
    const [frames, duration, iterations = 1] = MOVES[step];
    running.push(parcel.animate(frames, { duration, iterations }));
    if (step === 1) {
      // A second request follows the local branch and stops under the shield.
      const dot = route.querySelector(".intercept i");
      running.push(dot.animate([
        { transform: "translateX(-20cqi)", opacity: 0, offset: 0 },
        { transform: "translateX(-20cqi)", opacity: 1, offset: .15, easing: floeCurve.CSS },
        { transform: "translateX(0)", opacity: 1, offset: .72 },
        { transform: "scale(.3)", opacity: 0, offset: 1 },
      ], { duration: 1450 }));
      running.push(route.querySelector(".intercept b").animate(
        [{ opacity: 0 }, { opacity: 0, offset: .7 }, { opacity: 1 }], { duration: 1650, easing: floeCurve.CSS }));
      // Open until it has been through floe.
      for (const [n, from] of [[parcel.firstChild, 1], [parcel.lastChild, 0]])
        running.push(n.animate({ opacity: [from, from] }, { duration: duration * 0.46 }));
    }
    if (auto) {
      const clock = route.animate([], { duration: STEPS[step][1] });
      clock.onfinish = () => auto && show((step + 1) % STEPS.length);
      running.push(clock);
    }
    pacing();
  }
  // A step someone chose stays, and its own movement plays even under the pointer.
  function pick(next) {
    auto = false;
    held = false;
    label();
    show(next);
  }
  hops.forEach((n, i) => (n.onclick = () => pick(i)));
  route.querySelector("[role=tablist]").onkeydown = (e) => {
    const go = { ArrowRight: step + 1, ArrowDown: step + 1, ArrowLeft: step - 1, ArrowUp: step - 1, Home: 0, End: STEPS.length - 1 }[e.key];
    if (go === undefined) return;
    e.preventDefault();
    pick((go + STEPS.length) % STEPS.length);
    hops[step].focus({ preventScroll: true });
  };
  pace.onclick = () => {
    auto = !auto;
    label();
    held = false;
    show(step, !auto);
  };
  const hold = (on) => {
    if (held === on) return;
    held = on;
    pacing();
  };
  journey.onpointerenter = () => hold(true);
  journey.onpointerleave = () => hold(false);
  journey.addEventListener("focusin", (e) => e.target.matches(":focus-visible") && hold(true));
  journey.addEventListener("focusout", () => hold(journey.matches(":hover")));
  // Nothing runs behind another page of Settings, another tab or a hidden window. The
  // first movement also waits for this: Settings is built in a template, whose document
  // has no clock, and an animation keeps the clock it was made with.
  let begun = false;
  new IntersectionObserver((all) => {
    seen = all.at(-1).isIntersecting;
    if (seen && !begun) {
      begun = true;
      show(step, !auto);
    } else pacing();
  }).observe(route);
  document.addEventListener("visibilitychange", pacing);
  matchMedia("(prefers-reduced-motion: reduce)").addEventListener("change", () => {
    auto = !reduced();
    label();
    show(step);
  });
  label();
  show(0, true);
  return { show, pick, update, get step() { return step; }, get auto() { return auto; }, get running() { return running.filter((a) => a.playState === "running").length; } };
})();
