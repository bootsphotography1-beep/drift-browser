// Share the feed across split panes. Keep rows in memory only (no localStorage,
// sessionStorage, indexedDB, or cookies), never retain the token in DOM/state
// after submitting, and don't poll while every New Tab is closed or hidden.
// Outbound policy: only canonical HTTPS school origins (no userinfo, path,
// query, fragment, localhost, or loopback/link-local/unspecified literals) are
// sent to the native host, and only HTTPS assignment links are opened.
widgets.registry.set("canvas", (() => {
  const views = new Set();
  let feed, pending = false, timer, checked = 0;
  const accents = ["indigo", "teal", "rust", "plum", "moss", "rose", "sky", "amber"];
  const SCHOOL_ERROR = "Enter your school’s HTTPS Canvas URL without a page path.";
  const ACCESS_ERROR = "Canvas declined access. Check your school and token.";
  const MAX_ORIGIN_LEN = 512;
  const MAX_TOKEN_LEN = 2048;
  const TOKEN_RE = /^[\x21-\x7E]+$/;

  function normalizeOrigin(raw) {
    const trimmed = raw.trim();
    if (!trimmed || trimmed.length > MAX_ORIGIN_LEN || /[\s\x00-\x1F\x7F]/.test(trimmed)) return null;
    if (!/^https:\/\/[^/?#@\\]+\/?$/i.test(trimmed)) return null;
    let url;
    try { url = new URL(trimmed); } catch { return null; }
    if (url.protocol !== "https:" || url.username || url.password || url.pathname !== "/" || url.search || url.hash) {
      return null;
    }
    const host = url.hostname.toLowerCase().replace(/\.$/, "");
    if (!host || host === "localhost" || host.endsWith(".localhost")) return null;
    if (host === "0.0.0.0" || host === "[::]" || host === "[::1]" || /^127\./.test(host) || /^169\.254\./.test(host)) {
      return null;
    }
    return url.origin;
  }

  function safeHttpsUrl(raw) {
    try {
      const url = new URL(raw);
      if (url.protocol !== "https:" || url.username || url.password) return null;
      return url.href;
    } catch {
      return null;
    }
  }

  function countdown(time) {
    const minutes = Math.ceil((time - Date.now()) / 60000);
    if (minutes <= 0) return "Past due";
    if (minutes < 60) return "In " + minutes + " min";
    if (minutes < 1440) return "In " + Math.floor(minutes / 60) + " hr";
    return time.toLocaleDateString(undefined, { month:"short", day:"numeric" });
  }

  function row(item) {
    const target = safeHttpsUrl(item.url);
    if (!target) return null;
    const entry = document.createElement("button");
    entry.className = "canvas-row";
    entry.innerHTML = "<i></i><b></b><time></time><span></span><small></small>";
    const [dot, title, due, course, points] = entry.children;
    let hash = 0;
    for (const letter of item.course) hash = (hash * 31 + letter.charCodeAt(0)) >>> 0;
    dot.style.setProperty("--course", "var(--box-" + accents[hash % accents.length] + ")");
    title.textContent = item.title;
    course.textContent = item.course;
    if (typeof item.points === "number" && Number.isFinite(item.points) && item.points > 0) {
      points.textContent = item.points + (item.points === 1 ? " pt" : " pts");
    }
    const date = new Date(item.due);
    if (item.due && Number.isFinite(+date)) {
      due.dateTime = date.toISOString();
      due.textContent = countdown(date);
      due.title = date.toLocaleString();
    } else due.textContent = "No date";
    entry.title = [item.title, item.course, due.title].filter(Boolean).join(" · ");
    entry.onclick = () => send({ go: target });
    return entry;
  }

  // Says what it does. Nothing that looks like somebody's coursework.
  function preview() {
    return el('<p class="widget-about">What’s due next in your Canvas courses. Connect your school after you add it.</p>');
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
    if (!reply.connected) reply.items = [];
    else if (reply.error && feed?.connected) reply.items = feed.items;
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
    const disconnect = button("x", "Disconnect Canvas and forget token", () => {
      token.value = "";
      school.value = "";
      request("disconnect");
    });
    header.append(refresh, disconnect);
    const message = el('<div class="canvas-message" role="status"></div>');
    const form = el(`<div class="canvas-form" role="group" aria-label="Connect Canvas">
      <input type="url" placeholder="School Canvas URL" aria-label="School Canvas URL" autocomplete="off" spellcheck="false" autocapitalize="none">
      <input type="password" placeholder="Personal access token" aria-label="Canvas personal access token" autocomplete="off" spellcheck="false" autocapitalize="none" autocorrect="off">
      <small>Canvas → Account → Settings → + New Access Token</small>
      <button class="canvas-connect" type="button"><span>Connect Canvas</span></button></div>`);
    const [school, token, , submit] = form.children;
    submit.onclick = () => {
      const trimmedToken = token.value.trim();
      token.value = "";
      const origin = normalizeOrigin(school.value);
      if (!origin) {
        message.textContent = SCHOOL_ERROR;
        return school.focus();
      }
      if (!trimmedToken || trimmedToken.length > MAX_TOKEN_LEN || !TOKEN_RE.test(trimmedToken)) {
        message.textContent = ACCESS_ERROR;
        return token.focus();
      }
      request({ connect: { school: origin, token: trimmedToken } });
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
      reword(submit.firstChild, on ? "Connecting…" : "Connect Canvas");
    }
    function render() {
      busy(pending);
      refresh.hidden = disconnect.hidden = !feed?.connected;
      if (feed?.connected) token.value = "";
      const scroll = body.scrollTop;
      body.replaceChildren(message);
      message.textContent = feed?.error || "";
      if (!feed) message.textContent = "Checking Canvas…";
      else if (!feed.connected) body.append(form);
      else if (feed.items.length) body.append(...feed.items.map(row).filter(Boolean));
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

  return { name: "Canvas To-Do", icon: "check", color: "rust", start: [50, 40], preview, mount };
})());
