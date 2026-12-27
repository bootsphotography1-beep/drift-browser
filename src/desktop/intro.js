/* The opening film: "welcome to floe" on plain paper, a gust of cherry blossom that
   covers it and leaves 流氷 behind, and one camera move through the brushstroke
   of 氷 into an evening in the country.

   Everything hangs on live springs, so it can be skipped or replayed at any
   moment. The kanji is cut out of a few sheets of paper, one behind the other.
   The landscape is painted once by scene.js and only moved after that. */
const film = (() => {
  const GATE = [351, 262], // the upright stroke of 氷, in the logo's units
    BOX = [46, 184, 412, 182],
    SHEETS = 9,
    THICK = 0.034, // between two sheets, where 1 is the way to the first
    TRAVEL = 1.5,
    // Ink is never quite opaque. Graphics drivers prepare opaque gradients separately,
    // which would cost a few frames in the middle of the film.
    WET = 0.996,
    COUNT = 46,
    SMALL = 0.62; // floe, next to the kanji
  const n = el('<div id="film" aria-hidden="true" hidden><canvas class="air"></canvas><div class="mist"></div></div>'),
    air = n.firstChild,
    haze = n.lastChild,
    tintWash = el('<div class="tint-wash" aria-hidden="true"></div>'),
    dim = el('<i class="sky-dim"></i>'),
    c = air.getContext("2d"),
    gale = el('<canvas id="gale" aria-hidden="true" hidden></canvas>'),
    w2 = gale.getContext("2d"),
    title = el('<p id="title" class="disp" aria-hidden="true" hidden>welcome to</p>'),
    skip = el('<button id="skip" class="txt" hidden>Skip intro</button>'),
    word = new Path2D(P.word),
    kanji = new Path2D(P.kanji);
  $("panes").prepend(n);
  $("panes").append(title, gale, skip);

  const draw = batch(frame),
    ratio = (x) => S(x, draw, "ratio"),
    words = ratio(0), // "welcome to floe" being written
    gust = ratio(0), // a bank of petals crosses the window and changes floe into 流氷
    light = ratio(0), // the ink thins and lets the evening through
    dive = ratio(1), // the camera, from the paper to its last position
    cover = ratio(0), // the paper itself
    veil = ratio(0), // mist behind the setup's words
    fresh = ratio(1), // a newly painted landscape
    wind = ratio(0), // petals
    lookX = ratio(0), // where the camera leans once it has arrived, in window widths
    lookY = ratio(0);
  haze.style.opacity = 0;
  haze.style.visibility = "hidden";
  air.before(tintWash, dim);
  let land = null,
    old = null,
    draft = null, // still being painted
    ready = false,
    rehearsed = true,
    take = 0, // changes whenever a run is skipped or replaced
    playing = false,
    kept = false, // skipped before the words were exchanged, so they never are
    closed = false, // the paper stays shut while the landscape is already at rest
    done,
    colors,
    size = [0, 0, 1],
    sway = [],
    painting = 0,
    paintedNight = null,
    toneNight = null,
    tone = "", // the ink it was painted from
    trial = 0, // draws the dive once, unseen, so its first real frame is not the slow one
    resized;
  const night = matchMedia("(prefers-color-scheme: dark)");

  /* ---------- the landscape ---------- */
  const nextFrame = () => new Promise((done) => requestAnimationFrame(done));
  function dropLand(node) {
    if (!node) return;
    for (const canvas of node.querySelectorAll("canvas")) canvas.width = canvas.height = 0;
    node.remove();
  }
  async function paint() {
    const id = ++painting;
    daylight.ask();
    await daylight.ready;
    if (id !== painting || n.hidden) return;
    const dark = isNight(),
      theme = prefs.theme;
    tone = theme + dark;
    toneNight = dark;
    colors = inked(scene.palette(THEMES[theme], dark));
    draw();
    sky.shade(dim);
    // Never pile up old + land + draft canvases at once during rapid ink swaps.
    if (old) {
      fresh.set(1);
      dropLand(old);
      old = null;
    }
    dropLand(draft);
    draft = null;
    // Let any active page-turn gust finish before painting offscreen layers.
    while (id === painting && !n.hidden && typeof leaves !== "undefined" && leaves.blowing) await nextFrame();
    if (id !== painting || n.hidden) return;
    const next = (draft = el('<div class="land draft"></div>'));
    tintWash.before(next);
    await scene.paint(
      next,
      innerWidth,
      innerHeight,
      THEMES[theme],
      dark,
      () => (id === painting ? nextFrame() : new Promise(() => {})), // a newer painting has taken over
    );
    if (id !== painting || n.hidden) return;
    draft = null;
    dropLand(old);
    old = land;
    land = next;
    paintedNight = dark;
    if (theme === prefs.theme) colors = inked(next.p);
    if (!reduced() && !sprites?.length) scatter();
    for (const d of playing && !light.value && !words.value ? [0.02, 0.3, 0.6] : []) {
      if (!playing) break; // skipped halfway, and now somebody would see it
      trial = d;
      frame();
      trial = 0;
      gale.style.opacity = 0.004;
      drawGust(d + 0.1);
      await nextFrame();
      gale.style.opacity = "";
      if (!playing) frame();
      drawGust(0);
      if (id !== painting || n.hidden) return;
    }
    // A new ink or appearance soaks through the old one.
    land.classList.remove("draft");
    ready = true;
    for (const a of sway) a.cancel();
    sway = reduced() ? [] : land.layers.flatMap((l) => (l.sway ? [breeze(l)] : l.drifts ? [waft(l)] : []));
    if (theme === prefs.theme) tintWash.style.opacity = "0";
    fresh.set(old ? 0 : 1);
    if (!old && !playing) land.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 420, easing: "ease" });
    fresh.to(1, "ink").then((ok) => {
      if (!ok) return;
      dropLand(old);
      old = null;
    });
    breathe();
  }
  function tint() {
    if (n.hidden || !daylight.now) return;
    const dark = isNight(),
      now = prefs.theme + dark;
    if (tone === now) return;
    tone = now;
    sky.shade(dim);
    colors = inked(scene.palette(THEMES[prefs.theme], dark));
    // Keep the painted landscape mounted across ink changes. Recolor only
    // the wash and foreground, even after a burst of clicks.
    if ((paintedNight === dark && land) || (draft && toneNight === dark)) {
      tintWash.style.backgroundColor = THEMES[prefs.theme][dark ? "dark" : "light"].wave;
      tintWash.style.opacity = dark ? "0.12" : "0.09";
      return;
    }
    paint();
  }
  function breeze({ n, sway: [deg, ms] }) {
    return n.animate([{ rotate: -deg + "deg" }, { rotate: deg + "deg" }], {
      duration: ms,
      delay: -ms / 2,
      direction: "alternate",
      iterations: Infinity,
      easing: "cubic-bezier(.37,0,.63,1)",
    });
  }
  const waft = ({ n }) =>
    n.animate([{ translate: "-3.5% 0" }, { translate: "3.5% 0" }], {
      duration: 90000,
      delay: -30000,
      direction: "alternate",
      iterations: Infinity,
      easing: "cubic-bezier(.37,0,.63,1)",
    });
  // Paper near the viewer, evening light on the sheets behind it.
  const inked = (p) => ({
    ...p,
    sheets: Array.from({ length: SHEETS }, (_, i) =>
      scene.blend(p.paper, scene.blend(p.sky[3], p.glow, 0.5), i ? 0.2 + (0.7 * i) / SHEETS : 0),
    ),
  });

  /* ---------- petals ---------- */
  let petals = null,
    sprites,
    clumps,
    last = 0,
    breath = 0;
  function scatter() {
    const rand = scene.dice(12),
      dpr = size[2];
    const one = (g, tone, r) => {
      scene.petal(g, r);
      const f = g.createLinearGradient(0, 0, 0, -r);
      f.addColorStop(0, colors.bloom[tone - 1]);
      f.addColorStop(0.35, colors.bloom[tone]);
      f.addColorStop(1, colors.bloom[tone + 1]);
      g.fillStyle = f;
      g.fill();
    };
    // Soft layered stamp avoids canvas ctx.filter blur stalls on WKWebView.
    sprites = [1, 2, 3].flatMap((tone) =>
      [0, 1].map((soft) =>
        scene.stamp(40, dpr * (playing ? 1.5 : 1), (g) => {
          if (soft) {
            for (const [sc, a] of [[1.28, 0.24], [1.12, 0.38], [0.94, 0.56]]) {
              g.save();
              g.globalAlpha = a;
              g.scale(sc, sc);
              g.translate(0, 9);
              one(g, tone, 18);
              g.restore();
            }
          } else {
            g.translate(0, 9);
            one(g, tone, 18);
          }
        }),
      ),
    );
    // Handfuls of petals. The first ones let nothing through, from shade to light.
    // The last ones are loose, for the edges of the gust.
    clumps = Array.from({ length: playing ? DENSE + LOOSE : 0 }, (_, k) =>
      scene.stamp(200, Math.min(dpr, 1.25), (g) => {
        const dense = k < DENSE,
          lit = dense ? k / (DENSE - 1) : 0.7;
        if (dense) {
          g.fillStyle = scene.blend(colors.bloom[1], colors.bloom[2], lit);
          g.beginPath();
          g.arc(0, 0, 66, 0, 7);
          g.fill();
        }
        for (let i = 0, all = dense ? 110 : 26; i < all; i++) {
          const far = Math.sqrt(rand()) * (dense ? 80 : 84),
            at = rand() * 7;
          g.save();
          g.translate(Math.cos(at) * far, Math.sin(at) * far);
          g.rotate(rand() * 7);
          g.scale(mix(0.5, 1, rand()), 1);
          g.translate(0, 9);
          one(g, clamp(Math.round(mix(0.6, 2, lit) + rand() * 0.9 + (0.7 * i) / all), 1, 3), mix(13, 25, rand()));
          g.restore();
        }
      }),
    );
    petals = Array.from({ length: COUNT }, () => ({
      x: mix(-1.5, 1, rand()),
      y: mix(-1.2, 0.8, rand()),
      z: mix(playing ? 1.05 : 0.45, 3, rand()),
      kind: (rand() * 3) | 0,
      a: rand() * 7,
      b: rand() * 7,
      spin: mix(0.5, 1.5, rand()) * (rand() < 0.5 ? -1 : 1),
      fall: mix(0.05, 0.1, rand()),
      age: 1,
    }));
  }
  function drift(dt) {
    breath += dt;
    // While the paper is there they stay behind it. Only the gust passes in front.
    const speed = Math.max(0, dive.velocity) * TRAVEL * 0.55,
      paper = playing ? Math.max(0, 1 - dive.value * TRAVEL) : 0,
      air = 1 + 0.35 * Math.sin(breath * 0.7) + 0.2 * Math.sin(breath * 1.9 + 1);
    for (const q of petals) {
      q.a += dt * q.spin * 1.1;
      q.b += dt * (1.2 + Math.abs(q.spin));
      q.x += dt * (0.085 * air + 0.03 * Math.sin(q.b * 0.8));
      q.y += dt * (q.fall + 0.03 * Math.cos(q.b));
      q.z -= dt * (0.02 + speed);
      if (q.px || q.py) {
        q.x += dt * q.px;
        q.y += dt * q.py;
        q.a += dt * (q.px + q.py) * 4;
        const calm = Math.exp(-dt * 2.2);
        q.px *= calm;
        q.py *= calm;
      }
      q.age = Math.min(1, q.age + dt * 1.4);
      const [W, H] = size,
        wide = (0.5 * q.z * W) / H + 0.5;
      if (q.z < 0.16 || q.x > wide + 0.6 || q.y > q.z * 0.6 + 0.35) {
        // Start again upwind, out of sight or far away.
        const far = q.z < 0.16;
        q.z = far ? mix(2, 3.2, Math.random()) : mix(Math.max(0.4, paper), 3, Math.random() ** 1.4);
        const w = (0.5 * q.z * W) / H;
        q.x = far ? mix(-w, w, Math.random()) * 1.3 : mix(-w * 1.9, w * 0.6, Math.random());
        q.y = far ? mix(-0.5, 0.4, Math.random()) * q.z : -q.z * 0.62 - 0.12;
        q.age = far ? 0 : 1;
      }
    }
  }
  function drawPetals(near, far, vx, vy) {
    const [W, H, dpr] = size;
    for (const q of petals) {
      if (q.z < near || q.z >= far) continue;
      const x = vx + (q.x * H + lookX.value * W * 0.5) / q.z,
        y = vy + (q.y * H + lookY.value * H * 0.5) / q.z,
        r = clamp((0.021 * H) / q.z, 3, 90);
      if (x < -r || x > W + r || y < -r || y > H + r) continue;
      const flip = Math.cos(q.b);
      c.globalAlpha = (trial ? 1 : wind.value * mix(0.4, 1, colors.petals)) * q.age * clamp((q.z - 0.16) / 0.16) * mix(0.95, 0.6, clamp(q.z / 3));
      const t = q.a + 0.6 * Math.sin(q.b * 0.5),
        w = r * mix(0.3, 1, Math.abs(flip)) * (flip < 0 ? -1 : 1);
      c.setTransform(dpr * Math.cos(t), dpr * Math.sin(t), -dpr * Math.sin(t), dpr * Math.cos(t), dpr * x, dpr * y);
      c.drawImage(sprites[q.kind * 2 + (q.z < 0.5 ? 1 : 0)], -w, -r, 2 * w, 2 * r);
    }
    c.globalAlpha = 1;
  }

  /* ---------- the gust ---------- */
  // Its middle travels from well before the window to well past it.
  const front = (g) => mix(-1.1, 2.1, g);
  // Each petal keeps a place relative to that middle: [across, down, pace, size, turn,
  // tumble, picture]. Slower and faster ones meet at the middle of the window, where
  // the bank is thickest, and spread out before and after it.
  const DENSE = 5,
    LOOSE = 3;
  const bank = (() => {
    const rand = scene.dice(5),
      side = () => (rand() < 0.5 ? -1 : 1),
      bend = (v) => 0.07 * Math.sin(v * 5.2 + 0.6) - (v - 0.5) * 0.26,
      bulk = [],
      loose = [],
      single = [],
      near = [],
      COLS = 19,
      ROWS = 13;
    // `u` is a share of how far out a petal may be, so that nobody is in the window
    // before the gust starts or after it ends.
    const put = (list, u, v, pace, r, kind) =>
      list.push([u * (1.6 * pace - 0.72 - r) + bend(v), v, pace, r, rand() * 7, mix(-1, 1, rand()), kind]);
    for (let i = 0; i < COLS * ROWS; i++) {
      const row = (i / COLS) | 0,
        across = ((i % COLS) + (row % 2) / 2 + 0.5 * rand()) / COLS - 0.5,
        v = mix(-0.08, 1.08, (row + 0.5 * rand()) / (ROWS - 0.5)),
        // Light and shade run through the bank in long folds.
        fold = 0.5 + 0.5 * Math.sin(across * 13 + v * 6 + 1.4 * Math.sin(v * 7)),
        thin = rand() < (Math.abs(across) - 0.41) * 9,
        kind = thin ? DENSE + (i % LOOSE) : clamp(Math.round(fold * (DENSE - 1) + rand() - 0.5), 0, DENSE - 1);
      put(bulk, across * 1.36, v, mix(0.98, 1.02, rand()), mix(0.098, 0.116, rand()), -1 - kind);
    }
    bulk.sort((a, b) => b[6] - a[6] + 3 * (rand() - 0.5));
    // The edges come apart.
    for (let i = 0; i < 130; i++)
      put(
        loose,
        side() * mix(0.62, 1, rand() ** 1.6),
        mix(-0.1, 1.1, rand()),
        mix(0.94, 1.06, rand()),
        mix(0.055, 0.1, rand()),
        -1 - DENSE - (i % LOOSE),
      );
    for (let i = 0; i < 520; i++)
      put(
        single,
        side() * mix(i % 3 ? 0.55 : 0, 1, rand() ** 1.3),
        mix(-0.12, 1.12, rand()),
        mix(0.86, 1.2, rand()),
        mix(0.01, 0.026, rand() ** 1.5),
        ((rand() * 3) | 0) * 2,
      );
    // A few hurry ahead. A longer tail streams past the kanji once it is uncovered.
    for (let i = 0; i < 120; i++)
      put(
        single,
        i < 24 ? mix(0.75, 1, rand()) : -mix(0.6, 1, rand()),
        mix(-0.05, 1.05, rand()),
        mix(1.15, 1.5, rand()),
        mix(0.011, 0.028, rand()),
        ((rand() * 3) | 0) * 2,
      );
    // Close to the eye, quick and out of focus.
    for (let i = 0; i < 30; i++)
      put(
        near,
        mix(-0.8, 0.8, rand()),
        mix(-0.1, 1.1, rand()),
        mix(1.25, 1.5, rand()),
        mix(0.034, 0.066, rand()),
        ((rand() * 3) | 0) * 2 + 1,
      );
    return [...loose, ...bulk, ...loose.splice(0, 50), ...single, ...near];
  })();
  function drawGust(g) {
    const [W, H] = size,
      on = g > 0 && g < 1 && !!clumps?.length;
    if (gale.hidden === on) gale.hidden = !on;
    if (!on) return;
    const dpr = gale.width / W,
      mid = front(g) - 0.5,
      unit = Math.max(W, H * 1.45);
    w2.setTransform(1, 0, 0, 1, 0, 0);
    w2.clearRect(0, 0, gale.width, gale.height);
    for (const [u, v, pace, size, turn, tumble, kind] of bank) {
      const at = 0.5 + mid * pace + u,
        x = at * W,
        r = size * unit;
      if (x < -r || x > W + r) continue;
      // One long wave lifts and lowers all of them, each a little off the beat.
      const y = (v + 0.055 * Math.sin(at * 4.4 + tumble * 0.7)) * H,
        t = turn + tumble * (kind < 0 ? 1.4 : 5) * mid + (kind < 0 ? 0 : 0.5 * Math.sin(breath * 1.7 + turn)),
        flip = kind < 0 ? 1 : Math.cos(turn * 3 + mid * 4 * tumble + breath * 1.3),
        w = r * mix(0.35, 1, Math.abs(flip)) * (flip < 0 ? -1 : 1),
        cos = Math.cos(t) * dpr,
        sin = Math.sin(t) * dpr;
      w2.setTransform(cos, sin, -sin, cos, x * dpr, y * dpr);
      w2.drawImage(kind < 0 ? clumps[-1 - kind] : sprites[kind], -w, -r, 2 * w, 2 * r);
    }
  }

  /* ---------- one frame ---------- */
  // The kanji's box: as large as the window comfortably holds.
  const plate = (W, H) => Math.min(W * 0.62, H * 0.98, 760);
  function frame() {
    if (n.hidden || !state || !colors) return;
    const [W, H, dpr] = size,
      d = trial || (closed ? 0 : dive.value),
      lit = trial || light.value,
      e = dive.value,
      w = plate(W, H),
      unit = w / BOX[2],
      home = [W / 2 + (GATE[0] - BOX[0] - BOX[2] / 2) * unit, H / 2 + (GATE[1] - BOX[1] - BOX[3] / 2) * unit],
      // The point the camera flies to starts on the brushstroke and ends on the sun.
      sx = scene.SUN.x * W,
      sy = scene.SUN.y * H,
      vx = mix(home[0], sx, d),
      vy = mix(home[1], sy, d);

    // Behind the thickest part of the gust the one word is exchanged for the other.
    const g = gust.value,
      turned = g >= 0.5 && !kept;
    drawGust(g);

    // The two words above the wordmark. The brush reaches them a little earlier.
    if (!title.hidden) {
      const t = clamp(words.value * 1.25);
      put(title, {
        opacity: turned ? 0 : cover.value,
        transform: `translate(-50%,${(H / 2 - w * 0.2 * SMALL - 46).toFixed(2)}px)`,
        maskImage: t < 1 ? "linear-gradient(90deg,#000 42%,transparent 58%)" : "",
        maskPosition: t < 1 ? `${((1 - t) * 100).toFixed(2)}% 0` : "",
      });
    }

    // Landscape.
    const px = mix(home[0], sx, e),
      py = mix(home[1], sy, e);
    for (const place of [old, land]) {
      if (!place) continue;
      put(place, { opacity: place === land ? fresh.value : 1 });
      for (const l of place.layers) {
        const s = l.depth / (l.depth + 0.95 * (1 - e)),
          ox = l.pivot[0] * W,
          oy = l.pivot[1] * H;
        put(l.n, {
          transform: `${at2(px + s * (ox - sx) - ox + (lookX.value * W) / l.depth, py + s * (oy - sy) - oy + (lookY.value * H) / l.depth)} scale(${s.toFixed(5)})`,
        });
      }
    }

    // Paper and petals.
    c.setTransform(1, 0, 0, 1, 0, 0);
    c.clearRect(0, 0, air.width, air.height);
    const cam = d * TRAVEL,
      solid = trial ? 1 : cover.value;
    let front = 0;
    if (solid > 0.002 && cam < 1 + THICK * SHEETS) {
      front = Math.max(0, 1 - cam);
      if (petals && lit) drawPetals(Math.max(front, 0.16), 9, vx, vy);
      const reach = Math.hypot(W, H),
        paper = colors.sheets;
      for (let i = lit ? SHEETS - 1 : 0; i >= 0; i--) {
        const away = 1 + i * THICK - cam;
        if (away < 0.004) continue; // already behind the camera
        const s = unit / away;
        if (5 * s > reach) continue; // its opening is wider than the window
        // Paper this close is out of focus, and gone before it touches the eye.
        c.globalAlpha = solid * clamp((away - 0.015) / 0.15);
        c.fillStyle = paper[i];
        if (i) {
          // Light spills over the edges of every opening.
          const g = c.createRadialGradient(GATE[0], GATE[1], 0, GATE[0], GATE[1], (0.55 * reach) / s);
          g.addColorStop(0, scene.blend(paper[i], colors.sun, 0.75));
          g.addColorStop(0.4, scene.blend(paper[i], colors.sun, 0.22));
          g.addColorStop(1, paper[i]);
          c.fillStyle = g;
        }
        c.setTransform(dpr, 0, 0, dpr, 0, 0);
        c.beginPath();
        c.rect(0, 0, W, H);
        if (lit || d) {
          const cut = new Path2D();
          cut.rect(-(vx / s) + GATE[0] - 9, -(vy / s) + GATE[1] - 9, W / s + 18, H / s + 18);
          cut.addPath(kanji);
          c.setTransform(dpr * s, 0, 0, dpr * s, dpr * (vx - GATE[0] * s), dpr * (vy - GATE[1] * s));
          c.fill(cut, "evenodd");
        } else c.fill();
        // The ink of the front sheet thins from the brushstroke outwards.
        if (!i && lit && lit < 1) {
          const g = c.createRadialGradient(GATE[0], GATE[1], 0, GATE[0], GATE[1], 300);
          for (let o = 0; o <= 10; o++)
            g.addColorStop(o / 10, scene.fade(colors.text, WET * clamp((o / 10 - mix(-0.6, 1, lit)) / 0.6)));
          c.fillStyle = g;
          c.fill(kanji);
        }
      }
      c.globalAlpha = solid;
      // floe is written by the brush. The kanji is larger and still coming closer.
      if (trial || (!lit && words.value)) {
        const near = clamp((g - 0.5) / 0.3),
          s = unit * (turned ? mix(0.93, 1, near * near * (3 - 2 * near)) : SMALL);
        c.setTransform(
          dpr * s,
          0,
          0,
          dpr * s,
          dpr * (W / 2 - (BOX[0] + BOX[2] / 2) * s),
          dpr * (H / 2 - (BOX[1] + BOX[3] / 2) * s + (turned ? 0 : 16)),
        );
        c.fillStyle = stroke(trial || words.value);
        if (trial || !turned) c.fill(word, "evenodd");
        if (trial || turned) c.fill(kanji);
      }
      if (trial) {
        // Nobody sees the trial: paper covers it in the same frame. Two coats that
        // are not quite opaque, or the browser would skip what is under them.
        c.globalAlpha = 0.99;
        c.setTransform(dpr, 0, 0, dpr, 0, 0);
        c.fillStyle = colors.paper;
        c.beginPath();
        c.rect(0, 0, W, H);
        c.fill();
        c.fill();
      }
      c.globalAlpha = 1;
    }
    // Once the camera has arrived the country comes to life.
    if (petals && !trial && !playing && e === 1 && !solid)
      scene.ambient(c, { x: (lookX.value * W) / 6, y: (lookY.value * H) / 6, w: W, h: H }, dpr, breath);
    if (petals && !trial) drawPetals(0.16, front || 9, vx, vy);
    const v = veil.value;
    put(haze, { opacity: v, visibility: v > 0.002 ? "visible" : "hidden" });
  }

  // Ink with one wet edge, drawn from the left up to t.
  function stroke(t) {
    const g = c.createLinearGradient(BOX[0], 0, BOX[0] + BOX[2], 0),
      wet = 0.3,
      ink = colors.text,
      at = mix(-wet, 1, t);
    for (let o = 0; o <= 20; o++) {
      const a = clamp((o / 20 - at) / wet),
        soft = a * a * (3 - 2 * a);
      g.addColorStop(o / 20, scene.fade(ink, WET * (1 - soft)));
    }
    return g;
  }

  /* ---------- where it is seen ---------- */
  // Full bleed on the first page. Then it settles into the page area.
  function measure() {
    const W = innerWidth,
      H = innerHeight,
      dpr = Math.min(devicePixelRatio || 1, 2, Math.sqrt(5e6 / (W * H)));
    size = [W, H, dpr];
    air.width = Math.round(W * dpr);
    air.height = Math.round(H * dpr);
    if (playing) unfurl();
    draw();
  }

  // The gust moves too fast for more detail than this.
  function unfurl() {
    const dpr = Math.min(size[2], 1.25);
    gale.width = Math.round(size[0] * dpr);
    gale.height = Math.round(size[1] * dpr);
  }

  /* ---------- petals run on their own clock ---------- */
  let clock = 0;
  function tick(now) {
    clock = 0;
    if (n.hidden || !petals || !blowing()) return;
    const dt = Math.min(1 / 30, (now - last) / 1000);
    last = now;
    drift(dt);
    draw();
    clock = requestAnimationFrame(tick);
  }
  const blowing = () =>
    !document.hidden && !reduced() && (wind.target || wind.value) && (playing || document.hasFocus());
  function breathe() {
    if (n.hidden) return;
    for (const a of sway) blowing() ? a.play() : a.pause();
    if (!clock && blowing()) {
      last = performance.now();
      clock = requestAnimationFrame(tick);
    }
  }

  /* ---------- the running order ---------- */
  // Time that only passes while someone can see it.
  async function rest(ms) {
    for (let then = await nextFrame(); ms > 0;) {
      const now = await nextFrame();
      ms -= Math.min(34, now - then);
      then = now;
    }
  }
  function open() {
    fading?.cancel();
    if (n.hidden) {
      n.hidden = false;
      measure();
    }
    document.body.classList.add("filming");
    if (!land && !draft) paint();
  }
  // Without motion, or when setup is entered halfway: the evening, already there.
  function still() {
    take++;
    playing = false;
    open();
    title.hidden = skip.hidden = true;
    closed = false;
    for (const [s, v] of [
      [words, 0],
      [gust, 0],
      [light, 1],
      [dive, 1],
      [cover, 0],
      [wind, 1],
    ])
      s.set(v);
    breathe();
  }
  // Resolves when the evening is in view: at the end, or as soon as it is skipped.
  function play(again) {
    done?.();
    const mine = ++take;
    return new Promise((ready) => {
      done = ready;
      run(() => mine !== take, again).then((complete) => {
        if (!complete) return;
        playing = false;
        ready();
      });
    });
  }
  // The first wash of a wordmark in a new process drops frames. The welcome page
  // needs one soon, so it happens here first, underneath the paper.
  function rehearse() {
    const stand = el('<div class="beat center cur stand"></div>'),
      mark = wordmark();
    stand.append(mark.n);
    n.prepend(stand);
    return mark.c.to(1, "wash").then(() => stand.remove());
  }
  async function run(gone, again) {
    playing = true;
    open();
    typefaces();
    skip.hidden = false;
    skip.animate({ opacity: [0, 1] }, reduced() ? FADE : { duration: 640, easing: floeCurve.CSS });
    light.set(0);
    words.set(0);
    unfurl();
    closed = true;
    kept = false;
    if (again) {
      // The paper comes back over the evening before the camera does.
      wind.to(0, "step");
      veil.to(0, "step");
      await cover.to(1, "glass");
      if (gone()) return;
      if (ready && !clumps?.length) scatter();
    } else {
      cover.set(1);
      rehearsed = false;
      rehearse().then(() => (rehearsed = true));
    }
    for (const s of [gust, dive, wind, veil]) s.set(0);
    closed = false;
    title.hidden = false;
    draw();
    // The landscape is painted behind the empty page, but nobody waits long for it.
    for (let left = 60; !(ready && rehearsed) && left > 0 && !gone(); left--) await rest(30);
    await rest(again ? 160 : 300);
    await typefaces();
    if (gone()) return;
    await words.to(1, "write");
    await rest(650);
    if (gone()) return;
    while (!ready && !gone()) await nextFrame();
    if (gone()) return;
    for (const q of petals) q.z = mix(1.05, 3.2, Math.random());
    wind.set(1);
    breathe();
    gust.to(1, "gust");
    while (gust.value < 0.8 && !gone()) await nextFrame();
    await rest(200);
    if (gone()) return;
    light.to(1, "write");
    await rest(440);
    if (gone()) return;
    dive.to(1, "dive").then((ok) => ok && cover.set(0));
    while (dive.value < 0.86 && !gone()) await nextFrame();
    if (gone()) return;
    title.hidden = true;
    dismissSkip();
    await rest(1400);
    return !gone();
  }
  function dismissSkip() {
    if (skip.hidden || skip.inert) return;
    skip.inert = true;
    skip.animate([{ opacity: 1 }, { opacity: 0 }], reduced() ? FADE : { duration: 360, easing: floeCurve.CSS }).onfinish = () => {
      skip.hidden = true;
      skip.inert = false;
    };
  }
  // Skipping dissolves the paper, or lets a camera already on its way arrive.
  function cut() {
    if (!playing) return;
    take++;
    playing = false;
    kept = gust.value < 0.5;
    dismissSkip();
    wind.to(1, "step");
    if (gust.target) gust.to(1, "write"); // the petals already here blow away
    if (light.value) {
      title.hidden = true;
      light.to(1, "step");
      dive.to(1, "wash").then((ok) => ok && cover.set(0));
    } else {
      closed = true;
      dive.set(1);
      cover.to(0, "step").then((ok) => ok && (title.hidden = true));
    }
    breathe();
    leavePaper(done, take);
  }
  // The poem starts on an empty stage, not over the last word of the film.
  async function leavePaper(done, mine) {
    for (const from = performance.now(); cover.value > 0.06 && take === mine && performance.now() - from < 1600; ) await nextFrame();
    done();
  }
  // Petals near a point are blown away from it, as a new ink spreads from there.
  function puff(x, y) {
    if (n.hidden || !petals || reduced()) return;
    const [W, H] = size;
    for (const q of petals) {
      const dx = (scene.SUN.x * W + (q.x * H) / q.z - x) / H,
        dy = (scene.SUN.y * H + (q.y * H) / q.z - y) / H,
        far = Math.hypot(dx, dy) || 1,
        push = (1.5 * q.z) / (0.35 + far * 2.2);
      q.px = (dx / far) * push;
      q.py = (dy / far) * push;
    }
  }
  function look(x, y) {
    if (n.hidden || reduced()) return;
    lookX.to(x, "write");
    lookY.to(y, "write");
  }
  // The setup is over. The painted evening gives way to the one behind the new tab.
  let fading;
  function fade() {
    if (n.hidden) return;
    const mine = ++take;
    playing = false;
    document.body.classList.remove("filming");
    fading = n.animate({ opacity: [1, 0] }, { duration: reduced() ? 160 : 760, easing: floeCurve.CSS, fill: "forwards" });
    fading.onfinish = () => mine === take && close();
  }
  function close() {
    fading?.cancel();
    lookX.set(0);
    lookY.set(0);
    take++;
    painting++;
    clearTimeout(resized);
    playing = false;
    for (const a of sway) a.cancel();
    sway = [];
    dropLand(land);
    dropLand(old);
    dropLand(draft);
    scene.clearCache();
    tintWash.style.opacity = "0";
    ready = false;
    paintedNight = null;
    toneNight = null;
    land = old = draft = petals = sprites = clumps = colors = null;
    done?.();
    n.hidden = title.hidden = gale.hidden = skip.hidden = true;
    air.width = air.height = gale.width = gale.height = 0;
    document.body.classList.remove("filming");
  }
  addEventListener("resize", () => {
    if (n.hidden) return;
    measure();
    clearTimeout(resized);
    resized = setTimeout(paint, 200);
  });
  night.addEventListener("change", () => n.hidden || paint());
  skip.onclick = cut;
  return {
    veil,
    play,
    still,
    cut,
    close,
    fade,
    look,
    puff,
    tint,
    breathe,
    get playing() {
      return playing;
    },
    get on() {
      return !n.hidden;
    },
    // How much of the film's paper, and the word on it, is still in the way.
    get paper() {
      return n.hidden ? 0 : cover.value;
    },
  };
})();
