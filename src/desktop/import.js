const importPanel = (() => {
  const part = settings.querySelector("[data-section=import]");
  const row = (icon, label, control) =>
    `<label class="reference row"><span class="ic">${glyph(icon).outerHTML}</span><span>${label}</span>${control}</label>`;
  const form = el(`<div class="migration">
    <div class="reference row"><span class="ic">${dab("var(--container)")}</span><span>Container</span><strong class="destination"></strong></div>
    ${row("globe", "Browser", `<span class="choose"><select aria-label="Browser profile"></select>${I.chev}</span>`)}
    <p class="access"></p>
    ${row("pin", "Bookmarks as pinned sites", '<input type="checkbox" name="bookmarks">')}
    ${row("history", "Browsing history", '<input type="checkbox" name="history">')}
    <p>Bookmarks go into a pinned folder. Search history with ${primary}K. Existing pins and history are skipped.</p>
    <div class="import-actions"><button type="button" class="scan">Scan again</button><button type="button" class="commit">Import selected</button></div>
    <div class="notice" role="status"></div>
    <h3>Import from a file</h3>
    <button class="reference row" type="button" data-file="html"><span class="ic">${glyph("folder-open").outerHTML}</span><span>Bookmarks HTML</span><span>Choose file…</span></button>
    <button class="reference row" type="button" data-file="passwords"><span class="ic">${glyph("download").outerHTML}</span><span>Passwords CSV</span><span>Choose file…</span></button>
    <p>Passwords are saved for this container in ${primary === "⌘" ? "Keychain" : "Windows Credential Manager"}. Existing accounts are skipped. Verify your identity to import. Manage saved logins in Passwords. Delete the unencrypted CSV after import.</p>
  </div>`);
  part.querySelector("h2").textContent = "Import from another browser";
  part.append(form);
  const picker = form.querySelector("select"), bookmarks = form.querySelector("[name=bookmarks]"),
    history = form.querySelector("[name=history]"), run = form.querySelector(".commit"),
    status = form.querySelector("[role=status]"), access = form.querySelector(".access");
  let profiles = [], busy = false, current;
  function update() {
    const profile = profiles[picker.selectedIndex];
    picker.disabled = busy || !profiles.length;
    picker.parentNode.classList.toggle("none", !profiles.length);
    bookmarks.disabled = busy || !profile?.bookmarks;
    history.disabled = busy || !profile?.history;
    for (const b of form.querySelectorAll("button")) b.disabled = busy;
    run.disabled = busy || !profile || !(bookmarks.checked || history.checked);
    access.textContent = !profile ? "No local profiles found. You can still choose an exported file below."
      : profile.label === "Safari" && state.mac ? "If Safari blocks access, allow floe in System Settings → Privacy & Security → Full Disk Access, then reopen floe. Or choose a bookmarks HTML file below." : "";
  }
  function select() {
    const profile = profiles[picker.selectedIndex];
    bookmarks.checked = !!profile?.bookmarks;
    history.checked = !!profile?.history;
    reword(status, "");
    update();
  }
  window.browserProfiles = (items) => {
    profiles = items;
    picker.replaceChildren(...(items.length ? items.map(p => text("option", p.label)) : [text("option", "None detected")]));
    select();
  };
  function detect() {
    if (!busy) send("detectBrowsers");
  }
  function start(source) {
    if (busy) return;
    busy = true;
    reword(status, "Importing…");
    update();
    send({ import: [state.current, source] });
  }
  window.importFinished = (report, id) => {
    busy = false;
    update();
    if (!report || id !== state.current) {
      reword(status, "");
      if (report) window.notice("Import finished in " + state.spaces.find(s => s[0] === id)?.[1]);
      return;
    }
    const { bookmarks: b, history: h, passwords: p, warnings } = report;
    const counts = p != null ? `${p} password${p === 1 ? "" : "s"}`
      : `${b} bookmark${b === 1 ? "" : "s"}, ${h} history ${h === 1 ? "entry" : "entries"}`;
    reword(status, [b || h || p || !warnings.length ? "Imported " + counts + "." : "", ...warnings].join(" ").trim());
  };
  picker.onchange = select;
  bookmarks.onchange = history.onchange = update;
  form.querySelector(".scan").onclick = detect;
  run.onclick = () => start({ browser: { index: picker.selectedIndex, bookmarks: bookmarks.checked, history: history.checked } });
  for (const b of form.querySelectorAll("[data-file]")) b.onclick = () => start(b.dataset.file);
  update();
  return {
    detect,
    destination() {
      if (current !== state.current && !busy) status.textContent = "";
      current = state.current;
      form.querySelector(".destination").textContent = state.spaces.find(s => s[0] === current)?.[1] || "Personal";
    },
  };
})();
