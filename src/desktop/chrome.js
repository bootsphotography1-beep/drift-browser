"use strict";
const $ = id => document.getElementById(id);
const send = data => window.ipc.postMessage(JSON.stringify(data));
const primary = navigator.platform.includes("Mac") ? "⌘" : "Ctrl+";
const floating = document.body.classList.contains("palette");
const paths = {
  minimize: "M4 12H20", maximize: "M5 5H19V19H5Z", restore:"M5 9H15V19H5ZM9 9V5H19V15H15",
  settings:"M3 7H7M12 7H21M3 17H13M18 17H21M7 7a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0 -5 0M13 17a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0 -5 0",
  bookmark:"M6 3H18V21L12 17L6 21Z", map:"M2 6L9 3L15 6L22 3V18L15 21L9 18L2 21ZM9 3V18M15 6V21",
  overlay:"M3 4H12V20H3ZM15 6H21V18H15M6 8H9",push:"M2 4H8V20H2ZM12 4H22V20H12Z",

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
const sections = Array.from({length: 4}, (_, i) => {
  const el = document.createElement("section");
  el.dataset.slot = i;
  const start = button("Search or enter address");
  start.className = "start";
  start.append(glyph("search"),text("span","Search or enter address"));
  el.append(start);
  $("panes").prepend(el);
  return el;
});

let drag = null, candidate = "overlay", settingsOpen = false;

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
  if (drag) return;
  const thin = settingsOpen || sidebar.matches(".rail, .hover:not(:hover):not(:has(:focus-visible))");
  document.body.classList.toggle("expanded", !thin);
  document.body.classList.toggle("fixed", sidebar.matches(".wide"));
  sidebar.classList.toggle("narrow", thin);
}
for (const event of ["pointerenter","pointerleave","focusin","focusout"]) {
  sidebar.addEventListener(event, () => requestAnimationFrame(updateWidth));
}
window.cycleSidebar = () => setMode(sidebar.matches(".wide") ? "rail" : sidebar.matches(".rail") ? "hover" : "wide");
setMode("hover");
$("sidebar").onclick = cycleSidebar;
$("new").querySelector("kbd").textContent = primary + "T";
for (const key of ["back", "forward", "reload", "new", "minimize", "maximize", "closeWindow", "settings"]) $(key).onclick = () => send(key);
$("pin").onclick = () => send({ pin: state.active });
$("commands").onclick = $("find").onclick = () => send("palette");

