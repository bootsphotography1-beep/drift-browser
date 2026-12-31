// What the page shows while floe waits to see how a sign-in ended: whether it still
// asks for a password, and whether it says that one was changed. Never what is typed.
(() => {
  const seen = n => {
    const at = n.getBoundingClientRect();
    return n.getClientRects().length > 0 && at.width > 1 && at.height > 1 && at.right + scrollX > 0 && at.bottom + scrollY > 0;
  };
  // Half a page says nothing. The host asks again.
  return document.readyState === "loading" ? null : {
    form: Array.from(document.querySelectorAll("input[type=password]")).some(n => !n.disabled && seen(n)),
    said: /password (has been |was |is )?(now |successfully )?(changed|updated|reset)|(changed|updated|reset) your password/i
      .test((document.body?.innerText || "").slice(0, 20000)),
  };
})();
