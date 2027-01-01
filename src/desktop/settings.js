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
  scene: ["image", "Background", null],
  icon: ["flower", "New tab icon", null],
  font: ["type", "Font", [["plain", SYSTEM], ["work", "Work Sans"], ["book", "Literata"], ["pencil", "Klee One"]]],
  clarity: ["blend", "Glass clarity", null],
  glass: ["layers", "Material", [["1", "Glass"], ["0", "Solid"]]],
  tabs: ["panels-top-left", "Tabs", [["side", "Side"], ["top", "Top"]]],
  side: ["sidebar", "Sidebar", [["overlay", "Overlay"], ["push", "Dock"]]],
  search: ["search", "Search", Object.entries(ENGINES)],
  heard: ["message-circle", "Heard from", HEARD],
};
const macBrowser = navigator.platform.includes("Mac");
const SECTIONS = [
  ...(macBrowser ? [["general", "General", []]] : []),
  ["look", "Look", ["appearance", "theme", "scene", "icon", "font", "glass", "clarity"]],
  ["browsing", "Browsing", ["tabs", "side", "search"]],
  ["boxes", "Containers", []],
  ["setup", "Setup", ["heard"]],
  ["passwords", "Passwords &amp; Cards", []],
  ["security", "Security", []],
  ["commands", "Commands", []],
  ["import", "Import", []],
];
// These open on their own instead of as a part of the long page.
const PAGES = ["passwords", "security", "commands", "import"];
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

// The places side by side, and one's own picture below them. The choice of it is
// only there once there is a picture (showOwn).
const placeTile = (k) =>
  radio("scene", k, `<span class="view"><canvas></canvas>${I.check}</span><span>${PLACES[k].name}</span>`, "tile", PLACES[k].name);
const placeTiles = () =>
  `<div class="places">${group("scenes", "Background", ...Object.keys(PLACES).filter((k) => k !== "custom").map(placeTile))}
    <button type="button" class="add">${I.plus}<span>Add a picture</span></button>
    <input type="file" accept="image/*" hidden tabindex="-1" aria-label="Choose a picture">
    <div class="acts"><button type="button" class="other">Choose another picture</button><button type="button" class="erase">Remove picture</button></div></div>`;
const iconTiles = () =>
  group(
    "glyphs",
    "New tab icon",
    radio("icon", "auto", `<span class="mark">${glyph("image").outerHTML}</span><span>Match</span>`, "tile", "Match the background"),
    ...Object.entries(TAB_ICONS).map(([k, [name, svg]]) => radio("icon", k, `<span class="mark">${svg}</span><span>${name}</span>`, "tile", name)),
  );
// Small windows, in the paper of the ink that is chosen (paintLooks).
const LOOKS = { system: ["light", "dark"], light: ["light"], dark: ["dark"] };
const lookTiles = () =>
  group(
    "looks",
    "Appearance",
    ...PICKS.appearance[2].map(([v, t]) =>
      radio("appearance", v, `<span class="view">${LOOKS[v].map((tone) => `<i class="${tone}"></i>`).join("")}</span><span>${t}</span>`, "tile", t),
    ),
  );
function paintLooks(theme) {
  const n = settings.querySelector(".looks");
  for (const tone of ["light", "dark"])
    for (const part of ["sidebar", "raised", "ink", "accent"]) n.style.setProperty(`--${tone}-${part}`, theme[tone][part]);
}
const MORE = {
  appearance: lookTiles,
  clarity: () => claritySlider(),
  scene: placeTiles,
  icon: iconTiles,
  theme: () => group("inks", PICKS.theme[1], ...inkTiles()),
};

const settings = el(`<div class="set"><div class="in">
<nav aria-label="Settings"><h1>Settings</h1><div class="toc"><i aria-hidden="true"></i>${SECTIONS.map(
  ([id, name]) => `<button type="button" data-to="${id}">${name}</button>`,
).join("")}</div></nav>
<div class="body">${SECTIONS.map(
  ([id, name, keys]) => `<section data-section="${id}" aria-labelledby="set-${id}"${PAGES.includes(id) ? " hidden" : ""}><h2 id="set-${id}">${name}</h2>${keys
    .map((k) => {
      const [icon, label, list] = PICKS[k];
      return rowOf(
        k,
        lineOf(glyph(icon).outerHTML, label),
        MORE[k]?.() ?? choicesOf(k, label, list),
      );
    })
    .join("")}</section>`,
).join("")}</div></div></div>`);
settings
  .querySelector("[data-section=setup]")
  .append(
    el(
      `<div class="row" id="replay">${lineOf(glyph("rotate-ccw").outerHTML, "Replay the tour", "", false)}</div>`,
    ),
  );
/* The host says how far an import from Safari is (macos_safari.rs). If macOS keeps
   Safari closed, the tour has a screen for that and is told the same. */
