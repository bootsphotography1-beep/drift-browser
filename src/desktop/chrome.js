"use strict";
const $ = id => document.getElementById(id);
const send = data => window.ipc.postMessage(JSON.stringify(data));
const primary = navigator.platform.includes("Mac") ? "⌘" : "Ctrl+";
const floating = document.body.classList.contains("palette");
const paths = {
  sidebar: "M4 4H20Q22 4 22 6V18Q22 20 20 20H4Q2 20 2 18V6Q2 4 4 4ZM9 4V20",
  split: "M3 4H9V20H3ZM15 4H21V20H15Z",
  pin: "M7 3H17L16 5V11L20 15H4L8 11V5ZM12 15V22",
  back: "M20 12H4M11 5L4 12L11 19", forward: "M4 12H20M13 5L20 12L13 19",
  reload: "M20 9A8.5 8.5 0 1 0 20 15M20 3V9H14",
  plus: "M5 12H19M12 5V19", close: "M6 6L18 18M6 18L18 6",
  search: "M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10ZM15 15L21 21",
  layers: "M2 8L12 3L22 8L12 13ZM2 13L12 18L22 13M2 17L12 22L22 17",
  sleep: "M19 16A9 9 0 0 1 8 4A9 9 0 1 0 19 16Z",
};
function glyph(name) {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  const path = document.createElementNS(ns, "path");
  path.setAttribute("d", paths[name]);
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.append(path);
  return svg;
}
function text(tag, value) {
  const node = document.createElement(tag);
  node.textContent = value;
  return node;
}
function button(label, action) {
  const node = document.createElement("button");
  node.title = label;
  node.setAttribute("aria-label", label);
  node.onclick = action;
  return node;
}
for (const b of document.querySelectorAll("[data-icon]")) {
  b.prepend(glyph(b.dataset.icon));
  b.title = b.getAttribute("aria-label") || b.textContent;
}
let state, mode = "", index = 0, rows = [], timer;
const sidebar = document.querySelector("aside");
const address = $("address");
const sections = [...document.querySelectorAll("section")];
const active = () => state.tabs.find(t => t.id === state.active);
const locationText = () => active().url === "about:blank" ? "" : active().url;

window.notice = message => {
  $("message").textContent = message;
  clearTimeout(timer);
  timer = setTimeout(() => { $("message").textContent = ""; }, 3200);
};
window.invalidAddress = () => {
  notice("Enter a web address without credentials, or a search term.");
  address.focus();
  address.select();
};
function expand(el, open) {
  el.classList.toggle("open", open);
  el.inert = !open;
}
function workspaceMenu(open) {
  if (open && sidebar.classList.contains("rail")) setMode("wide");
  $("space").setAttribute("aria-expanded", open);
  expand($("choices"), open);
}
$("space").onclick = () => workspaceMenu($("choices").inert);
$("create").onsubmit = e => {
  e.preventDefault();
  const input = e.target.querySelector("input");
  if (!input.value.trim()) return;
  send({ addWorkspace: input.value });
  input.value = "";
  workspaceMenu(false);
};

function setMode(name) {
  sidebar.classList.remove("wide", "rail", "hover");
  sidebar.classList.add(name);
  if (name !== "wide") workspaceMenu(false);
  $("sidebar").title = { wide:"Use compact sidebar", rail:"Enable hover expansion", hover:"Keep sidebar open" }[name];
  updateWidth();
}
function updateWidth() {
  const thin = sidebar.matches(".rail, .hover:not(:hover):not(:has(:focus-visible))");
  sidebar.classList.toggle("narrow", thin);
}
for (const event of ["pointerenter","pointerleave","focusin","focusout"]) {
  sidebar.addEventListener(event, () => requestAnimationFrame(updateWidth));
}
window.cycleSidebar = () => setMode(sidebar.matches(".wide") ? "rail" : sidebar.matches(".rail") ? "hover" : "wide");
setMode("hover");
$("sidebar").onclick = cycleSidebar;
$("new").querySelector("kbd").textContent = primary + "T";
for (const key of ["back", "forward", "reload", "split", "new"]) $(key).onclick = () => send(key);
$("pin").onclick = () => send({ pin: state.active });
$("commands").onclick = $("find").onclick = () => send("palette");

