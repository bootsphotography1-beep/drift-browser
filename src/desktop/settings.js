/* Settings. A quiet list of sections, and rows on three strict columns: an icon,
   a label and the current value. A row opens in place. Its choices stand on the
   same columns, and a drawn check marks the one in use. */
const HEARD = [
  ["friend", "Friend"],
  ["x", "X"],
  ["youtube", "YouTube"],
  ["reddit", "Reddit"],
  ["search", "Search"],
  ["other", "Other"],
];
// The name of the face the system draws its own windows in.
const SYSTEM = navigator.platform.includes("Mac") ? "SF Pro" : "Segoe UI";
const PICKS = {
  appearance: ["sun-moon", "Appearance", [["system", "System"], ["light", "Light"], ["dark", "Dark"]]],
  theme: ["droplet", "Ink", null],
  font: ["type", "Font", [["plain", SYSTEM], ["work", "Work Sans"], ["book", "Literata"], ["pencil", "Klee One"]]],
  clarity: ["blend", "Glass clarity", null],
  glass: ["blend", "Material", [["1", "Glass"], ["0", "Solid"]]],
  tabs: ["panels-top-left", "Tabs", [["side", "Side"], ["top", "Top"]]],
  side: ["sidebar", "Sidebar", [["overlay", "Overlay"], ["push", "Dock"]]],
  search: ["search", "Search", Object.entries(ENGINES)],
  heard: ["message-circle", "Heard from", HEARD],
};
const SECTIONS = [
  ["look", "Look", ["appearance", "theme", "font", "glass", "clarity"]],
  ["browsing", "Browsing", ["tabs", "side", "search"]],
  ["boxes", "Containers", []],
  ["setup", "Setup", ["heard"]],
  ["commands", "Commands", []],
  ["import", "Import", []],
];
const lineOf = (icon, name, value = "", opens = true) =>
  `<button type="button" class="line"${opens ? ' aria-expanded="false"' : ""}><span class="ic">${icon}</span><span class="name">${name}</span><span class="value">${value}</span></button>`;
const rowOf = (key, line, more) =>
  `<div class="row" data-row="${key}">${line}<div class="more" inert><div>${more}</div></div></div>`;
const choicesOf = (k, label, list) =>
  group(
    "choices",
    label,
    ...list.map(([v, t]) =>
      radio(k, v, `<span${k === "font" ? ` data-face="${v}"` : ""}>${t}</span>${I.check}`, "choice", t),
    ),
  );

const settings = el(`<div class="set"><div class="in">
<nav aria-label="Settings"><h1>Settings</h1><div class="toc"><i aria-hidden="true"></i>${SECTIONS.map(
  ([id, name]) => `<button type="button" data-to="${id}">${name}</button>`,
).join("")}</div></nav>
<div class="body">${SECTIONS.map(
  ([id, name, keys]) => `<section data-section="${id}" aria-labelledby="set-${id}"${["commands","import"].includes(id) ? " hidden" : ""}><h2 id="set-${id}">${name}</h2>${keys
    .map((k) => {
      const [icon, label, list] = PICKS[k];
      return rowOf(
        k,
        lineOf(glyph(icon).outerHTML, label),
        k === "clarity" ? claritySlider() : list ? choicesOf(k, label, list) : group("inks", label, ...inkTiles()),
      );
    })
    .join("")}</section>`,
).join("")}</div></div></div>`);
settings
  .querySelector("[data-section=setup]")
  .append(
    el(
      `<div class="row" id="replay">${lineOf(glyph("rotate-ccw").outerHTML, "Replay setup", "", false)}</div>`,
    ),
  );
wireChoices(settings);
const replayBtn = settings.querySelector("#replay button");
replayBtn.setAttribute("aria-label", "Replay setup, keeps your choices");
replayBtn.onclick = () => send("replay");

/* ---------- rows that open in place ---------- */
function openRow(row, open = !row.classList.contains("open")) {
  for (const other of settings.querySelectorAll(".row.open")) if (other !== row && open) openRow(other, false);
  if (row.classList.contains("open") === open) return;
  const more = row.querySelector(".more");
  if (row.dataset.box !== undefined && open)
    more.firstChild.replaceChildren(
      boxForm(state.spaces.find((s) => s[0] === +row.dataset.box), (action) => {
        if (action) send(action);
        openRow(row, false);
        row.querySelector(".line").focus();
      }),
    );
  row.classList.toggle("open", open);
  row.querySelector(".line").setAttribute("aria-expanded", open);
  more.inert = !open;
  if (open) {
    (more.querySelector("input") || more.querySelector("[tabindex='0']"))?.focus({ preventScroll: true });
    // Wait for both trays when switching rows. A closed tray must never steal scroll.
    const motion = [...settings.querySelectorAll(".more")].flatMap((tray) => tray.getAnimations());
    Promise.allSettled(motion.map((animation) => animation.finished)).then(() => {
      if (row.isConnected && !more.inert && row.contains(document.activeElement))
        row.scrollIntoView({ block: "nearest", behavior: reduced() ? "auto" : "smooth" });
    });
  }
}
function settingsPart(id) {
  const separate = id === "commands" || id === "import";
  for (const section of settings.querySelectorAll("section")) {
    const key = section.dataset.section;
    section.hidden = separate ? key !== id : key === "commands" || key === "import" || (key === "boxes" && !state.containers);
  }
  settings.classList.toggle("separate", separate);
  here(id);
  chosenPart = performance.now();
  const part = settings.querySelector(`[data-section=${id}]`);
  if (separate) {
    settings.scrollTop = 0;
    if (id === "commands") {
      commandReference(part);
      part.querySelector("input").focus({ preventScroll: true });
    } else importPanel.detect();
  } else {
    settings.scrollTo({ top: part.offsetTop - settings.querySelector("section").offsetTop, behavior: reduced() ? "auto" : "smooth" });
  }
}
settings.addEventListener("click", (e) => {
  const line = e.target.closest(".line[aria-expanded]");
  if (line) openRow(line.parentNode);
  const to = e.target.closest("[data-to]");
  if (to) settingsPart(to.dataset.to);
});
settings.addEventListener("keydown", (e) => {
  const row = e.target.closest(".row.open");
  if (e.key === "Escape" && row) {
    e.stopPropagation();
    openRow(row, false);
    row.querySelector(".line").focus();
  } else if (["ArrowDown", "ArrowUp"].includes(e.key) && e.target.matches(".line")) {
    e.preventDefault();
    const lines = [...settings.querySelectorAll(".line")].filter((n) => n.offsetParent);
    lines[lines.indexOf(e.target) + (e.key === "ArrowDown" ? 1 : -1)]?.focus();
  }
});
/* The marker follows the page. The line it looks at moves from the top of the
   window to the bottom, so the last short section gets its turn too. */
