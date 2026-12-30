// Main document only. Page messages can propose an offer, never request an
// operation. The host independently checks the engine's sender and live URL.
(() => {
  if (self !== top || !isSecureContext || origin !== location.origin ||
      !(location.protocol === "https:" || (location.protocol === "http:" &&
        ["localhost", "127.0.0.1"].includes(location.hostname)))) return;
  const site = location.origin, post = window.ipc.postMessage.bind(window.ipc),
    encode = JSON.stringify, set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set,
    key = "_floe_" + crypto.randomUUID(),
    send = (kind, username = "", password = "", hint = "") =>
      post("__FLOE_FORM__:" + encode([site, key, kind, username, password, ...(hint ? [hint] : [])]));
  const edited = new WeakSet();
  let target, last, filled, typed, told;
  const token = n => n.autocomplete.toLowerCase().split(/\s+/),
    pass = n => n.type === "password" || token(n).some(t => ["current-password", "new-password"].includes(t)),
    fresh = n => token(n).includes("new-password"),
    name = n => ["email", "text", "tel"].includes(n.type) && !pass(n),
    usable = n => n instanceof HTMLInputElement && n.ownerDocument === document &&
      n.isConnected && !n.disabled && !n.readOnly && n.getClientRects().length > 0;
  // Sign-ins in two steps keep the name of the first one in fields that nobody
  // can use, or only show it. Such a value is a suggestion for the save card.
  const address = /^[^\s@<>"'(),:;*\u2022\u2026]+@[^\s@<>"'(),:;*\u2022\u2026]+\.[^\s@<>"'(),:;*\u2022\u2026.]{2,}$/,
    phone = /^\+?[\d ().-]{7,20}$/,
    // In the page, but out of sight.
    away = n => {
      const at = n.getBoundingClientRect();
      return n.getAttribute("aria-hidden") === "true" || at.right + scrollX <= 0 || at.bottom + scrollY <= 0 ||
        at.width < 2 || at.height < 2;
    },
    // Flags, tokens and numbers have names such as "login" too.
    own = n => (n.name || n.id).replace(/\]$/, "").split("[").pop().toLowerCase().replace(/[^a-z]/g, ""),
    kept = n => {
      const value = n.value.trim(), called = own(n);
      if (!value || value.length > 320 || /[\p{C}\s]/u.test(value)) return false;
      if (n.type !== "hidden") return token(n).includes("username") || n.type === "email" ||
        /user|login|email|identifier/.test(called) && !odd(n);
      if (/^(username|loginname|loginfmt|loginid|identifier)$/.test(called)) return !/^(true|false|on|off|yes|no|\d{1,3})$/i.test(value);
      return /^(user|userid|login|account|e?mail|emailaddress|useremail|identifierid)$/.test(called) &&
        (address.test(value) || phone.test(value));
    },
    odd = n => /code|otp|token|captcha|search|subscri|newsletter/i.test([n.name, n.id].join(" ")) ||
      token(n).some(t => t === "one-time-code" || t.startsWith("cc-")),
    // A field that asks who somebody is, in a step that has no password yet.
    asks = n => usable(n) && name(n) && !odd(n) && !n.closest('[role="search"]') &&
      !/search|subscri|newsletter/i.test([n.form?.id, n.form?.getAttribute("name"), n.form?.getAttribute("action")].join(" ")) &&
      (token(n).some(t => ["username", "email"].includes(t)) || n.type === "email" ||
        /user|login|e-?mail|identifier/i.test(n.name || n.id));
  function fields(node, submitter) {
    const form = node instanceof HTMLFormElement ? node : node.form || node.closest("form");
    const root = form || node.closest('[role="form"],dialog') || document;
    const action = submitter?.hasAttribute("formaction") ? submitter.formAction :
      form?.getAttribute("action") || location.href;
    try {
      if (new URL(action, document.baseURI).origin !== site) return;
      if (form && Array.from(form.elements).some(el => el.hasAttribute("formaction") &&
          new URL(el.formAction, document.baseURI).origin !== site)) return;
    } catch { return; }
    const inputs = Array.from(form ? form.elements : root.querySelectorAll("input")),
      all = inputs.filter(usable);
    const passwords = all.filter(pass);
    if (!passwords.length) return;
    const names = all.filter(name);
    const sure = names.find(n => token(n).some(t => ["username","email"].includes(t))) ||
        names.find(n => n.type === "email" || /user|login|email/i.test(n.name || n.id)),
      user = sure || names.filter(n => all.indexOf(n) < all.indexOf(passwords[0])).pop();
    return { user, passwords, account(secret) {
      const value = sure?.value.trim();
      if (value) return value;
      const rest = inputs.filter(n => n instanceof HTMLInputElement && !all.includes(n) &&
        n.form === passwords[0].form && (n.type === "hidden" || name(n)) && kept(n) && n.value.trim() !== secret);
      return (rest.find(n => token(n).includes("username")) || rest.find(n => n.type !== "hidden") ||
        rest[0] || user)?.value.trim() || "";
    } };
  }
  // The one address that the page shows near its password field.
  function shown(field) {
    const here = field.getBoundingClientRect(), found = new Set();
    const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let i = 0; i < 4000 && walk.nextNode(); i++) {
      const text = walk.currentNode.data, box = walk.currentNode.parentElement;
      if (!text.includes("@") || text.length > 400 || !box ||
          box.closest('script,style,noscript,template,textarea,option,footer,a[href^="mailto:" i]')) continue;
      const at = box.getBoundingClientRect(), style = getComputedStyle(box);
      if (!at.width || !at.height || style.visibility !== "visible" || +style.opacity === 0 ||
          at.top > here.bottom + 480 || at.bottom < here.top - 480 || at.right < 0) continue;
      for (const word of text.split(/[\s<>"'(),:;]+/)) {
        const mail = word.replace(/[.!?]+$/, "");
        if (mail.length <= 254 && address.test(mail) &&
            !/^(support|help|info|contact|privacy|security|abuse|no-?reply|sales|service)@/i.test(mail)) found.add(mail);
      }
    }
    return found.size === 1 ? [...found][0] : "";
  }
  // Tell the host which name somebody typed, once they are done with the field.
  // It keeps the name in memory for the next step and never gives it back.
  function note() {
    const value = typed?.value.trim();
    if (value === undefined || value === told || value.length > 320 || /\p{C}/u.test(value)) return;
    told = value;
    send("name", value);
  }
  // The first step of a sign-in: a name, and nowhere a password.
  function first(n) {
    return asks(n) && !n.value && !Array.from(document.querySelectorAll("input")).some(el => pass(el) && usable(el)) &&
      (token(n).includes("username") || /log-?_?in|sign-?_?in|auth/i.test(
        [location.hostname, location.pathname, n.form?.id, n.form?.getAttribute("action")].join(" ")));
  }
  addEventListener("focusin", e => {
    if (!e.isTrusted || !usable(e.target)) return;
    const group = fields(e.target);
    if (!group && first(e.target)) {
      target = e.target;
      send("account");
      return;
    }
    if (!group || !(group.user === e.target || group.passwords.includes(e.target))) return;
    const password = group.passwords.find(n => n.type === "password" && !fresh(n));
    if (!password || fresh(e.target) || password.value) return;
    target = e.target;
    const seen = group.user && !away(group.user), account = seen ? "" : group.account("");
    send("focus", account, "", seen || account ? "" : shown(password));
  }, true);
  addEventListener("input", e => {
    if (!e.isTrusted || !usable(e.target)) return;
    if (pass(e.target)) { edited.add(e.target); if (filled === e.target) filled = null; }
    else if (asks(e.target)) { typed = e.target; told = undefined; }
    if (target) { target = null; send("dismiss"); }
  }, true);
  addEventListener("keydown", e => {
    if (!e.isTrusted) return;
    if (e.key === "Escape") { target = null; send("cancel"); }
    if (e.key !== "Enter" || e.isComposing) return;
    note();
    // A form without a submit button may never dispatch a submit event.
    if (usable(e.target) && !Array.from(e.target.form?.elements || []).some(n => ["submit", "image"].includes(n.type)))
      submit(e.target);
  }, true);
  addEventListener("change", e => { if (e.target === typed) note(); }, true);
  function submit(node, button) {
    const group = fields(node, button);
    if (!group) return;
    const { passwords } = group;
    const newFields = passwords.filter(fresh);
    const change = passwords.length >= 3 || (passwords.length === 2 &&
      (token(passwords[0]).includes("current-password") || /new/i.test(passwords[1].name)));
    const chosen = newFields[0] || (change ? passwords[1] : passwords[0]);
    if (!chosen.value || !edited.has(chosen) || chosen === filled ||
        newFields.some(n => n.value !== chosen.value) || chosen === last) return;
    const username = group.account(chosen.value);
    if (username === chosen.value) return;
    last = chosen;
    setTimeout(() => { last = null; }, 400);
    target = null;
    const hint = username ? "" : shown(chosen);
    send("save", username, chosen.value, hint === chosen.value ? "" : hint);
  }
  addEventListener("submit", e => {
    if (!e.isTrusted || !(e.target instanceof HTMLFormElement)) return;
    note();
    submit(e.target, e.submitter);
  }, true);
  // SPAs may consume a click without dispatching a submit event.
  addEventListener("click", e => {
    if (!e.isTrusted) return;
    const b = e.target.closest?.('button,input[type="submit"],[role="button"]');
    if (b && (!b.form || b.type === "button" || b.form.noValidate || b.form.matches(":valid")) &&
        /sign\s*(in|up)|log\s*in|register|continue|^\s*next\s*$|create account|(?:change|reset|save|update) password/i.test(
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
    // A first step gets a name, and a password never goes without its field.
    if (password === undefined || !group) {
      if (password === undefined && !group && first(node)) write(node, username);
      return;
    }
    const field = group?.passwords.find(n => n.type === "password" && !fresh(n));
    if (!field || field.value || (node !== field && node !== group.user)) return;
    if (group.user && !(group.user.value && away(group.user))) write(group.user, username);
    if (!usable(field) || field.type !== "password" || fresh(field) || !fields(field)?.passwords.includes(field)) return;
    filled = field;
    edited.delete(field);
    write(field, password);
  } });
  addEventListener("pagehide", () => { target = null; });
  addEventListener("pointerdown", e => {
    if (e.isTrusted && e.target !== typed) note();
    if (e.isTrusted && target && e.target !== target) {
      target = null;
      send("dismiss");
    }
  }, true);
})();
