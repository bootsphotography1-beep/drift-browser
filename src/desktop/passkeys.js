/* Passkeys on a Mac. floe cannot use them until Apple allows it, so a page that
   asks for one gets an offer to finish in Safari. The chip in the address field
   becomes the offer and goes back to being the chip: one shape, on one curve.

   The host decides what is offered (`tab.passkey`) and takes the address from the
   page's own view. Nothing here can name a destination. */
const passkeyUI = (() => {
  const chip = $("passkeys"),
    OPEN = floeCurve.MS.page,
    SHUT = floeCurve.MS.hide,
    REST = "inset(0px round 10px)";
  let node = null,
    now = "", // what it says
    on = false,
    owner = 0, // the tab it speaks for
    moving = null;

  // Where a chip is worth showing before the page asks. It only decides that.
  function hint(address) {
    if (!address.startsWith("https://")) return false;
    const { hostname, pathname } = new URL(address);
    return /^(auth|accounts|login|signin)\./i.test(hostname) ||
      /\/(login|sign-in|signin|passkeys?|webauthn)(\/|$)/i.test(pathname);
  }

  // The first sentence always shows. The second gives way in a narrow window.
  const SAFARI = "Sign in with Safari";
  const words = {
    offered: () =>
      ({
        denied: ["macOS keeps passkeys from floe.", "Allow them in System Settings, or finish in Safari.", SAFARI],
        authorized: ["Passkeys work in floe on this Mac.", "Choose the passkey option on the page.", SAFARI],
      })[state.passkeys] ||
      ["floe can’t use passkeys on a Mac yet.", "Sign in another way here, or finish in Safari.", SAFARI],
    sent: () => ["Sign-in finishes in Safari and stays there.", "It won’t carry back to floe.", "Open Safari again"],
    sentHome: () => [
      "Sign-in starts over in Safari and stays there.",
      "This address holds a private code, so Safari got the front page.",
      "Open Safari again",
    ],
    failed: () => ["Safari didn’t open.", "Try again, or sign in another way here.", "Try Safari again"],
  };

  function build() {
    node = el(`<div id="passkey" role="group" aria-label="Passkey help" hidden><p role="status"><b></b> <span></span></p>
      <button type="button" class="safari"></button><button type="button" class="later" aria-label="Close passkey help">${glyph("x").outerHTML}</button></div>`);
    node.querySelector(".safari").onclick = () => send({ safari: owner });
    node.querySelector(".later").onclick = () => send({ dismissPasskeys: owner });
    node.addEventListener("keydown", (e) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      send({ dismissPasskeys: owner });
    });
    $("field").append(node);
  }

  function write(kind, quietly) {
    const [first, more, action] = words[kind](),
      say = node.querySelector("p");
    if (now === first) return;
    now = first;
    say.querySelector("b").textContent = first;
    say.querySelector("span").textContent = more;
    node.querySelector(".safari").textContent = action;
    if (!quietly) for (const n of [say, node.querySelector(".safari")]) n.animate({ opacity: [0, 1] }, reduced() ? FADE : { duration: SWAP.in, easing: floeCurve.CSS });
  }

  // The chip's own outline, as seen from the offer.
  function seed() {
    const a = node.getBoundingClientRect(),
      b = chip.getBoundingClientRect();
    if (!b.width) return REST;
    const px = (v) => Math.max(0, v).toFixed(1) + "px";
    return `inset(${px(b.y - a.y)} ${px(a.right - b.right)} ${px(a.bottom - b.bottom)} ${px(b.x - a.x)} round 8px)`;
  }
  // Starts from whatever can be seen, so a change of mind half way never jumps.
  function morph(opens) {
    const was = getComputedStyle(node),
      from = moving ? was.clipPath : opens ? seed() : REST,
      seen = moving ? +was.opacity : +!opens;
    moving?.cancel();
    const mine = (moving = reduced()
      ? node.animate({ opacity: [seen, +opens] }, FADE)
      : node.animate(
          [
            { clipPath: from, opacity: seen },
            { opacity: 1, offset: opens ? 0.3 : 0.7 },
            { clipPath: opens ? REST : seed(), opacity: +opens },
          ],
          { duration: opens ? OPEN : SHUT, easing: floeCurve.CSS },
        ));
    // The words wait until there is a shape to read them on.
    if (opens && !reduced())
      for (const n of node.children) n.animate({ opacity: [0, 1] }, { duration: OPEN * 0.6, delay: OPEN * 0.45, easing: floeCurve.CSS, fill: "backwards" });
    mine.onfinish = () => {
      if (moving !== mine) return;
      moving = null;
      if (!on) node.hidden = true;
    };
  }

  function update() {
    if (!state.mac) return;
    const tab = active(),
      said = (!state.setup && tab.passkey) || "none",
      open = said in words,
      same = owner === tab.id,
      held = node?.contains(document.activeElement);
    chip.hidden = state.setup || (said === "none" && !hint(tab.url));
    owner = tab.id;
    if (open === on) {
      if (open) write(said, !same);
      return;
    }
    // From the chip itself, by keyboard, the keyboard goes along.
    const keys = document.activeElement === chip && chip.matches(":focus-visible");
    on = open;
    if (open) {
      if (!node) build();
      node.hidden = false;
      write(said, true);
    }
    node.inert = !open;
    $("field").classList.toggle("offering", open);
    chip.inert = open;
    // Another tab brings its own offer along. Only a change on this one is a movement.
    if (same) morph(open);
    else {
      moving?.cancel();
      moving = null;
      node.hidden = !open;
    }
    if (open && keys) node.querySelector(".safari").focus();
    else if (!open && held) (chip.hidden ? $("address") : chip).focus({ preventScroll: true });
    // A sidebar that hides stays out for as long as there is something to answer.
    if (!TOP() && railMode === "hover") updateWidth();
  }

  return {
    hint,
    update,
    get on() {
      return on;
    },
  };
})();
