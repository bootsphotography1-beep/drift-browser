// Tells floe which icons the page names, and again whenever that changes. It
// runs in a script world of its own: the page can change its links, but it can
// neither reach this nor speak for it. Only the document of a tab has it.
(() => {
  const PACE = 1000;
  let told, timer = 0, last = 0;
  const look = (again) => {
    clearTimeout(timer);
    timer = 0;
    last = performance.now();
    const found = [];
    let room = 1000000;
    // The later of two icons counts, so the last ones are kept.
    for (const link of [...document.querySelectorAll("link[rel][href]")].reverse()) {
      if (!/(^|\s)(icon|apple-touch-icon(-precomposed)?)(\s|$)/i.test(link.rel)) continue;
      if (link.media && !matchMedia(link.media).matches) continue;
      room -= link.href.length;
      if (room < 0 || found.length === 16) break;
      found.unshift([link.href, link.rel, link.getAttribute("sizes") || "", link.type]);
    }
    // The usual place is asked only when the page is there and names nothing.
    if (!found.length && document.readyState === "loading") return;
    const now = JSON.stringify(found);
    if (now === told && again !== true) return;
    told = now;
    webkit.messageHandlers.floeIcons.postMessage(now);
  };
  // Some pages draw a new icon for every message, or many times a second.
  const soon = () => {
    timer ||= setTimeout(look, Math.max(150, PACE - (performance.now() - last)));
  };
  const change = new MutationObserver(soon);
  const watch = () => {
    change.disconnect();
    const head = document.head;
    if (head) change.observe(head, { childList: true, subtree: true, attributes: true, attributeFilter: ["href", "rel", "sizes", "media", "type"] });
    // A page may put another head in place of the first.
    change.observe(document.documentElement, { childList: true });
  };
  const start = () => {
    watch();
    new MutationObserver(watch).observe(document.documentElement, { childList: true });
    look();
  };
  if (document.readyState === "loading") addEventListener("DOMContentLoaded", start, { once: true });
  else start();
  // A document that takes long to arrive names its icons near the beginning.
  setTimeout(look, 1500);
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", soon);
  // Back and forward bring a document as it was.
  addEventListener("pageshow", (e) => e.persisted && look(true));
  // The answer when floe asks after loading. A document without this script
  // cannot give it.
  globalThis.floeIcons = () => told !== undefined || (look(), true);
})();
