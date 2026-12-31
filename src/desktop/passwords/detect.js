// Main document only. Page messages can propose an offer, never request an
// operation. The host independently checks the engine's sender and live URL.
(() => {
  if (self !== top || !isSecureContext || origin !== location.origin ||
      !(location.protocol === "https:" || (location.protocol === "http:" &&
        ["localhost", "127.0.0.1"].includes(location.hostname)))) return;
  const site = location.origin, post = window.ipc.postMessage.bind(window.ipc),
    encode = JSON.stringify, set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set,
    key = "_floe_" + crypto.randomUUID(),
    send = (kind, username = "", password = "", hint = "", more) =>
      post("__FLOE_FORM__:" + encode([site, key, kind, username, password, ...(hint || more ? [hint] : []), ...(more ? [more] : [])]));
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
  // What the vault binds a fill and a submission to: where this form goes, and a
  // number that changes as soon as its fields or that destination do. The host
  // compares the addresses itself, and only trusts them to narrow what it does.
  const forms = new WeakMap();
  let count = 0;
  function about(node) {
    const form = node.form || node.closest("form"),
      root = form || node.closest('[role="form"],dialog') || document,
      inputs = Array.from(form ? form.elements : root.querySelectorAll("input,select")).filter(n => n.matches("input,select")),
      go = form?.getAttribute("action") || location.href, actions = new Set();
    try {
      actions.add(new URL(go, document.baseURI).href);
      for (const n of form?.elements || []) if (n.hasAttribute("formaction")) actions.add(new URL(n.formAction, document.baseURI).href);
    } catch { return; }
    const shape = [...actions, ...inputs.map(n => [n.type, n.name, n.id, n.autocomplete].join("|"))].join("\n"),
      at = node.getBoundingClientRect();
    let known = forms.get(root);
    if (known?.shape !== shape) forms.set(root, known = { shape, id: ++count });
    return { form: known.id, actions: [...actions].slice(0, 65).map(a => a.slice(0, 2048)), at: [at.x, at.y, at.width, at.height].map(Math.round) };
  }
  /* Cards. The fields say what they are, or their names do. */
  const PARTS = { number: /card.?(num|no\b)|cc.?(num|no\b)|^pan$/i, holder: /(name.?on|holder|cc.?name|card.?name)/i, month: /exp.*(mm|month|mo\b)/i,
      year: /exp.*(yy|year|yr)/i, expiry: /exp/i, code: /cvc|cvv|csc|cvn|security.?code/i },
    TOKENS = { number: "cc-number", holder: "cc-name", month: "cc-exp-month", year: "cc-exp-year", expiry: "cc-exp", code: "cc-csc" },
    entry = n => (n instanceof HTMLSelectElement ? n.isConnected && !n.disabled && n.getClientRects().length > 0 : usable(n)) && n.type !== "hidden";
  function card(node) {
    const form = node.form || node.closest("form"), root = form || node.closest('[role="form"],dialog') || document,
      all = Array.from(form ? form.elements : root.querySelectorAll("input,select")).filter(n => n.matches("input,select") && entry(n)),
      found = {};
    for (const [part, name] of Object.entries(TOKENS)) found[part] = all.find(n => token(n).includes(name));
    for (const [part, like] of Object.entries(PARTS))
      found[part] ||= all.find(n => !Object.values(found).includes(n) && !token(n).some(t => t.startsWith("cc-") || t === "one-time-code") && like.test([n.name, n.id].join(" ")));
    // A name or a date alone is no card.
    return found.number && (found.expiry || found.year || found.code) ? found : null;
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
  let spot;
  const aim = n => { target = n; const at = n.getBoundingClientRect(); spot = [at.x, at.y]; };
  // What hangs from a field leaves as soon as the field goes somewhere else.
  addEventListener("scroll", () => {
    if (!target) return;
    const at = target.getBoundingClientRect();
    if (Math.abs(at.x - spot[0]) + Math.abs(at.y - spot[1]) < 3) return;
    target = null;
    send("dismiss");
  }, { capture: true, passive: true });
  addEventListener("focusin", e => {
    if (!e.isTrusted || !usable(e.target)) return;
    const paying = card(e.target);
    if (paying && Object.values(paying).includes(e.target)) {
      if (paying.number.value) return;
      aim(e.target);
      send("card", "", "", "", about(e.target));
      return;
    }
    const group = fields(e.target);
    if (!group && first(e.target)) {
      aim(e.target);
      send("account", "", "", "", about(e.target));
      return;
    }
    if (!group || !(group.user === e.target || group.passwords.includes(e.target))) return;
    const password = group.passwords.find(n => n.type === "password" && !fresh(n));
    if (!password || fresh(e.target) || password.value) return;
    aim(e.target);
    const seen = group.user && !away(group.user), account = seen ? "" : group.account("");
    send("focus", account, "", seen || account ? "" : shown(password), about(e.target));
  }, true);
  addEventListener("input", e => {
    if (!e.isTrusted || !usable(e.target)) return;
    if (pass(e.target)) { edited.add(e.target); if (filled === e.target) filled = null; }
    else if (asks(e.target)) { typed = e.target; told = undefined; }
    // Typing in the field that says who somebody is narrows the list under it.
    // What goes into any other field is nobody's business.
    if (target && e.target === target && !pass(target) && fields(target)?.user === target) {
      const value = target.value.trim();
      send("type", value.length > 320 || /\p{C}/u.test(value) ? "" : value);
      return;
    }
    if (target) { target = null; send("dismiss"); }
  }, true);
  addEventListener("keydown", e => {
    if (!e.isTrusted) return;
    if (e.key === "Escape") { target = null; send("cancel"); }
    if (e.key === "ArrowDown" && target === e.target && !e.isComposing) send("down");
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
    const old = change ? passwords.find(n => n !== chosen && !fresh(n))?.value || "" : "";
    send("save", username, chosen.value, hint === chosen.value ? "" : hint,
      { ...about(chosen), sort: change ? "change" : newFields.length ? "signup" : "login", old });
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
  // A form that is named has to be that very one, with the same fields and the same
  // destination, before anything is written and after each thing that was.
  const same = (node, form) => form === undefined || about(node)?.form === form;
  function fill(username, password, form) {
    if (self !== top || location.origin !== site || !usable(target) || !same(target, form)) return false;
    const node = target, group = fields(node);
    target = null;
    // A first step gets a name, and a password never goes without its field.
    if (password === undefined || !group) {
      if (password !== undefined && form === undefined || group || !first(node)) return false;
      write(node, username);
      return node.value === username;
    }
    const field = group?.passwords.find(n => n.type === "password" && !fresh(n));
    if (!field || field.value || (node !== field && node !== group.user)) return false;
    if (group.user && !(group.user.value && away(group.user))) write(group.user, username);
    if (!usable(field) || field.type !== "password" || fresh(field) || !fields(field)?.passwords.includes(field) || !same(field, form)) return false;
    filled = field;
    edited.delete(field);
    write(field, password);
    return field.value === password;
  }
  function pay(form, holder, number, month, year, code) {
    if (self !== top || location.origin !== site || !target?.isConnected || !same(target, form)) return false;
    const node = target;
    target = null;
    const two = String(month).padStart(2, "0"), four = String(year), found = card(node);
    if (!found || found.number.value) return false;
    const put = (part, value) => {
      const n = found[part];
      if (!n) return true;
      if (!entry(n) || !same(n, form) || card(n)?.[part] !== n) return false;
      if (n instanceof HTMLSelectElement) {
        const option = Array.from(n.options).find(o => [o.value, o.text].some(v => /^\d+$/.test(v.trim()) && [+value, +value % 100].includes(+v)));
        if (!option) return false;
        n.value = option.value;
        n.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
        n.dispatchEvent(new Event("change", { bubbles: true }));
        return true;
      }
      write(n, value);
      // Sites put spaces and slashes of their own in, but no other digits.
      const digits = v => v.replace(/\D/g, "");
      return part === "holder" ? n.value !== "" : digits(n.value) === digits(value);
    };
    const dated = found.expiry?.getAttribute("type") === "month", short = found.year instanceof HTMLInputElement && found.year.maxLength === 2;
    // The number and its code go last, once everything else has been accepted.
    return put("holder", holder) && put("month", two) && put("year", short ? four.slice(2) : four) &&
      put("expiry", dated ? four + "-" + two : found.expiry?.maxLength === 7 || /yyyy/i.test(found.expiry?.placeholder) ? two + "/" + four : two + "/" + four.slice(2)) &&
      put("number", number) && put("code", code);
  }
  // Nothing here says what is in a field. The host asks it right before a fill.
  const look = () => target?.isConnected ? about(target) : null;
  Object.defineProperty(fill, "pay", { value: pay });
  Object.defineProperty(fill, "look", { value: look });
  Object.defineProperty(window, key, { value: fill });
  addEventListener("pagehide", () => { target = null; });
  addEventListener("pointerdown", e => {
    if (e.isTrusted && e.target !== typed) note();
    if (e.isTrusted && target && e.target !== target) {
      target = null;
      send("dismiss");
    }
  }, true);
})();
