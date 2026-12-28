// Set the default as soon as the HTML parser supplies a head. This cannot
// cover speculative requests or override a site's later explicit policies.
(() => {
  if (document.contentType !== "text/html") return;
  const install = () => {
    if (!document.head) return false;
    const policy = document.createElement("meta");
    policy.name = "referrer";
    policy.content = "no-referrer";
    document.head.prepend(policy);
    return true;
  };
  if (install()) return;
  const observer = new MutationObserver(() => {
    if (install()) observer.disconnect();
  });
  observer.observe(document, { childList: true, subtree: true });
  addEventListener("DOMContentLoaded", () => observer.disconnect(), { once: true });
})();
