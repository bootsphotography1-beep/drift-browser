// Share the feed across split panes. Keep rows in memory only, and don't poll
// while every New Tab is closed or the window is hidden.
widgets.registry.set("canvas", (() => {
  const views = new Set();
  let feed, pending = false, timer, checked = 0;
  const accents = ["indigo", "teal", "rust", "plum", "moss", "rose", "sky", "amber"];

  function countdown(time) {
    const minutes = Math.ceil((time - Date.now()) / 60000);
    if (minutes <= 0) return "Past due";
    if (minutes < 60) return "In " + minutes + " min";
    if (minutes < 1440) return "In " + Math.floor(minutes / 60) + " hr";
    return time.toLocaleDateString(undefined, { month:"short", day:"numeric" });
  }

  function row(item, preview = false) {
    const entry = document.createElement(preview ? "div" : "button");
    entry.className = "canvas-row";
    entry.innerHTML = "<i></i><b></b><time></time><span></span><small></small>";
    const [dot, title, due, course, points] = entry.children;
    let hash = 0;
    for (const letter of item.course) hash = (hash * 31 + letter.charCodeAt(0)) >>> 0;
    dot.style.setProperty("--course", "var(--box-" + accents[hash % accents.length] + ")");
    title.textContent = item.title;
    course.textContent = item.course;
    if (item.points != null) points.textContent = item.points + (item.points === 1 ? " pt" : " pts");
    const date = new Date(item.due);
    if (item.due && Number.isFinite(+date)) {
      due.dateTime = date.toISOString();
      due.textContent = countdown(date);
      due.title = date.toLocaleString();
    } else due.textContent = "No date";
    entry.title = [item.title, item.course, due.title].filter(Boolean).join(" · ");
    if (!preview) entry.onclick = () => send({ go: item.url });
    return entry;
  }

  function preview() {
    const list = el('<div aria-label="Example assignments"></div>');
    list.append(
      row({ title:"Field notes", course:"Marine Biology", points:20, due:Date.now()+3*3600000 }, true),
      row({ title:"Composition study", course:"Studio Art", points:50, due:Date.now()+2*86400000 }, true),
    );
    return list;
  }

  function request(action) {
    if (pending) return;
    pending = true;
    for (const view of views) view.busy(true);
    send({ canvas: action });
  }
  window.receiveCanvas = reply => {
    checked = Date.now();
    pending = false;
    if (reply.error && reply.connected && feed?.connected) reply.items = feed.items;
    feed = reply;
    for (const view of views) view.render();
  };
  function tick() {
    if (!views.size || document.hidden) return;
    if (feed?.connected && Date.now() - checked >= 10 * 60000) request("refresh");
    for (const { body } of views) {
      for (const due of body.querySelectorAll("time[datetime]")) due.textContent = countdown(new Date(due.dateTime));
    }
  }
  document.addEventListener("visibilitychange", tick);

  function mount(header, body, button, place) {
    const refresh = button("reload", "Refresh Canvas", () => request("refresh"));
    const disconnect = button("x", "Disconnect Canvas and forget token", () => request("disconnect"));
    header.append(refresh, disconnect);
    const message = el('<div class="canvas-message" role="status"></div>');
    const form = el(`<div class="canvas-form" role="group" aria-label="Connect Canvas">
      <input type="url" placeholder="School Canvas URL" aria-label="School Canvas URL" autocomplete="off" spellcheck="false" autocapitalize="none">
      <input type="password" placeholder="Personal access token" aria-label="Canvas personal access token" autocomplete="off" spellcheck="false">
      <small>Canvas → Account → Settings → + New Access Token</small>
      <button class="canvas-connect" type="button">Connect Canvas</button></div>`);
    const [school, token, , submit] = form.children;
    submit.onclick = () => {
      if (!school.value.trim()) return school.focus();
      if (!token.value.trim()) return token.focus();
      request({ connect: { school: school.value.trim(), token: token.value.trim() } });
      token.value = "";
    };
    form.onkeydown = e => {
      if (e.key === "Enter" && !e.isComposing) {
        e.preventDefault();
        submit.click();
      }
    };
    function busy(on) {
      body.setAttribute("aria-busy", on);
      refresh.disabled = disconnect.disabled = submit.disabled = on;
      submit.textContent = on ? "Connecting…" : "Connect Canvas";
    }
    function render() {
      busy(pending);
      refresh.hidden = disconnect.hidden = !feed?.connected;
      const scroll = body.scrollTop;
      body.replaceChildren(message);
      message.textContent = feed?.error || "";
      if (!feed) message.textContent = "Checking Canvas…";
      else if (!feed.connected) body.append(form);
      else if (feed.items.length) body.append(...feed.items.map(item => row(item)));
      else if (!feed.error) message.textContent = "You’re all caught up.";
      body.scrollTop = scroll;
      // Settle the card before another click can land at its old position.
      place();
    }
    const view = { body, busy, render };
    views.add(view);
    if (views.size === 1) timer = setInterval(tick, 60000);
    render();
    if (!feed) request("refresh");
    else tick();
    return () => {
      token.value = "";
      views.delete(view);
      if (!views.size) clearInterval(timer);
    };
  }

  return { name: "Canvas To-Do", start: [50, 40], preview, mount };
})());