function tabRow(t) {
  const row = document.createElement("div");
  row.className = "tab";
  row.classList.toggle("active", t.id === state.active);
  row.classList.toggle("visible", state.panes.includes(t.id));
  const title = (t.asleep ? "Sleeping · " : "") + t.title;
  const select = button(title, () => send({ select: t.id }));
  select.className = "select";
  select.setAttribute("aria-current", String(t.id === state.active));
  const mark = text("b", t.title.slice(0,1).toUpperCase());
  mark.className = "mark";
  select.append(t.asleep ? glyph("sleep") : mark, text("span", t.title));
  const close = button("Close " + t.title, () => send({ close: t.id }));
  close.className = "close";
  close.append(glyph("close"));
  row.append(select, close);
  return row;
}

window.render = next => {
  const changed = state && state.active !== next.active;
  state = next;
  if (floating) {
    openBar("commands");
    document.body.classList.add("ready");
    return;
  }
  if (changed) dismiss();
  if (!mode && document.activeElement !== address) address.value = locationText();
  $("pin").setAttribute("aria-pressed", active().pinned);
  $("split").setAttribute("aria-pressed", !!state.panes[1]);
  $("panes").classList.toggle("split", !!state.panes[1]);
  $("spaces").replaceChildren();
  for (const [id, name] of state.spaces) {
    if (state.current === id) $("space").querySelector("span").textContent = name;
    const b = button(name, () => { send({ workspace: id }); workspaceMenu(false); });
    b.append(text("span",name));
    b.setAttribute("aria-pressed", id === state.current);
    $("spaces").append(b);
  }
  $("tabs").replaceChildren();
  for (const pinned of [true, false]) {
    const tabs = state.tabs.filter(t => t.pinned === pinned);
    if (!tabs.length) continue;
    $("tabs").append(text("h2", pinned ? "Essentials" : "Tabs"), ...tabs.map(tabRow));
  }
  if (changed) $("tabs").querySelector(".active").scrollIntoView({ block: "nearest" });
  sections.forEach((section, i) => {
    const id = state.panes[i];
    const start = section.querySelector("button");
    start.hidden = !state.tabs.some(t => t.id === id && t.url === "about:blank");
    start.onclick = () => { send({select:id}); send("address"); };
  });
  layout();
};