window.safariImport = (now, info = {}) => {
  if (now === "done") state.safari = { ...state.safari, imported: true };
  tour.safari(now, info);
  settings.safari?.(now, info);
};
if (macBrowser) {
  const row = el(`<div class="row" id="default-browser">
    ${lineOf(glyph("globe").outerHTML, "Default browser", "Checking…", false)}
  </div>`);
  const bring = el(`<div class="row" id="bring-sign-ins">${lineOf(glyph("key-round").outerHTML, "Bring sign-ins from Safari", "Import", false)}</div>`),
    bringer = bring.querySelector("button"),
    came = el('<small role="status" hidden></small>');
  bring.querySelector(".name").append(came);
  bringer.onclick = () => send({ fromSafari: "import" });
  settings.safari = (now, info) => {
    const { count = 0, names = [], into } = info,
      more = count - names.length;
    came.textContent =
      now === "done" ? `Brought over sign-ins for ${count.toLocaleString()} ${count === 1 ? "site" : "sites"}: ${names.join(", ")}${more ? ` and ${more.toLocaleString()} more` : ""}.${into ? ` They are in ${into}.` : ""}`
      : now === "none" ? "floe found no saved sign-ins in Safari."
      : now === "unread" ? "That didn’t work. Nothing in Safari was changed. Try once more."
      : "";
    came.hidden = !came.textContent;
    bringer.disabled = now === "busy";
    settings.tellSafari(now === "busy");
  };
  settings.tellSafari = (busy) => (bring.querySelector(".value").textContent = busy ? "Importing…" : state?.safari?.imported ? "Import again" : "Import");
  settings.querySelector("[data-section=general]").append(row, bring);
  const button = row.querySelector("button"), value = row.querySelector(".value");
  const status = el(`<small>Checking macOS…</small>`);
  row.querySelector(".name").append(status);
  value.setAttribute("aria-live", "polite");
  button.disabled = true;
  let pending = false, manual = false;
  window.browserStatus = (current, finished) => {
    if (finished) pending = false;
    if (pending) return;
    manual = !current && (finished || manual);
    button.disabled = current;
    status.textContent = current ? "floe is your default browser" : "floe isn’t your default browser";
    value.textContent = current ? "Default" : manual ? "Open System Settings" : "Set as default";
    button.title = manual ? "Choose floe in Desktop & Dock → Default web browser" : "";
  };
  button.onclick = () => {
    if (manual) return send("browserSettings");
    pending = button.disabled = true;
    value.textContent = "Waiting for macOS…";
    send("setDefaultBrowser");
  };
  window.addEventListener("focus", () => {
    if (settings.isConnected) send("browserStatus");
  });
}
const clearRow = el(rowOf("clear", lineOf(glyph("trash-2").outerHTML, "Clear browsing data"), ""));
settings.querySelector("[data-section=browsing]").append(clearRow);
wireChoices(settings);
const replayBtn = settings.querySelector("#replay button");
replayBtn.setAttribute("aria-label", "Replay the tour, keeps your choices");
replayBtn.onclick = () => send("replay");

/* ---------- the background ---------- */
const backdrops = settings.querySelector(".places"),
  pickFile = backdrops.querySelector("input");
backdrops.addEventListener("click", (e) => {
  if (e.target.closest(".add, .other")) pickFile.click();
  if (e.target.closest(".erase")) {
    own.remove();
    backdrops.querySelector("[aria-checked=true], .tile").focus();
  }
});
pickFile.onchange = () => {
  const [file] = pickFile.files;
  if (file) own.save(file);
  pickFile.value = ""; // the same file can be chosen again
};
// Small views are asked for when the row opens for the first time.
function showPlaces() {
  for (const tile of backdrops.querySelectorAll("[data-k=scene]")) {
    const n = tile.querySelector("canvas"),
      k = tile.dataset.v,
      want = k === "custom" ? String(state.backdrop) : k;
    if (n.dataset.has === want) continue;
    n.dataset.has = want;
    if (k !== "custom") send({ sky: k + "/small" });
    else own.get().then((found) => found?.img && frame(k, found.img));
  }
}
function frame(k, img) {
  const n = backdrops.querySelector(`[data-v=${k}] canvas`);
  if (!n) return;
  n.width = 320;
  n.height = 200;
  own.cover(n.getContext("2d"), img, 0, 0, 320, 200);
  n.classList.add("there");
}
async function receiveSmall(name, data) {
  const img = new Image();
  img.src = "data:image/webp;base64," + data;
  await img.decode();
  frame(name.split("/")[0], img);
}
// One's own picture is a choice like the others as long as it exists.
function showOwn() {
  const list = backdrops.querySelector(".scenes"),
    tile = list.querySelector("[data-v=custom]"),
    there = !!state.backdrop;
  if (there && !tile) list.append(el(placeTile("custom")));
  if (!there && tile) tile.remove();
  backdrops.classList.toggle("own", there);
  if (settings.querySelector("[data-row=scene]").classList.contains("open")) showPlaces();
}

