/* The wind that turns a page of the setup. One bank of petals and leaves crosses
   the window on the sidebar's curve, and the page changes along its thickest
   part. One small canvas, about ninety drawings a frame, and no work between
   two turns. The film's own gust is ten times as dense and stays in the film. */
const leaves = (() => {
  const n = el('<canvas id="leaves" aria-hidden="true" hidden></canvas>'),
    c = n.getContext("2d"),
    MS = 900,
    PETALS = 3;
  // The middle of the bank starts and ends well outside the window.
  const front = (v) => mix(-0.3, 1.3, v);

  // Each one keeps a place around that middle: [across, down, pace, size, turn, tumble, picture].
  const bank = (() => {
    const rand = scene.dice(31);
    return Array.from({ length: 92 }, (_, i) => {
      const leaf = i % 4 === 3,
        pace = mix(0.98, 1.45, rand() ** 1.6),
        size = leaf ? mix(12, 23, rand()) : mix(7, 17, rand() ** 1.3),
        reach = 0.8 * pace - 0.54, // nobody is in the window before or after
        side = rand() < 0.5 ? -1 : 1;
      return [
        side * reach * rand() ** 1.35,
        mix(-0.04, 1.04, (i + rand()) / 92),
        pace,
        size,
        rand() * 7,
        mix(-1, 1, rand()),
        leaf ? PETALS + (i % 8 === 7 ? 1 : 0) : i % PETALS,
      ];
    }).sort(() => rand() - 0.5);
  })();

  let pictures,
    tone,
    dir = 1,
    step = null,
    at = 0;
  // Petals in the colors of the evening. Leaves are the young red ones that
  // open together with the blossom, and a few green.
  function press() {
    const now = prefs.theme + isNight();
    if (tone === now) return;
    tone = now;
    const p = scene.palette(THEMES[prefs.theme], isNight()),
      dpr = Math.min(devicePixelRatio || 1, 2);
    pictures = [1, 2, 3].map((k) =>
      scene.stamp(48, dpr, (g) => {
        g.translate(0, 21);
        scene.petal(g, 42);
        const f = g.createLinearGradient(0, 0, 0, -42);
        f.addColorStop(0, p.bloom[k - 1]);
        f.addColorStop(0.4, p.bloom[k]);
        f.addColorStop(1, p.bloom[k + 1]);
        g.fillStyle = f;
        g.fill();
      }),
    );
    for (const [base, tip] of p.dark
      ? [
          ["#7d4038", "#c07a5e"],
          ["#4f6848", "#92a878"],
        ]
      : [
          ["#a3533f", "#d58e6c"],
          ["#66804f", "#a9bc7f"],
        ])
      pictures.push(
        scene.stamp(48, dpr, (g) => {
          g.beginPath();
          g.moveTo(0, -23);
          g.bezierCurveTo(9, -13, 10, 4, 0, 18);
          g.bezierCurveTo(-10, 4, -9, -13, 0, -23);
          const f = g.createLinearGradient(-9, 0, 9, 0);
          f.addColorStop(0, base);
          f.addColorStop(0.52, scene.blend(base, tip, 0.55));
          f.addColorStop(0.53, tip);
          f.addColorStop(1, scene.blend(base, tip, 0.75));
          g.fillStyle = f;
          g.fill();
          g.strokeStyle = base;
          g.lineCap = "round";
          g.lineWidth = 1.4;
          g.beginPath();
          g.moveTo(0, -17);
          g.quadraticCurveTo(1.5, 4, 0, 23);
          g.stroke();
        }),
      );
  }

  function draw(v) {
    at = v;
    step?.(front(v), v);
    if (n.hidden) return;
    const W = innerWidth,
      H = innerHeight,
      dpr = n.width / W,
      mid = front(v) - 0.5,
      grow = clamp(Math.max(W, H * 1.4) / 1220, 0.72, 1.5);
    c.setTransform(1, 0, 0, 1, 0, 0);
    c.clearRect(0, 0, n.width, n.height);
    for (const [u, down, pace, size, turn, tumble, kind] of bank) {
      const x = 0.5 + mid * pace + u,
        r = size * grow;
      if (x * W < -r || x * W > W + r) continue;
      const y = (down + 0.05 * Math.sin(x * 4.6 + tumble * 1.3) - 0.03 * x) * H,
        t = turn + mid * tumble * 5 + 0.4 * Math.sin(x * 7 + turn),
        flip = Math.cos(turn * 3 + mid * 6 * tumble),
        w = r * mix(0.34, 1, Math.abs(flip)) * (flip < 0 ? -1 : 1),
        cos = Math.cos(t) * dpr,
        sin = Math.sin(t) * dpr;
      c.setTransform(cos, sin, -sin, cos, (dir > 0 ? x : 1 - x) * W * dpr, y * dpr);
      c.drawImage(pictures[kind], -w, -r, 2 * w, 2 * r);
    }
  }
  const wind = floeCurve.make(0, draw);

  /* Calls each(front, progress) every frame. `front` is where the page changes,
     as a share of the width in the direction of the wind. False if interrupted. */
  async function blow(each, back) {
    settle();
    if (reduced()) {
      each(front(1), 1);
      return true;
    }
    step = each;
    dir = back ? -1 : 1;
    unroll();
    wind.set(0);
    const whole = await wind.to(1, state.mac ? 380 : MS);
    if (whole) rest();
    return whole;
  }
  function unroll() {
    press();
    if (!n.isConnected) document.body.append(n);
    n.hidden = false;
    n.style.opacity = "";
    // They move too fast for more detail than this.
    const dpr = Math.min(devicePixelRatio || 1, 1.25),
      W = Math.round(innerWidth * dpr),
      H = Math.round(innerHeight * dpr);
    if (n.width !== W || n.height !== H) Object.assign(n, { width: W, height: H });
  }
  // One gust too faint to see, so the first real one starts with everything in place.
  function ready() {
    if (step) return;
    unroll();
    n.style.opacity = 0.005;
    draw(0.5);
  }
  function rest() {
    step = null;
    n.hidden = true;
  }
  // A turn that is still under way arrives at once.
  function settle() {
    if (!step) return;
    wind.set(1);
    rest();
  }
  function clear() {
    settle();
    n.width = n.height = 0;
    n.remove();
    pictures = tone = null;
  }
  return {
    blow,
    ready,
    rest,
    settle,
    clear,
    get blowing() {
      return !!step;
    },
    get progress() {
      return at;
    },
  };
})();
