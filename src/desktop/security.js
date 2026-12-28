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
    ["floe", 10000, "The request leaves floe",
      "It goes to the site you chose, or to your search engine if you typed a search.",
      [
        ["lock", "Plain HTTP is upgraded or refused", "Only addresses on this computer are exempt."],
        ["check", "Referrers between sites", "By default, another site can see which site sent you, without the page path or search terms. Pages can set their own policy."],
        ["check", "Certificates are checked", `floe’s own connections${MAC ? ", for Canvas and site icons," : " to Canvas"} refuse a certificate your system does not trust. On websites, the web engine does the checking.`],
      ]],
    ["Encrypted", 11000, "It crosses the network, encrypted",
      "HTTPS scrambles the request and the reply while they travel, so someone listening on the same Wi-Fi cannot read them.",
      [
        ["lock", "Hidden on the way", "The page, the forms you fill in, passwords and cookies."],
        ["eye", "Still visible", "The name of the site can show in DNS lookups and in the start of the connection (SNI)."],
        ["globe", "The website reads what you send it", "Encryption protects the trip, not what a site does afterwards."],
      ]],
    ["Stored", 10000, "What stays is on your device",
      "The page opens, and floe keeps what it needs to bring you back.",
      [
        ["key-round", `In ${VAULT}`, "Your Canvas address and token, and passwords you save or import. floe asks your device to verify you before saving, filling, showing or copying passwords."],
        ["globe", "Sign-ins stay in their container", "Tabs share cookies and site data within a container. Sites decide how long sign-ins last. Temporary sign-ins can end when a tab unloads or floe quits."],
        ["hard-drive", "In files on your disk", "History, open tabs, downloads, and the sites and usernames of saved logins. They stay on this device, and floe does not encrypt them."],
      ]],
  ];
  const LIMITS = [
    ["globe", "Your network can see where you go", "DNS and SNI can reveal the names of sites, and sites see your IP address. floe is not a VPN."],
    ["hard-drive", "Your history is as safe as your device", "Someone who can open your user account can read floe’s history and session files."],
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
<div class="journey">
  <div class="route">
    <span class="zone">Your device</span><span class="zone far">The internet</span>
    <i class="device"></i><i class="wire"></i><i class="bend"></i><i class="tunnel"></i>
    <span class="parcel" aria-hidden="true"><i></i>${glyph("lock").outerHTML}</span>
    <div role="tablist" aria-label="Steps of a request">
      ${node(0, glyph("mouse-pointer-click").outerHTML)}
      ${node(1, `<svg class="word" aria-hidden="true" viewBox="46 184 412 182" fill-rule="evenodd"><path d="${P.word}"/></svg>`)}
      ${node(2, "")}
      ${node(3, glyph("hard-drive").outerHTML)}
    </div>
    <span class="hop site"><span class="tag">Website</span><span class="node">${glyph("globe").outerHTML}</span></span>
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
    if (step === 1)
      // Open until it has been through floe.
      for (const [n, from] of [[parcel.firstChild, 1], [parcel.lastChild, 0]])
        running.push(n.animate({ opacity: [from, from] }, { duration: duration * 0.46 }));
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
  return { show, pick, get step() { return step; }, get auto() { return auto; }, get running() { return running.filter((a) => a.playState === "running").length; } };
})();
