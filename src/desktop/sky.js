/* The evening behind a new tab is one picture. What moves in it is drawn here:
   petals on the wind, near ones out of focus, and glints on the water under the
   sun. It leans a little against the pointer. The type in front never moves. */
const sky = (() => {
  const n = $("scenery"),
    glow = el('<i class="sky-glow" aria-hidden="true"></i>'),
    clouds = el('<i class="sky-clouds" aria-hidden="true"></i>'),
    air = el('<canvas id="air"></canvas>'),
    c = air.getContext("2d"),
    PICTURE = [1600, 1001],
    SUN = [0.715, 0.6],
    MIN_FRAME_MS = 32; // ~30 fps ambient breeze keeps idle Mac GPU cool
  n.append(glow, clouds, air);
  let petals, glints, sprites, tone, raf = 0, last = 0, clock = 0, on = false, calm = false,
    size = [0, 0, 1];
  const lean = [0, 0].map(() => S(0, () => place(), "ratio")),
    wind = S(0, () => {}, "ratio"); // a gust, in windows per second
  function place() {
    n.style.setProperty("--px", (-9 * lean[0].value).toFixed(2) + "px");
    n.style.setProperty("--py", (-6 * lean[1].value).toFixed(2) + "px");
  }
  function measure() {
    const W = air.offsetWidth, H = air.offsetHeight, dpr = Math.min(devicePixelRatio || 1, 1.5);
    size = [W, H, dpr];
    air.width = Math.round(W * dpr);
    air.height = Math.round(H * dpr);
  }
  function press() {
    const now = prefs.theme + isNight();
    if (tone === now) return;
    tone = now;
    const p = scene.palette(THEMES[prefs.theme], isNight()), dpr = size[2];
    const paintPetal = (g, k) => {
      g.translate(0, 10);
      scene.petal(g, 20);
      const f = g.createLinearGradient(0, 0, 0, -20);
      f.addColorStop(0, p.bloom[k - 1]);
      f.addColorStop(0.4, p.bloom[k]);
      f.addColorStop(1, p.bloom[k + 1]);
      g.fillStyle = f;
      g.fill();
    };
    // Soft layered stamps avoid slow/inconsistent canvas ctx.filter blur on WKWebView.
    sprites = [1, 2, 3].flatMap((k) => [0, 1, 2].map((soft) => scene.stamp(60, dpr * 1.25, (g) => {
      if (!soft) return paintPetal(g, k);
      const passes = soft === 2
        ? [[1.42, 0.16], [1.22, 0.24], [1.02, 0.34]]
        : [[1.22, 0.24], [1.04, 0.46]];
      for (const [sc, a] of passes) {
        g.save();
        g.globalAlpha = a;
        g.scale(sc, sc);
        paintPetal(g, k);
        g.restore();
      }
    })));
  }
  function scatter() {
    const rand = scene.dice(44);
    petals = Array.from({ length: 38 }, (_, i) => {
      const z = i < 5 ? mix(0.44, 0.68, rand()) : mix(0.85, 2.7, rand());
      return { x: rand() * 1.2 - 0.1, y: rand() * 1.2 - 0.1, z, kind: (rand() * 3) | 0, a: rand() * 7, b: rand() * 7, spin: mix(0.4, 1.2, rand()) * (rand() < 0.5 ? -1 : 1) };
    });
    glints = Array.from({ length: 52 }, () => {
      const d = rand() ** 1.35;
      return { d, x: (rand() + rand() - 1) * mix(0.02, 0.11, d), w: mix(0.005, 0.03, d) * mix(0.55, 1.35, rand()), t: rand() * 7, v: mix(0.65, 1.75, rand()) };
    });
  }
  function draw(dt) {
    const [W, H, dpr] = size;
    if (!W || !H) return;
    const s = Math.max(W / PICTURE[0], H / PICTURE[1]), iw = PICTURE[0] * s, ih = PICTURE[1] * s,
      x0 = (W - iw) / 2, y0 = (H - ih) * 0.6;
    c.setTransform(dpr, 0, 0, dpr, 0, 0);
    c.clearRect(0, 0, W, H);
    c.fillStyle = isNight() ? "#ffd9a6" : "#fff6dc";
    for (const g of glints) {
      const wave = 0.004 * Math.sin(clock * 0.7 + g.t);
      c.globalAlpha = 0.72 * Math.max(0, Math.sin(clock * g.v + g.t)) ** 2.4;
      c.beginPath();
      c.ellipse(x0 + (SUN[0] + g.x + wave) * iw, y0 + mix(0.71, 0.92, g.d) * ih, g.w * iw, mix(0.6, 1.9, g.d) * s * 1.25, 0, 0, 7);
      c.fill();
    }
    const breeze = 1 + 0.35 * Math.sin(clock * 0.55) + 0.2 * Math.sin(clock * 1.5 + 1), gust = wind.value;
    for (const q of petals) {
      const near = 1 / q.z;
      q.a += dt * q.spin * (1 + Math.abs(gust) * 5);
      q.b += dt * (0.9 + Math.abs(q.spin)) * (1 + Math.abs(gust) * 3);
      q.x += dt * near * (0.03 * breeze + 0.01 * Math.sin(q.b * 0.8) + gust);
      q.y += dt * near * (0.028 + 0.011 * Math.cos(q.b) - 0.1 * Math.abs(gust) * Math.sin(q.b));
      if (q.x > 1.12) q.x -= 1.24;
      else if (q.x < -0.12) q.x += 1.24;
      if (q.y > 1.12) q.y -= 1.24;
      const r = clamp(14 * near, 4.5, 34) * clamp(H / 780, 0.7, 1.4), flip = Math.cos(q.b), w = r * mix(0.32, 1, Math.abs(flip)) * (flip < 0 ? -1 : 1),
        t = q.a + 0.6 * Math.sin(q.b * 0.5), cos = Math.cos(t) * dpr, sin = Math.sin(t) * dpr;
      c.globalAlpha = q.z < 0.8 ? 0.84 : mix(0.95, 0.62, clamp(q.z / 3));
      c.setTransform(cos, sin, -sin, cos, (q.x * W - 14 * near * lean[0].value) * dpr, (q.y * H - 9 * near * lean[1].value) * dpr);
      c.drawImage(sprites[q.kind * 3 + (q.z < 0.8 ? 2 : q.z > 2 ? 1 : 0)], -w * 1.5, -r * 1.5, 3 * w, 3 * r);
    }
  }
  function stop() {
    if (raf) {
      cancelAnimationFrame(raf);
      raf = 0;
    }
    n.classList.remove("living");
  }
  function tick(now) {
    raf = 0;
    if (!on || calm || document.hidden || reduced()) {
      n.classList.remove("living");
      return;
    }
    const elapsed = now - last;
    if (elapsed >= MIN_FRAME_MS) {
      const dt = Math.min(0.08, elapsed / 1000);
      last = now;
      clock += dt;
      draw(dt);
    }
    raf = requestAnimationFrame(tick);
  }
  function run() {
    if (!on || calm || document.hidden) return stop();
    if (!petals) scatter();
    if (!size[0]) measure();
    press();
    if (reduced()) {
      stop();
      return draw(0);
    }
    n.classList.add("living");
    if (raf) return;
    draw(0);
    last = performance.now();
    raf = requestAnimationFrame(tick);
  }
  addEventListener("resize", () => {
    if (!on) return;
    measure();
    if (reduced()) draw(0);
  });
  document.addEventListener("visibilitychange", run);
  matchMedia("(prefers-reduced-motion: reduce)").addEventListener("change", run);
  // While the pointer is over the page the picture follows it, not a timer.
  addEventListener("pointermove", (e) => {
    if (!on || calm || reduced()) return;
    lean[0].to((e.clientX / innerWidth) * 2 - 1, "shift");
    lean[1].to((e.clientY / innerHeight) * 2 - 1, "shift");
  });
  return {
    // Paint the first frame without advancing the wind or starting a clock.
    prepare() {
      if (!petals) scatter();
      measure();
      press();
      draw(0);
    },
    show(yes) {
      on = yes;
      if (!yes) {
        stop();
        air.width = air.height = 0;
        size = [0, 0, 1];
        sprites = tone = null;
      } else run();
    },
    set calm(yes) {
      if (calm === yes) return;
      calm = yes;
      n.classList.toggle("calm", yes);
      run();
    },
    tint() {
      if (on && !calm) press();
    },
    // Something changed place: the petals feel it go by.
    gust(way) {
      if (!on || calm || reduced()) return;
      wind.to(0.42 * way, "menu").then((ok) => ok && wind.to(0, "wash"));
    },
  };
})();