function tabRow(t) {
  const row = document.createElement("div");
  row.className = "tab";
  row.classList.toggle("active", t.id === state.active);
  row.classList.toggle("visible", state.panes.includes(t.id));
  const title = (t.asleep ? "Sleeping · " : "") + t.title;
  const select = button(title, () => send({ select: t.id }));
  select.dataset.tab = t.id;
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
  const previous = state;
  if (drag && drag.moved && !next.tabs.some(t => t.id === drag.id)) cancelDrag();
  state = next;
  if (floating) {
    openBar("commands");
    document.body.classList.add("ready");
    return;
  }
  document.body.classList.toggle("mac", next.mac);
  maximized(next.maximized);
  if (next.settings !== settingsOpen) setup(next.settings);
  if (!settingsOpen) document.body.dataset.mode = next.mode || "overlay";
  if (changed) dismiss();
  if (!mode && document.activeElement !== address) address.value = locationText();
  $("pin").setAttribute("aria-pressed", active().pinned);
  if (previous?.panes.length !== state.panes.length) positionPanes();
  $("spaces").replaceChildren();
  for (const [id, name] of state.spaces) {
    if (state.current === id) $("space").querySelector("span").textContent = name;
    const b = button(name, () => { send({ workspace: id }); workspaceMenu(false); });
    b.append(text("span",name));
    b.setAttribute("aria-pressed", id === state.current);
    $("spaces").append(b);
  }
  if (!drag) {
    $("tabs").replaceChildren();
    for (const pinned of [true, false]) {
      const tabs = state.tabs.filter(t => t.pinned === pinned);
      if (!tabs.length) continue;
      $("tabs").append(text("h2", pinned ? "Essentials" : "Tabs"), ...tabs.map(tabRow));
    }
  }
  if (changed) $("tabs").querySelector(".active")?.scrollIntoView({ block: "nearest", inline:"nearest" });
  sections.forEach((section, i) => {
    const id = state.panes[i];
    section.inert = !id;
    section.classList.toggle("current",id === state.active);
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
    ["Sidebar settings", "settings"],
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
    const icon = typeof action === "string" ? {new:"plus", split:"split", sidebar:"sidebar", settings:"settings"}[action]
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
  if (e.key === "Escape") {
    if (drag) return cancelDrag();
    if (settingsOpen) { if (state.mode) send("cancelSettings"); return; }
    finish(); workspaceMenu(false);
  }
});
document.addEventListener("pointerdown", e => {
  if (mode && !e.target.closest("#field,#menu")) finish();
  if (!e.target.closest("#space,#choices")) workspaceMenu(false);
});
window.addEventListener("blur", () => { if (state && mode) finish(); });

// The native title area and the navigation controls share a single row.
window.maximized = on => {
  document.body.classList.toggle("maximized",on);
  $("maximize").replaceChildren(glyph(on ? "restore" : "maximize"));
  $("maximize").title = on ? "Restore" : "Maximize";
  $("maximize").setAttribute("aria-label",$("maximize").title);
};
const topBar = document.querySelector("main header");
topBar.onmousedown = e => {
  if (!floating && e.button === 0 && !e.target.closest("button,input,#field")) {
    send(e.detail === 2 ? "maximize" : "move");
  }
};
if (!floating && !navigator.platform.includes("Mac")) {
  for (const edge of ["n","ne","e","se","s","sw","w","nw"]) {
    const handle = document.createElement("div");
    handle.className = "resize "+edge;
    handle.style.cursor = edge+"-resize";
    handle.onmousedown = e => { if (e.button === 0) send({resize:edge}); };
    document.body.append(handle);
  }
}

function setup(open) {
  settingsOpen = open;
  $("setup").inert = !open;
  sidebar.inert = open;
  updateWidth();
  $("panes").inert = open;
  for (const el of topBar.querySelectorAll("button:not(#controls button), input")) el.disabled = open;
  document.body.classList.toggle("configuring", open);
  if (open) {
    $("cancel").hidden = !state.mode;
    requestAnimationFrame(() => $(state.mode || "overlay").focus({preventScroll:true}));
    $("save").textContent = state.mode ? "Save changes" : "Continue";
    preview(state.mode || "overlay");
  }
}
function preview(value) {
  candidate = value;
  document.body.dataset.mode = value;
  $("preview").setAttribute("aria-expanded",true);
  for (const key of ["overlay","push"]) $(key).setAttribute("aria-pressed", key === value);
  $("explain").textContent = value === "overlay"
    ? "The sidebar slides over the page. Your content stays in place."
    : "The page makes room so nothing is covered.";
}
for (const key of ["overlay","push"]) $(key).onclick = () => preview(key);
$("preview").onclick = () => $("preview").setAttribute("aria-expanded", $("preview").getAttribute("aria-expanded") !== "true");
$("save").onclick = () => send({saveMode: candidate});
$("cancel").onclick = () => send("cancelSettings");

const panes = $("panes");
const vertical = $("vertical"), horizontal = $("horizontal");
function positionPanes() {
  const count = state.panes.length;
  panes.dataset.count = count;
  vertical.hidden = count < 2;
  horizontal.hidden = count < 3;
  for (const grip of [vertical,horizontal]) ratio(grip,50);
  // Rust supplies normalized grid lines. The same DOM rectangles drive
  // the blank surface and the host's native page bounds during transitions.
  for (let i=0; i<sections.length; i++) {
    const el=sections[i], slot=state.slots[i];
    el.classList.toggle("used", !!slot);
    if (!slot) continue;
    const [l,t,r,b] = slot;
    Object.assign(el.style,{
      left: l ? "calc(var(--x) + 4px)" : "0px",
      top: t ? "calc(var(--y) + 4px)" : "0px",
      right: r === 1 ? "calc(100% - var(--x) + 4px)" : "0px",
      bottom: b === 1 ? "calc(100% - var(--y) + 4px)" : "0px"
    });
  }
}
function ratio(grip,value) {
  const v=Math.max(25,Math.min(75,value));
  panes.style.setProperty(grip===vertical ? "--x" : "--y",v+"%");
  grip.setAttribute("aria-valuenow",Math.round(v));
}
for (const grip of [vertical,horizontal]) {
  grip.onpointerdown = e => {
    if (e.button !== 0) return;
    grip.setPointerCapture(e.pointerId);
    panes.classList.add("resizing");
  };
  grip.onlostpointercapture = () => panes.classList.remove("resizing");
  grip.onpointermove = e => {
    if (!grip.hasPointerCapture(e.pointerId)) return;
    const r=panes.getBoundingClientRect();
    ratio(grip,100*(grip===vertical ? (e.clientX-r.left)/r.width : (e.clientY-r.top)/r.height));
  };
  grip.ondblclick = () => ratio(grip,50);
  grip.onkeydown = e => {
    const step = {ArrowLeft:-5,ArrowUp:-5,ArrowRight:5,ArrowDown:5}[e.key];
    if (step) { e.preventDefault(); ratio(grip,Number(grip.getAttribute("aria-valuenow"))+step); }
  };
}

function inViewport(e) {
  const r=panes.getBoundingClientRect();
  return e.clientX >= Math.max(r.left,sidebar.getBoundingClientRect().right)
    && e.clientX < r.right && e.clientY >= r.top && e.clientY < r.bottom;
}
function cancelDrag() {
  if (!drag) return;
  const current=drag;
  drag=null;
  current.target.classList.remove("moving");
  document.body.classList.remove("dragging","can-drop");
  if (current.target.hasPointerCapture(current.pointer)) current.target.releasePointerCapture(current.pointer);
  requestAnimationFrame(updateWidth);
}
$("tabs").onpointerdown = e => {
  const target=e.target.closest("[data-tab]");
  if (!target || e.button !== 0 || drag) return;
  target.setPointerCapture(e.pointerId);
  drag={target,pointer:e.pointerId,x:e.clientX,y:e.clientY,id:Number(target.dataset.tab),moved:false};
};
$("tabs").onpointermove = e => {
  if (!drag || drag.pointer!==e.pointerId) return;
  if (!drag.moved && Math.hypot(e.clientX-drag.x,e.clientY-drag.y)<7) return;
  drag.moved=true;
  drag.target.classList.add("moving");
  document.body.classList.add("dragging");
  document.body.classList.toggle("can-drop",inViewport(e));
};
$("tabs").onpointerup = e => {
  if (!drag || drag.pointer!==e.pointerId) return;
  const {moved,id,target}=drag;
  const drop = moved && inViewport(e);
  if (moved) {
    const suppress = ev => { ev.stopImmediatePropagation(); ev.preventDefault(); };
    target.addEventListener("click",suppress,{once:true,capture:true});
    setTimeout(()=>target.removeEventListener("click",suppress,true),0);
  }
  cancelDrag();
  if (drop) send({dropTab:id});
};
$("tabs").onlostpointercapture = $("tabs").onpointercancel = cancelDrag;
window.addEventListener("blur",cancelDrag);

let lastLayout;
function layout() {
  const edge = Math.ceil(sidebar.getBoundingClientRect().right);
  const rects = sections.map(el => {
    const {x,y,width,height}=el.getBoundingClientRect();
    return { x:Math.round(x), y:Math.round(y), width:Math.round(width), height:Math.round(height),
      clip:Math.max(0,edge-Math.round(x)) };
  });
  const key=JSON.stringify(rects);
  if (key !== lastLayout) send({layout:rects});
  lastLayout=key;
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
  [...sections, sidebar, panes].forEach(el => observer.observe(el));
  // The native icon follows the same live appearance as the <picture> sources.
  const scheme = matchMedia("(prefers-color-scheme: dark)");
  const syncIcon = () => send({darkMode: scheme.matches});
  scheme.addEventListener("change", syncIcon);
  syncIcon();
  send("init");
}
