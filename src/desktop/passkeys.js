/* Passkeys on a Mac. floe cannot use them until Apple allows it, so a page that
   asks for one gets an offer to sign in with Safari and to bring that back. floe
   draws it natively, under the field in the page (macos_offer.rs). The key in the
   address field is the quiet way back to it. It makes room while the offer is there. */
const passkeyUI = (() => {
  const chip = $("passkeys");

  // Where the key is worth showing before the page asks. It only decides that.
  function hint(address) {
    if (!address.startsWith("https://")) return false;
    const { hostname, pathname } = new URL(address);
    return /^(auth|accounts|login|signin)\./i.test(hostname) ||
      /\/(login|sign-in|signin|passkeys?|webauthn)(\/|$)/i.test(pathname);
  }

  function update() {
    if (!state.mac) return;
    const tab = active(),
      said = tab.passkey || "none";
    chip.hidden = state.setup || (said === "none" && !hint(tab.url));
    chip.classList.toggle("away", said !== "none" && said !== "dismissed");
  }
  // A press on Enter or Space is a click without a pointer. The offer then takes the keyboard.
  chip.onclick = (e) => send({ passkeys: e.detail === 0 });

  return { hint, update };
})();

// For the host: what the offer hangs from if the page has no field to show for it.
window.passkeySpot = () => {
  const r = ($("passkeys").hidden ? $("field") : $("passkeys")).getBoundingClientRect();
  return [r.x, r.y, r.width, r.height];
};
