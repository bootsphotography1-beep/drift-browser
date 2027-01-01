// Bundled chrome only. Keep account labels and secrets out of HTML strings.
function loginButton(label, action) {
  const b = text("button", label);
  b.type = "button";
  b.onclick = e => { if (e.isTrusted) action(); };
  return b;
}

function showLoginOffer({ site, user, token }) {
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
  // The first login creates a vault. Existing accounts use the sealed menu.
  title.textContent = "Save password?";
  const fields = el('<div class="login-fields"><label>Username<input placeholder="Email or username" autocomplete="off" spellcheck="false"></label><div>Password<span aria-label="Masked password" role="img">&#8226;&#8226;&#8226;&#8226;&#8226;&#8226;&#8226;&#8226;</span></div></div>');
  const field = fields.querySelector("input");
  field.value = user;
  const actions = el('<footer></footer>');
  const commit = loginButton("Save password", () => pick({ save: [token, field.value.trim()] }));
  commit.className = "verify";
  field.oninput = () => { commit.disabled = !field.value.trim(); };
  field.oninput();
  actions.append(loginButton("Never for this site", () => pick({ never: token })), commit);
  box.append(fields, actions);
  document.body.append(box);
}

// The sealed vault owns Settings. The first-save prompt holds no secret.
window.lockPasswords = () => window.vaultPage?.(false);
