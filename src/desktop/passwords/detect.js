// Main document only. Page messages can propose an offer, never request an
// operation. The host independently checks the engine's sender and live URL.
(() => {
  if (self !== top || !isSecureContext || origin !== location.origin ||
      !(location.protocol === "https:" || (location.protocol === "http:" &&
        ["localhost", "127.0.0.1"].includes(location.hostname)))) return;
  const site = location.origin, post = window.ipc.postMessage.bind(window.ipc),
    encode = JSON.stringify, set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set,
    key = "_floe_" + crypto.randomUUID(),
    send = (kind, username = "", password = "") =>
      post("__FLOE_FORM__:" + encode([site, key, kind, username, password]));
  const edited = new WeakSet();
  let target, last, filled;
  const token = n => n.autocomplete.toLowerCase().split(/\s+/),
    pass = n => n.type === "password" || token(n).some(t => ["current-password", "new-password"].includes(t)),
    fresh = n => token(n).includes("new-password"),
    name = n => ["email", "text", "tel"].includes(n.type) && !pass(n),
    usable = n => n instanceof HTMLInputElement && n.ownerDocument === document &&
      n.isConnected && !n.disabled && !n.readOnly && n.getClientRects().length > 0;
  function fields(node, submitter) {
    const form = node instanceof HTMLFormElement ? node : node.form;
    const root = form || node.closest('[role="form"],dialog') || document;
    const action = submitter?.hasAttribute("formaction") ? submitter.formAction :
      form?.getAttribute("action") || location.href;
    try {
      if (new URL(action, document.baseURI).origin !== site) return;
      if (form && Array.from(form.elements).some(el => el.hasAttribute("formaction") &&
          new URL(el.formAction, document.baseURI).origin !== site)) return;
    } catch { return; }
    const all = Array.from(form ? form.elements : root.querySelectorAll("input")).filter(usable);
    const passwords = all.filter(pass);
    if (!passwords.length) return;
    const names = all.filter(name);
    const user = names.find(n => token(n).some(t => ["username","email"].includes(t))) ||
      names.find(n => n.type === "email" || /user|login|email/i.test(n.name || n.id)) ||
      names.filter(n => all.indexOf(n) < all.indexOf(passwords[0])).pop();
    return { user, passwords };
  }
  addEventListener("focusin", e => {
    if (!e.isTrusted || !usable(e.target)) return;
    const group = fields(e.target);
    if (!group || !(group.user === e.target || group.passwords.includes(e.target))) return;
    const password = group.passwords.find(n => n.type === "password" && !fresh(n));
    if (!password || fresh(e.target) || password.value) return;
    target = e.target;
    send("focus");
  }, true);
  addEventListener("input", e => {
    if (!e.isTrusted || !usable(e.target)) return;
    if (pass(e.target)) { edited.add(e.target); if (filled === e.target) filled = null; }
    if (target) { target = null; send("dismiss"); }
  }, true);
  addEventListener("keydown", e => {
    if (!e.isTrusted) return;
    if (e.key === "Escape") { target = null; send("cancel"); }
    if (e.key === "Enter" && !e.isComposing && usable(e.target) && !e.target.form) submit(e.target);
  }, true);
  function submit(node, button) {
    const group = fields(node, button);
    if (!group) return;
    const { user, passwords } = group;
    const newFields = passwords.filter(fresh);
    const change = passwords.length >= 3 || (passwords.length === 2 &&
      (token(passwords[0]).includes("current-password") || /new/i.test(passwords[1].name)));
    const chosen = newFields[0] || (change ? passwords[1] : passwords[0]);
    if (!chosen.value || !edited.has(chosen) || chosen === filled ||
        newFields.some(n => n.value !== chosen.value) || chosen === last) return;
    const username = user?.value.trim() || "";
    if (username === chosen.value) return;
    last = chosen;
    setTimeout(() => { last = null; }, 400);
    target = null;
    send("save", username, chosen.value);
  }
  addEventListener("submit", e => {
    if (e.isTrusted && e.target instanceof HTMLFormElement) submit(e.target, e.submitter);
  }, true);
  // SPAs may consume a click without dispatching a submit event.
  addEventListener("click", e => {
    if (!e.isTrusted) return;
    const b = e.target.closest?.('button,input[type="submit"],[role="button"]');
    if (b && (!b.form || b.type === "button" || b.form.noValidate || b.form.matches(":valid")) &&
        /sign\s*(in|up)|log\s*in|register|continue|create account|(?:change|reset|save|update) password/i.test(
          b.textContent || b.value || b.getAttribute("aria-label"))) submit(b, b);
  }, true);
  function write(n, value) {
    set.call(n, value);
    n.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
    n.dispatchEvent(new Event("change", { bubbles: true }));
  }
  Object.defineProperty(window, key, { value(username, password) {
    if (self !== top || location.origin !== site || !usable(target)) return;
    const node = target, group = fields(node);
    target = null;
    const field = group?.passwords.find(n => n.type === "password" && !fresh(n));
    if (!field || field.value || (node !== field && node !== group.user)) return;
    if (group.user) write(group.user, username);
    if (!usable(field) || field.type !== "password" || fresh(field) || !fields(field)?.passwords.includes(field)) return;
    filled = field;
    edited.delete(field);
    write(field, password);
  } });
  addEventListener("pagehide", () => { target = null; });
  addEventListener("pointerdown", e => {
    if (e.isTrusted && target && e.target !== target) {
      target = null;
      send("dismiss");
    }
  }, true);
})();
