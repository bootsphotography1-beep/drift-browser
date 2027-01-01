/* What every surface of the vault is made of. The contract with the host is in
   docs/security/vault-ui.md. Names and sites only ever become text nodes, and
   every action needs a press that the engine itself vouches for. */
const vaultUI = (() => {
  const mac = navigator.platform.includes("Mac");
  const verifier = mac ? "Touch ID" : "Windows Hello";
  const symbol = mac ? "fingerprint" : "key-round";
  const MASK = "\u2022".repeat(8);
  const OUT = "cubic-bezier(.23,1,.32,1)";
  const BRANDS = { visa: "Visa", mastercard: "Mastercard", amex: "American Express", discover: "Discover", other: "Card" };
  const act = (vault) => send({ vault });

  /* The page decides when the floating view appears and what is under the pointer
     then. So a press only counts once people have had the time to see what it is
     on, and only if it also began after that. */
  let calm = 0;
  const steady = () => { calm = performance.now() + 500; };
  const early = () => floating && performance.now() < calm;

  function press(label, action, cls = "plain", icon) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = cls;
    if (icon) b.append(glyph(icon));
    if (cls === "round") b.title = label, b.setAttribute("aria-label", label);
    else b.append(text("span", label));
    let hasty;
    b.onpointerdown = () => { hasty = early(); };
    b.onclick = (e) => { if (e.isTrusted && !b.disabled && !early() && !(e.detail && hasty)) action(e); };
    return b;
  }
  const part = (cls, ...inside) => {
    const n = document.createElement("div");
    n.className = cls;
    n.append(...inside);
    return n;
  };
  /* The ASCII host, and its port if it has one. Never shortened: what somebody
     reads here decides whether they trust the page. */
  const host = (site) => { try { return new URL(site).host; } catch { return ""; } };
  // Its own icon if a tab of that very origin has shown one.
  function mark(site, card) {
    const n = part("site");
    n.setAttribute("aria-hidden", "true");
    if (card) { n.append(glyph("credit-card")); return n; }
    const tab = state?.tabs?.find((t) => { try { return t.icon && siteIcons.has(t.icon) && new URL(t.url).origin === site; } catch { return false; } });
    if (tab) {
      const img = new Image();
      img.alt = ""; img.draggable = false; img.src = siteIcons.get(tab.icon);
      n.append(img);
    } else n.textContent = (host(site).replace(/^www\./, "")[0] || "?").toUpperCase();
    return n;
  }
  // role=status, so a change is read aloud without moving the focus.
  function status() {
    const n = document.createElement("p");
    n.className = "status";
    n.setAttribute("role", "status");
    n.say = (words, tone = "") => {
      n.dataset.tone = tone;
      n.replaceChildren();
      if (!words) return;
      if (tone === "wait") n.append(el('<span class="wait" aria-hidden="true"><i></i><i></i><i></i></span>'));
      if (tone === "good") n.append(check());
      n.append(text("span", words));
    };
    return n;
  }
  function check() {
    const n = glyph("check");
    n.classList.add("drawn");
    for (const p of n.querySelectorAll("path")) p.setAttribute("pathLength", 1);
    return n;
  }
  const FAILED = {
    denied: `${verifier} did not confirm it was you. Nothing changed.`,
    unavailable: mac ? "This Mac cannot open the vault right now." : "Windows Hello is not set up on this PC.",
    invalid: "Those details cannot be saved. Check them and try again.",
    unsafe: "floe only fills on a secure page of the same site.",
    stale: "That took too long. Start again.",
    conflict: "This login changed in another window. Start again.",
    corrupt: "The vault file is damaged. floe left it as it is.",
    full: "The vault is full.",
    storage: "The vault could not be written. Nothing changed.",
    clipboard: "The clipboard did not take it. Try again.",
    legacy: "This site already has logins under Earlier saved logins. floe keeps using those.",
  };
  const failed = (error) => FAILED[error] || "That did not work. Nothing changed.";
  const cardName = (row) => BRANDS[row.brand] || BRANDS.other;
  const ends = (row) => "\u2022\u2022\u2022\u2022 " + row.last4;

  return { mac, verifier, symbol, MASK, OUT, act, press, steady, part, host, mark, status, check, failed, cardName, ends };
})();

/* The vault's part of the floating view: the prompt, or the menu under a field.
   Each kind is { open(data) -> node, update(data), leave() -> Promise }. */
const vaultFloat = (() => {
  const kinds = {};
  let at = null, data = null;
  function clear() {
    at?.node.remove();
    at = data = null;
  }
  function show(next) {
    clear();
    const kind = kinds[next.kind];
    if (!kind) return;
    data = { ...next };
    vaultUI.steady();
    at = { kind, node: kind.open(data) };
    if (!at.node.isConnected) document.body.append(at.node);
    kind.shown?.(data);
  }
  window.vaultUpdate = (token, changes) => {
    if (!at || data?.token !== token) return;
    Object.assign(data, changes);
    at.kind.update(data);
  };
  // finish() waits for this, but never longer than its own limit.
  const leave = () => at?.kind.leave?.() || Promise.resolve();
  return { kinds, show, clear, leave, get data() { return data; } };
})();

/* The key in the address field, which the prompt grows out of. The host asks for it
   with the token of the prompt, and takes it away with null. */
window.vaultKey = (token) => {
  if (floating) return;
  const key = $("vault-key"), was = !key.hidden;
  key.hidden = !token;
  $("field").classList.toggle("asks", !!token);
  if (!token) return;
  key.onclick = (e) => { if (e.isTrusted) send({ vault: { focus: token } }); };
  if (!was) key.animate(reduced() ? { opacity: [0, 1] } : { opacity: [0, 1], transform: ["scale(.6)", "none"] }, { duration: 190, easing: vaultUI.OUT });
  const f = $("field").getBoundingClientRect(), k = key.getBoundingClientRect(),
    // A sidebar that is put away has no field to hang from.
    away = !f.width || f.right <= 24 || f.x < 0;
  send({ vault: { spot: [token, away ? [8, 40, 0, 0, 34] : [f.x, f.y, f.width, f.height, k.x + k.width / 2]] } });
};