let chosenPart = -1e4;
function here(id) {
  const tabs = [...settings.querySelectorAll(".toc button:not([hidden])")],
    i = Math.max(0, tabs.findIndex((b) => b.dataset.to === id));
  tabs.forEach((b, k) => b.setAttribute("aria-current", k === i));
  settings.querySelector(".toc").style.setProperty("--i", i);
}
function follow() {
  const far = settings.scrollHeight - settings.clientHeight,
    at = settings.scrollTop + (settings.clientHeight * settings.scrollTop) / Math.max(1, far),
    parts = [...settings.querySelectorAll("section:not([hidden])")];
  here(parts.findLast((s) => s.offsetTop - parts[0].offsetTop - 16 <= at).dataset.section);
}
settings.addEventListener("scroll", () => performance.now() - chosenPart < 900 || follow(), { passive: true });
settings.addEventListener("focusin", (e) => {
  const part = e.target.closest("section");
  if (part && settings.scrollHeight <= settings.clientHeight + 1) here(part.dataset.section);
});
here("look");

/* ---------- current values ---------- */
// A new value comes into focus where the old one was.
function sharpen(node, from = 0.96) {
  if (reduced() || !node.offsetParent) return;
  node.animate(
    [
      { opacity: 0, ...blurred(4), transform: `scale(${from})` },
      { opacity: 1, ...blurred(0), transform: "none" },
    ],
    { duration: 220, easing: floeCurve.CSS },
  );
}
function showValues(selected) {
  for (const [k, [, , list]] of Object.entries(PICKS)) {
    const value = settings.querySelector(`[data-row=${k}] .value`),
      now = String(selected[k] ?? "");
    if (value.dataset.now === now) continue;
    const first = value.dataset.now === undefined;
    value.dataset.now = now;
    if (k === "clarity") {
      value.textContent = clarityLabel(+now);
    } else if (k === "theme") {
      const t = THEMES[now];
      value.innerHTML = `${swatch(t)}<span class="k" lang="ja">${t.kanji}</span>`;
      value.setAttribute("aria-label", `${t.name}, ${t.gloss}`);
    } else {
      const found = list.find(([v]) => v === now)?.[1];
      value.textContent = found || "—";
      if (found) value.removeAttribute("aria-label");
      else value.setAttribute("aria-label", "Not answered");
    }
    if (!first) sharpen(value);
  }
  settings.querySelector("[data-row=clarity]").hidden = !glass;
  settings.querySelector("[data-row=side]").classList.toggle("shut", TOP());
}
function showBoxes() {
  importPanel.destination();
  const part = settings.querySelector("[data-section=boxes]");
  settings.querySelector("[data-to=boxes]").hidden = !state.containers;
  part.hidden = !state.containers || settings.classList.contains("separate");
  if (!state.containers) return;
  const rows = new Map([...part.querySelectorAll("[data-box]")].map((r) => [r.dataset.box, r]));
  const make = (id, line) => {
    const row = el(rowOf("box", line, ""));
    row.dataset.box = id;
    return row;
  };
  if (!rows.size) {
    part.append(make("", lineOf(glyph("plus").outerHTML, "New container")));
    rows.set("", part.lastChild);
  }
  const add = rows.get("");
  rows.delete("");
  for (const [id, name, color, count] of state.spaces) {
    let row = rows.get(String(id));
    if (!row) add.before((row = make(id, lineOf("", ""))));
    rows.delete(String(id));
    const [ic, label, value] = row.firstChild.children,
      paint = dab(`var(--box-${color})`);
    if (ic.dataset.c !== color) {
      ic.dataset.c = color;
      ic.innerHTML = paint;
    }
    if (label.textContent !== name) label.textContent = name;
    const tabs = `${count} ${count === 1 ? "tab" : "tabs"}`;
    if (value.textContent !== tabs) value.textContent = tabs;
  }
  for (const gone of rows.values()) gone.remove();
}
