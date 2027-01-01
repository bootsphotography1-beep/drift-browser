/* The system owns the check. This tile stays where the list will be. */
const vaultUnlock = (() => {
  const { mac, verifier, symbol, part, press, act, status } = vaultUI;
  const emblem = part("emblem"), heading = text("strong", ""), message = status(), hint = status();
  heading.setAttribute("role", "status");
  let creating = false;
  const go = press("", () => act(creating ? "create" : "unlock"), "primary");
  const other = press(mac ? "Use Mac password instead" : "Use PIN instead", () => {
    hint.say(mac ? "Choose “Use Password…” in the dialog" : "Choose “More choices” in the dialog");
    act("unlock");
  });
  const stop = press("Cancel", () => act("stop"));
  const pane = vaultUI.glass(0);
  const tile = part("vault-slab vault-unlock", pane.node, emblem, heading, message, go, other, stop, hint);
  function set(phase, error) {
    const checking = phase === "checking", done = phase === "success", failed = phase === "failed" || (phase === "none" && error);
    const held = tile.contains(document.activeElement);
    if (!checking && phase !== "failed") creating = phase === "none";
    if (!checking) hint.say("");
    if (done) {
      for (const n of emblem.children) n.animate({ opacity: [+getComputedStyle(n).opacity, 0] }, { duration: 120, easing: floeCurve.CSS, fill: "forwards" });
      emblem.append(vaultUI.check());
    } else if (emblem.children.length !== 3) emblem.replaceChildren(glyph(symbol), glyph(symbol), document.createElement("i"));
    tile.dataset.phase = phase;
    stop.disabled = done;
    if (done) return reword(heading, "Unlocked");
    heading.textContent = creating ? "Keep passwords and cards in floe" : "Passwords & Cards are locked";
    if (checking) message.say(`Waiting for ${verifier}`);
    else if (failed) message.say(vaultUI.failed(error), "bad");
    else message.say(creating ? `They are encrypted on this device and open only after ${verifier}.` : "");
    go.lastChild.textContent = failed ? "Try again" : creating ? "Set up the vault" : `Unlock with ${verifier}`;
    go.hidden = checking;
    other.hidden = go.hidden || creating;
    stop.hidden = !checking;
    if (held) (checking ? stop : go).focus({ preventScroll: true });
  }
  return { tile, pane, set, done: () => set("success") };
})();