let exiting = false;
function finish(action) {
  if (!floating) {
    dismiss();
    if (action) send(action);
    return;
  }
  if (exiting) return;
  exiting = true;
  document.body.classList.remove("ready");
  setTimeout(() => send(action || "dismiss"), matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : 120);
}
function dismiss() {
  mode = "";
  expand($("menu"), false);
  address.setAttribute("aria-expanded", "false");
  address.removeAttribute("aria-activedescendant");
  address.placeholder = "Search or enter address";
  address.value = locationText();
  address.blur();
}
function choose(n) {
  if (!rows.length) return;
  index = (n + rows.length) % rows.length;
  [...$("results").children].forEach((b,i) => {
    b.classList.toggle("chosen", i === index);
    b.setAttribute("aria-selected", i === index);
  });
  const selected = $("results").children[index];
  address.setAttribute("aria-activedescendant", selected.id);
  selected.scrollIntoView({block:"nearest"});
}
function suggestions() {
  const query = address.value.trim();
  const actions = [
    ["New tab", "new", primary+"T"],
    [state.panes[1] ? "Exit Split View" : "Open Split View", "split"],
    [active().pinned ? "Unpin tab" : "Pin to essentials", { pin:state.active }],
    ["Change sidebar mode", "sidebar", primary+"S"],
    ...state.spaces.map(([id,name]) => ["Workspace · "+name, {workspace:id}]),
    ...state.tabs.map(t => [t.title, {select:t.id}, t.asleep ? "Sleeping" : "Tab"]),
  ];
  rows = actions.filter(([title]) => title.toLowerCase().includes(query.toLowerCase()));
  if (query) rows.push(["Go to or search for “"+query+"”", {go:query}]);
  $("results").replaceChildren(...rows.map(([label, action, key], i) => {
    const b = button(label, () => finish(action));
    b.id = "result-"+i;
    b.setAttribute("role", "option");
    const icon = typeof action === "string" ? {new:"plus", split:"split", sidebar:"sidebar"}[action]
      : action.workspace ? "layers" : action.pin ? "pin" : "search";
    b.append(glyph(icon),text("span",label));
    if (key) b.append(text("kbd",key));
    return b;
  }));
  choose(0);
}
window.openBar = kind => {
  workspaceMenu(false);
  mode = kind;
  const commands = mode === "commands";
  address.value = commands ? "" : locationText();
  address.placeholder = commands ? "Search tabs, commands or the web" : "Search or enter address";
  address.setAttribute("aria-expanded", commands);
  expand($("menu"), commands);
  if (commands) suggestions();
  address.focus();
  address.select();
};
address.onfocus = () => { if (!mode && state) openBar("url"); };
address.oninput = () => { if (mode === "commands") suggestions(); };
address.onkeydown = e => {
  if (e.isComposing) return;
  if (e.key === "Enter") {
    e.preventDefault();
    const action = mode === "commands" ? rows[index]?.[1] : {go: address.value};
    finish(action);
  } else if (mode === "commands" && ["ArrowUp","ArrowDown"].includes(e.key)) {
    e.preventDefault();
    choose(index + (e.key === "ArrowUp" ? -1 : 1));
  }
};
document.addEventListener("keydown", e => {
  if (e.key === "Escape") { finish(); workspaceMenu(false); }
});
document.addEventListener("pointerdown", e => {
  if (mode && !e.target.closest("#field,#menu")) finish();
  if (!e.target.closest("#space,#choices")) workspaceMenu(false);
});
window.addEventListener("blur", () => { if (state && mode) finish(); });

const divider = $("divider");
function ratio(percent) {
  const n = Math.min(75,Math.max(25,percent));
  $("panes").style.setProperty("--ratio", n/100);
  divider.setAttribute("aria-valuenow",Math.round(n));
}
divider.onpointerdown = e => divider.setPointerCapture(e.pointerId);
divider.onpointermove = e => {
  if (!divider.hasPointerCapture(e.pointerId)) return;
  const r = $("panes").getBoundingClientRect();
  ratio((e.clientX-r.left-6)*100/(r.width-12));
};
divider.ondblclick = () => ratio(50);
divider.onkeydown = e => {
  const n = Number(divider.getAttribute("aria-valuenow"));
  if (e.key === "ArrowLeft") ratio(n-5);
  if (e.key === "ArrowRight") ratio(n+5);
};
let lastLayout;
function layout() {
  const rects = sections.map(el => {
    const {x,y,width,height} = el.getBoundingClientRect();
    return {x:Math.round(x), y:Math.round(y), width:Math.round(width), height:Math.round(height)};
  });
  const key = JSON.stringify(rects);
  if (key !== lastLayout) send({layout:rects});
  lastLayout = key;
}
const observer = new ResizeObserver(layout);
if (floating) {
  $("field").prepend(glyph("search"));
  $("find").replaceChildren(glyph("close"));
  $("find").title = "Dismiss";
  $("find").setAttribute("aria-label","Dismiss");
  $("find").onclick = () => finish();
  send("showPalette");
} else {
  sections.forEach(el => observer.observe(el));
  send("init");
}