/* ---------- rows that open in place ---------- */
// Clearing is for the container that is open, and says which one that is.
function clearForm(close) {
  const id = state.current,
    name = state.spaces.find((s) => s[0] === id)?.[1],
    form = el(`<form class="boxform erasing"><p></p>
      <div class="acts"><button type="button" class="cancel" tabindex="0">Cancel</button><button class="save">Clear browsing data</button></div></form>`);
  form.dataset.of = id;
  form.querySelector("p").textContent = `Clear browsing data in “${name}”? This deletes its history, searches, cookies, site data and cache, and signs you out of sites. Open tabs reload. Saved passwords, tabs and other containers stay.`;
  form.querySelector(".cancel").onclick = () => close();
  form.onsubmit = (e) => {
    e.preventDefault();
    close({ clearData: id });
  };
  return form;
}
function openRow(row, open = !row.classList.contains("open")) {
  for (const other of settings.querySelectorAll(".row.open")) if (other !== row && open) openRow(other, false);
  if (row.classList.contains("open") === open) return;
  const more = row.querySelector(".more");
  const close = (action) => {
    if (action) send(action);
    openRow(row, false);
    row.querySelector(".line").focus();
  };
  if (row.dataset.box !== undefined && open)
    more.firstChild.replaceChildren(boxForm(state.spaces.find((s) => s[0] === +row.dataset.box), close));
  if (row === clearRow && open) more.firstChild.replaceChildren(clearForm(close));
  if (row.dataset.row === "scene" && open) showPlaces();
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
let openPage = "";
function settingsPart(id) {
  if (openPage === "passwords" && id !== openPage) window.lockPasswords(true);
  const separate = PAGES.includes(id);
  for (const section of settings.querySelectorAll("section")) {
    const key = section.dataset.section;
    section.hidden = separate ? key !== id : PAGES.includes(key) || (key === "boxes" && !state.containers);
  }
  // Another page of Settings comes in as one. The long page only scrolls.
  const turned = separate ? id : "";
  if (turned !== openPage) for (const section of settings.querySelectorAll("section:not([hidden])")) enter(section, 6, "unfold");
  openPage = turned;
  window.vaultPage(turned === "passwords");
  settings.classList.toggle("separate", separate);
  here(id);
  chosenPart = performance.now();
  const part = settings.querySelector(`[data-section=${id}]`);
  if (separate) {
    settings.scrollTop = 0;
    if (id === "commands") {
      commandReference(part);
      part.querySelector("input").focus({ preventScroll: true });
    } else if (id === "import") importPanel.detect();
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
function markPart(id) {
  const tabs = [...settings.querySelectorAll(".toc button:not([hidden])")],
    i = Math.max(0, tabs.findIndex((b) => b.dataset.to === id)),
    list = settings.querySelector(".toc");
  tabs.forEach((b, k) => b.setAttribute("aria-current", k === i));
  list.style.setProperty("--i", i);
  return [list, tabs[i]];
}
const atTop = () => markPart(settings.querySelector("section:not([hidden])")?.dataset.section);
function here(id) {
  const [list, tab] = markPart(id);
  // In a narrow window the list is a strip that may be longer than the page.
  if (list.scrollWidth > list.clientWidth) list.scrollLeft = tab.offsetLeft - (list.clientWidth - tab.offsetWidth) / 2;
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
here(SECTIONS[0][0]);

// Only the choices of a font are set in it. They come when somebody goes near.
{
  const row = settings.querySelector("[data-row=font]"),
    ask = () => ["work", "book", "pencil"].forEach(needFont);
  for (const near of ["pointerenter", "focusin"]) row.addEventListener(near, ask, { once: true });
}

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
      now = String(selected[k] ?? ""),
      // The mark that a new tab has now, also when it follows the background.
      mark = k === "icon" ? (now === "auto" ? PLACES[placeNow()].icon : now) : "",
      shown = now + mark;
    if (value.dataset.now === shown) continue;
    const first = value.dataset.now === undefined;
    value.dataset.now = shown;
    if (k === "clarity") {
      value.textContent = clarityLabel(+now);
    } else if (k === "theme") {
      const t = THEMES[now];
      paintLooks(t);
      value.innerHTML = `${swatch(t)}<span class="k" lang="ja">${t.kanji}</span>`;
      value.setAttribute("aria-label", `${t.name}, ${t.gloss}`);
    } else if (k === "scene") {
      value.textContent = PLACES[now].name;
    } else if (k === "icon") {
      value.innerHTML = `<span class="mark">${TAB_ICONS[mark][1]}</span>${now === "auto" ? "Matches background" : TAB_ICONS[now][0]}`;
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
  const here = state.spaces.find((s) => s[0] === state.current)?.[1] || "",
    named = clearRow.querySelector(".value"),
    asks = clearRow.querySelector("form");
  if (named.textContent !== here) named.textContent = here;
  // An open question is about the container it was asked in.
  if (asks && +asks.dataset.of !== state.current) openRow(clearRow, false);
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
