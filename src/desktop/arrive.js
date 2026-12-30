((y, carried) => {
  // Runs once in a document that nobody has seen yet, over its skeleton. See
  // Page::reveal in mod.rs. Nothing it sets outlives the arrival.
  const root = document.documentElement, key = Symbol.for("floe.arrive");
  if (!root || document[key]) return;
  document[key] = true;
  const say = word => window.ipc.postMessage(JSON.stringify(word));
  const mac = /Macintosh/.test(navigator.userAgent),
    calm = matchMedia("(prefers-reduced-motion: reduce)").matches,
    ms = calm ? 120 : 260,
    easing = "cubic-bezier(.65,0,.35,1)";
  // Over a view without a color of its own, Chromium leaves the background of the
  // page out of the root's opacity. So that background comes in by its color. A page
  // without one gets paper, and keeps it until the view has its own underneath.
  const has = n => {
      const css = n && getComputedStyle(n);
      return css && (css.backgroundColor !== "rgba(0, 0, 0, 0)" || css.backgroundImage !== "none") ? css.backgroundColor : null;
    },
    own = has(root) || has(document.body),
    ground = has(root) || !own ? root : document.body;
  // On macOS the host fades the view itself. While the window is still opening,
  // its own fade brings the page in, and hiding the page would only hold it up.
  const come = mac ? [] : carried ? (own ? [] : [
    ground.animate({ backgroundColor: ["Canvas", "Canvas"] }, { duration: 1, fill: "both" }),
  ]) : [
    ground.animate({ backgroundColor: ["transparent", own || "Canvas"] }, { duration: ms, easing, fill: own ? "backwards" : "both" }),
    // Fade without filtering the page's already rasterized canvas text.
    root.animate({ opacity: [0, 1] }, { duration: ms, easing, fill: "backwards" }),
  ];
  come.forEach(a => a.pause());
  let frames = 0, going = false;
  const until = performance.now() + 1400;
  const go = () => {
    if (going) return;
    going = true;
    clearTimeout(late);
    if (carried && !mac) {
      say("settled");
      setTimeout(() => come[0]?.cancel(), 600);
    } else if (come.length) {
      come.forEach(a => a.play());
      Promise.allSettled(come.map(a => a.finished)).then(() => {
        say("settled");
        setTimeout(() => come[0].cancel(), 600);
      });
    } else {
      say("painted");
      setTimeout(say, ms + 40, "settled");
    }
  };
  const late = setTimeout(go, carried ? 400 : 1500);
  // Two frames after the page could be drawn, it is.
  const look = () => {
    if (going) return;
    if (y && scrollY < y - 2 && performance.now() < until) scrollTo({ top: y, behavior: "instant" });
    else if (++frames > 2) return carried || go();
    requestAnimationFrame(look);
  };
  requestAnimationFrame(look);
  // The engine says when the first frame is on the screen. Only then is it the
  // turn of what floe draws around the page.
  if (carried && !mac) new PerformanceObserver(go).observe({ type: "paint", buffered: true });
})
