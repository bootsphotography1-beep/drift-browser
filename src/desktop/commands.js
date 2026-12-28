// A reference also lists contextual commands when no tabs or panes are open.
// Only actual bindings get keycaps. Everything else names its entry point.
function commandReference(part) {
  if (part.querySelector("input")) return;
  part.querySelector("h2").textContent = "Commands & shortcuts";
  const search = el(`<label class="command-search">${glyph("search").outerHTML}<input type="search" aria-label="Search commands and shortcuts" placeholder="Search commands or keys" autocomplete="off" spellcheck="false"></label>`);
  const input = search.querySelector("input");
  const empty = text("p", "No matching commands. Try a key or a different name.");
  empty.setAttribute("role", "status");
  part.append(search);
  const mod = primary === "⌘" ? "⌘" : "Ctrl", arrows = "← ↑ ↓ →";
  const groups = [];
  function group(title, icon, commands) {
    const list = el('<div class="command-group"></div>');
    list.append(text("h3", title));
    const items = commands.map(([label, binding, aliases = "", symbol = icon]) => {
      const row = el(`<div class="reference row"><span class="ic">${glyph(symbol).outerHTML}</span></div>`);
      const value = el('<span class="binding"></span>');
      const keys = binding.replace("Mod", mod);
      if (keys.startsWith("@")) value.textContent = keys.slice(1);
      else {
        for (const k of keys.split(" ")) {
          if (k === "/") {
            value.append(text("span", "or"));
            continue;
          }
          const key = text("kbd", k);
          if (k === "⌘") key.setAttribute("aria-label", "Command");
          value.append(key);
        }
      }
      row.append(text("span", label), value);
      list.append(row);
      return { row, keys: normalize(keys), match: normalize([title,label,keys,aliases].join(" ")) };
    });
    groups.push({ list, items });
    part.append(list);
  }
  function normalize(s) {
    return s.toLowerCase().replace(/\bcommand\b(?=\s*(?:\+|\S$))|\bcmd\b|\bcontrol\b|\bctrl\b|⌘/g, " mod ")
      .replace(/\s*\+\s*(?=\S)/g, " ").replace(/\s+/g," ").trim();
  }
  group("Search & navigation", "search", [
    ["Search commands, tabs and history", "Mod K", "command palette"],
    ["Edit address or search", "Mod L", "omnibox location url"],
    ["Go back", "Mod [", "", "back"], ["Go forward", "Mod ]", "", "forward"],
    ["Reload page", "Mod R", "refresh", "reload"],
    ["Zoom in", "Mod +", "plus =", "plus"], ["Zoom out", "Mod -", "minus", "minus"],
    ["Reset zoom", "Mod 0", "actual size", "rotate-ccw"],
  ]);
  group("Tabs & folders", "folder", [
    ["New tab", "Mod T", "open", "plus"], ["Close tab or popup", "Mod W", "", "close"],
    ["Reopen closed tab", "@Palette", "restore", "undo-2"],
    ["Select an open tab", "@Palette"], ["Pin or unpin tab", "@Palette", "pinned tabs", "pin"],
    ["Close all unpinned tabs", "@Palette"],
    ["Create folder", "@Palette", "", "folder-plus"], ["Pin folder", "@Palette", "pinned", "pin"],
    ["Unpin, rename or delete folder", "@Folder menu"],
    ["Move into or out of folder", "@Tab menu"], ["Expand or collapse folder", "@Folder name"],
    ["Keep folder name", "Enter"], ["Cancel rename or drag", "Esc"],
  ]);
  group("Split View", "split", [
    ["Open or exit Split View", "Mod D", "split screen toggle"],
    ["Split with another tab", "@Palette"], ["Take pane out of split", "@Palette", "unsplit"],
    ["Swap panes", "@Pane menu"], ["Switch to horizontal or vertical", "@Pane menu", "stack"],
    ["Unsplit or close pane", "@Pane menu"], ["Move pane from its handle", arrows, "arrow keys"],
    ["Resize at divider", arrows, "arrow keys"], ["Center divider", "@Double-click"],
  ]);
  group("Containers", "layers", [
    ["New container", "@Palette", "create"], ["Switch container", "@Palette"],
    ["Move tab to container and reload", "@Palette"],
    ["Rename, recolor or delete container", "@Settings", "edit"],
    ["Switch in top bar", "← →", "arrow keys"], ["Open top bar menu", "↓"],
    ["Open sidebar container menu", "↑ ↓"],
  ]);
  group("Sidebar & appearance", "sidebar", [
    ["Toggle sidebar", "Mod S", "hide dock show change sidebar mode"],
    ["Float sidebar or make room for it", "@Palette", "overlay push"],
    ["Move tabs to top or side", "@Palette"], ["Use solid paper or frosted glass", "@Palette"],
    ["Change ink", "@Palette", Object.values(THEMES).map(t => t.name + " " + t.gloss).join(" "), "droplet"],
    ["Open Settings", "Mod ,", "preferences", "settings"],
    ["Replay setup", "@Palette", "onboarding"], ["Import from another browser", "@Settings"],
    ["Quit floe", "Mod Q", "exit", "close"],
  ]);
  group("Downloads & media", "download", [
    ["Open downloads", "Mod J"], ["Cancel, open or show file", "@Downloads", "folder finder explorer"],
    ["Clear completed downloads", "@Downloads"],
    ["Go to playing tab", "@Mini player", "", "sound"],
    ["Play or pause", "@Mini player", "", "play"], ["Next track", "@Mini player", "skip", "next"],
    ["Mute or unmute", "@Mini player", "", "sound"],
  ]);
  group("Menus & controls", "settings", [
    ["Select a command or menu item", "↑ ↓", "arrow keys"],
    ["Run command or confirm", "Enter", "return"], ["Dismiss or cancel", "Esc", "escape"],
    ["First or last menu item", "Home / End"], ["Choose by name", "@Type in menu"],
    ["Activate menu item", "Space"], ["Leave menu", "Tab"],
    ["Move between Settings rows", "↑ ↓"], ["Change selected option", arrows, "arrow keys"],
    ["Move widget by its grip", arrows], ["Move widget farther", "Shift " + arrows],
    ["Add or remove widgets", "@New tab"], ["Connect or disconnect Canvas", "@New tab"],
    ["Skip opening film", "Esc / Enter / Space"],
  ]);
  group("Editing", "type", [
    ["Undo", "Mod Z"], ["Redo", mod === "⌘" ? "Mod Shift Z" : "Mod Y"],
    ["Cut", "Mod X"], ["Copy", "Mod C"], ["Paste", "Mod V"], ["Select all", "Mod A"],
  ]);
  part.append(empty);
  input.oninput = () => {
    const query = normalize(input.value), terms = query.split(" ");
    for (const { list, items } of groups) {
      for (const { row, keys, match } of items)
        row.hidden = /^mod(?: |$)/.test(query) ? !keys.startsWith(query) : !terms.every(term => match.includes(term));
      list.hidden = items.every(item => item.row.hidden);
    }
    empty.hidden = groups.some(group => !group.list.hidden);
    settings.scrollTop = 0;
  };
  input.onkeydown = (e) => {
    if (e.key !== "Escape") return;
    e.stopPropagation();
    if (input.value) {
      e.preventDefault();
      input.value = "";
      input.oninput();
    } else settings.querySelector("[data-to=commands]").focus();
  };
  input.oninput();
}
