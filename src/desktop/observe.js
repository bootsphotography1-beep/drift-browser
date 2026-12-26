// Page data is advisory. Never expose the chrome command channel here.
(() => {
  const send = value => window.ipc.postMessage(JSON.stringify(value));
  addEventListener("DOMContentLoaded", () => {
    if (location.protocol === "https:" || location.protocol === "http:") send("interactive");
  }, { once: true });
  addEventListener("focus", () => send("focus"));
  addEventListener("pointerdown", e => { if (e.isTrusted) send("focus"); }, true);
  addEventListener("input", e => { if (e.isTrusted) send("dirty"); }, true);
  const playing = new Set();
  for (const name of ["play", "pause", "ended", "emptied"]) {
    addEventListener(name, e => {
      if (!(e.target instanceof HTMLMediaElement)) return;
      if (name === "play") playing.add(e.target);
      else playing.delete(e.target);
      send({ playing: playing.size > 0 });
    }, true);
  }
  let pending = false;
  addEventListener("scroll", () => {
    if (pending) return;
    pending = true;
    setTimeout(() => {
      send({ scroll: Math.max(0, Math.round(scrollY)) });
      pending = false;
    }, 150);
  }, { passive: true });
})();
