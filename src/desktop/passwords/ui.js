// Bundled chrome only. Keep account labels and secrets out of HTML strings.
const verifierName = navigator.platform.includes("Mac") ? "Touch ID" : "Windows Hello";
function loginButton(label, action) {
  const b = text("button", label);
  b.type = "button";
  b.onclick = e => { if (e.isTrusted) action(); };
  return b;
}

function showLoginOffer({ site, user, users, save, token, name }) {
  const box = el('<section class="login-offer" role="dialog" aria-labelledby="login-title"></section>');
  const header = el('<div><strong id="login-title"></strong></div>');
  const close = button("Dismiss", () => finish());
  close.append(glyph("close"));
  header.prepend(glyph("key-round"));
  header.append(close);
  const title = header.querySelector("strong");
  const address = text("bdi", site);
  address.title = site;
  box.append(header, address);
  const pick = action => finish({ password: action });
  if (save) {
    // A constant mask keeps both the secret and its length out of chrome.
    const fields = el('<div class="login-fields"><label>Username<input placeholder="Email or username" autocomplete="off" spellcheck="false"></label><div>Password<span aria-label="Masked password" role="img">&#8226;&#8226;&#8226;&#8226;&#8226;&#8226;&#8226;&#8226;</span></div></div>');
    const field = fields.querySelector("input");
    field.value = user;
    const actions = el('<footer></footer>');
    const commit = loginButton("", () => pick({ save: [token, field.value.trim()] }));
    commit.className = "verify";
    field.oninput = () => {
      const update = users.includes(field.value.trim());
      title.textContent = update ? "Update password?" : "Save password?";
      commit.textContent = update ? "Update password" : "Save password";
      commit.disabled = !field.value.trim();
    };
    field.oninput();
    actions.append(loginButton("Never for this site", () => pick({ never: token })), commit);
    box.append(fields, actions);
  } else {
    // A name alone is no secret and needs no verification.
    title.textContent = name ? "Choose an account" : "Fill with " + verifierName;
    const choices = el('<div class="login-choices"></div>');
    users.forEach((name, i) => {
      const b = loginButton("", () => pick({ fill: [token, i] }));
      b.append(glyph("lock"), text("bdi", name));
      choices.append(b);
    });
    box.append(choices);
  }
  document.body.append(box);
}

(() => {
  const part = settings.querySelector("[data-section=passwords]");
  const request = password => send({ password });
  function row(icon, name, value, action) {
    const n = loginButton("", action);
    n.className = "reference row";
    const ic = el('<span class="ic"></span>');
    ic.append(glyph(icon));
    n.append(ic, text("span", name), text("span", value));
    return n;
  }
  const unlock = row("lock", "Saved logins", "Unlock with " + verifierName, () => {
    if (token) window.lockPasswords(true);
    else request("unlock");
  });
  const link = row("download", "Import passwords", "Passwords CSV", () => {
    settingsPart("import");
    settings.querySelector('[data-file="passwords"]').focus();
  });
  const list = el('<div class="login-list"></div>');
  const search = el('<label class="command-search"><input type="search" aria-label="Search passwords" placeholder="Search sites or usernames" autocomplete="off" spellcheck="false"></label>');
  const query = search.querySelector("input");
  search.prepend(glyph("search"));
  const group = el('<div class="login-manager"></div>');
  group.append(unlock, search, list, link);
  part.append(group, text("p", "Each container has its own logins. Choose an account on a sign-in page and verify with your device to fill it. Anyone with clipboard access can read a copied password."));
  let timer, hide, token, entries = [];
  function closeEditor() {
    const editor = list.querySelector(".login-editor");
    if (!editor) return;
    for (const input of editor.querySelectorAll("input")) input.value = "";
    editor.remove();
  }
  function mask() {
    clearTimeout(hide);
    closeEditor();
    for (const n of list.querySelectorAll("output")) n.textContent = "••••••••";
  }
  function edit(item, i, user) {
    mask();
    const editor = el('<div class="login-editor"><div class="login-fields"><label>Username<input autocomplete="off" spellcheck="false"></label><label>New password<input type="password" autocomplete="new-password" placeholder="Leave blank to keep current"></label></div><div class="login-tools"></div></div>');
    const [name, password] = editor.querySelectorAll("input");
    name.value = user;
    const save = loginButton("Save changes", () => {
      if (!token || save.disabled) return;
      request({ edit: [token, i, name.value.trim(), password.value] });
      closeEditor();
    });
    editor.oninput = () => {
      const value = name.value.trim();
      save.disabled = !value || value === password.value || (value === user && !password.value);
    };
    editor.oninput();
    editor.onkeydown = e => {
      if (e.key === "Escape") { e.stopPropagation(); closeEditor(); }
    };
    editor.lastChild.append(loginButton("Cancel", closeEditor), save);
    item.append(editor);
    name.focus();
  }
  window.lockPasswords = notify => {
    clearTimeout(timer);
    mask();
    token = null;
    entries = [];
    search.hidden = true;
    query.value = "";
    list.replaceChildren();
    unlock.lastChild.textContent = "Unlock with " + verifierName;
    if (notify) request("lock");
  };
  window.lockPasswords();
  query.oninput = () => {
    mask();
    list.replaceChildren();
    const term = query.value.toLowerCase().trim();
    entries.forEach(([site, user], i) => {
      if (![site, user].some(s => s.toLowerCase().includes(term))) return;
      const item = el('<div class="row"><div class="reference"><span class="ic"></span><span></span><output></output></div><div class="login-tools"></div></div>');
      const head = item.firstChild, tools = item.lastChild;
      head.firstChild.append(glyph("key-round"));
      head.children[1].append(text("bdi", site), text("bdi", user));
      head.lastChild.textContent = "••••••••";
      head.lastChild.dataset.login = i;
      const act = name => { mask(); request({ [name]: [token, i] }); };
      const remove = loginButton("Delete", () => {
        if (remove.dataset.confirm) return act("delete");
        remove.dataset.confirm = "yes";
        remove.textContent = "Confirm delete";
        remove.focus({ preventScroll: true });
        remove.onblur = () => { delete remove.dataset.confirm; remove.textContent = "Delete"; };
      });
      remove.className = "remove-login";
      // WebKit otherwise blurs the focused button on the second press,
      // canceling confirmation before it can dispatch the click.
      remove.onmousedown = e => {
        if (remove.dataset.confirm && e.button === 0) e.preventDefault();
      };
      tools.append(loginButton("Show", () => act("reveal")), loginButton("Copy", () => act("copy")),
        loginButton("Edit", () => edit(item, i, user)), remove);
      list.append(item);
    });
    if (!list.childElementCount) list.append(text("p", entries.length ? "No matching logins." : "No logins saved in this container."));
  };
  window.savedLogins = (space, tab, key, rows) => {
    if (state.current !== space || state.active !== tab || openPage !== "passwords") return;
    clearTimeout(timer);
    token = key;
    entries = rows;
    unlock.lastChild.textContent = "Lock";
    search.hidden = false;
    query.oninput();
    query.focus({ preventScroll: true });
    timer = setTimeout(() => window.lockPasswords(true), 60000);
  };
  window.revealLogin = (key, index, value) => {
    if (token !== key || openPage !== "passwords" || document.hidden) return;
    mask();
    const output = list.querySelector('[data-login="' + index + '"]');
    if (output) output.textContent = value;
    hide = setTimeout(mask, 15000);
  };
  window.addEventListener("blur", mask);
  document.addEventListener("visibilitychange", () => { if (document.hidden && token) window.lockPasswords(true); });
})();
