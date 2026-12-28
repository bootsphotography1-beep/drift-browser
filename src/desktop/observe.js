// Page data is advisory. Never expose the chrome command channel here.
(() => {
  const send = value => window.ipc.postMessage(JSON.stringify(value));
  // WebView2 reports SourceChanged natively. Let WebKit finish the
  // history operation before asking the host to read WKWebView.URL.
  if (!window.chrome?.webview) {
    const changed = () => setTimeout(() => send("location"), 0);
    if (window.navigation?.addEventListener) {
      window.navigation.addEventListener("currententrychange", changed);
    } else {
      addEventListener("popstate", changed);
      addEventListener("hashchange", changed);
    }
  }
  addEventListener("DOMContentLoaded", () => {
    if (location.protocol !== "https:" && location.protocol !== "http:") return;
    send({ interactive: !!window.opener });
  }, { once: true });
  // A fresh renderer cannot recover a tab's sessionStorage. Use the same
  // idle protection as an edited form, without reading or sending values.
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) return;
    try {
      if (sessionStorage.length) send("dirty");
    } catch {} // Storage can be disabled for this document.
  });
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
  /* The mini player asks through this event and reads whether somebody took it.
     A page can only send it to itself. Players such as Spotify's keep their
     audio out of the document, and answer to the media keys instead. */
  const keys = {};
  let held = [];
  if (window.MediaSession) {
    const set = MediaSession.prototype.setActionHandler;
    MediaSession.prototype.setActionHandler = function (name, fn) {
      set.call(this, name, fn);
      keys[name] = fn;
    };
  }
  const press = name => typeof keys[name] === "function" && (keys[name]({ action: name }), true);
  const acts = {
    pause() {
      const on = [...playing].filter(m => !m.paused && !m.muted && m.volume);
      if (!on.length) return press("pause");
      held = on;
      on.forEach(m => m.pause());
      return true;
    },
    play() {
      const off = held.filter(m => m.isConnected && m.paused);
      held = [];
      if (!off.length) return press("play");
      off.forEach(m => m.play().catch(() => {}));
      return true;
    },
    next() {
      if (press("nexttrack")) return true;
      const button = /(^|\.)youtube\.com$/.test(location.hostname) &&
        document.querySelector(".ytp-next-button, ytmusic-player-bar .next-button");
      button && button.click();
      return !!button;
    },
    // Only for engines that cannot mute a whole page.
    mute: () => [...playing].map(m => (m.muted = true)).length > 0,
    unmute: () => [...playing].map(m => (m.muted = false)).length > 0,
  };
  addEventListener("floe:media", e => {
    if (Object.hasOwn(acts, e.detail) && acts[e.detail]()) e.preventDefault();
  });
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
