/* The opening film: "welcome to floe" on plain paper, floe washing into 流氷, and
   one camera move through the brushstroke of 氷 into an evening in the country.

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
    COUNT = 46;
  const n = el('<div id="film" aria-hidden="true" hidden><canvas class="air"></canvas><div class="mist"></div></div>'),
    air = n.firstChild,
    haze = n.lastChild,
    c = air.getContext("2d"),
    title = el('<p id="title" class="disp" aria-hidden="true" hidden>welcome to</p>'),
    skip = el('<button id="skip" class="txt" hidden>Skip intro</button>'),
    word = new Path2D(P.word),
    kanji = new Path2D(P.kanji);
  $("panes").prepend(n);
  $("panes").append(title, skip);

  const draw = batch(frame),
    ratio = (x) => S(x, draw, "ratio"),
    words = ratio(0), // "welcome to floe" being written
    change = ratio(0), // floe washes into the kanji
    leaving = ratio(0), // "welcome to" goes, floe comes closer
    light = ratio(0), // the ink thins and lets the evening through
    dive = ratio(1), // the camera, from the paper to its last position
    cover = ratio(0), // the paper itself
    veil = ratio(0), // mist behind the setup's words
    fresh = ratio(1), // a newly painted landscape
    wind = ratio(0); // petals
  haze.style.opacity = 0;
  let land = null,
    old = null,
    draft = null, // still being painted
    ready = false,
    rehearsed = true,
    take = 0, // changes whenever a run is skipped or replaced
    playing = false,
    closed = false, // the paper stays shut while the landscape is already at rest
    done,
    colors,
    size = [0, 0, 1],
    clip = "",
    sway = [],
    painting = 0,
    tone = "", // the ink it was painted from
    trial = 0, // draws the dive once, unseen, so its first real frame is not the slow one
    resized;
  const night = matchMedia("(prefers-color-scheme: dark)");

  /* ---------- the landscape ---------- */
  const nextFrame = () => new Promise((done) => requestAnimationFrame(done));
  async function paint() {
    const id = ++painting;
    tone = prefs.theme;
    colors ||= inked(scene.palette(THEMES[prefs.theme], night.matches));
    draft?.remove();
    const next = (draft = el('<div class="land draft"></div>'));
    air.before(next);
    await scene.paint(
      next,
      innerWidth,
      innerHeight,
      THEMES[prefs.theme],
      night.matches,
      () => (id === painting ? nextFrame() : new Promise(() => {})), // a newer painting has taken over
    );
    // Let the one before finish soaking through.
    while (id === painting && fresh.value < 1) await nextFrame();
    if (id !== painting || n.hidden) return;
    draft = null;
    old?.remove();
    old = land;
    land = next;
    colors = inked(next.p);
    if (!reduced()) scatter();
    for (const d of playing && !light.value && !words.value ? [0.02, 0.3, 0.6] : []) {
      trial = d;
      frame();
      trial = 0;
      await nextFrame();
      if (id !== painting || n.hidden) return;
    }
    // A new ink or appearance soaks through the old one.
    land.classList.remove("draft");
    ready = true;
    for (const a of sway) a.cancel();
    sway = reduced() ? [] : land.layers.flatMap((l) => (l.sway ? [breeze(l)] : []));
    fresh.set(old ? 0 : 1);
    if (!old && !playing) land.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 420, easing: "ease" });
    fresh.to(1, "ink").then((ok) => {
      if (!ok) return;
      old?.remove();
      old = null;
    });
    quiet();
  }
  function tint() {
    if (!n.hidden && tone !== prefs.theme) paint();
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
    last = 0,
    breath = 0;
  function scatter() {
    const rand = scene.dice(12),
      dpr = size[2];
    sprites = [1, 2, 3].flatMap((tone) =>
      [0, 1.6].map((soft) =>
        scene.stamp(40, dpr, (g) => {
          if (soft) g.filter = `blur(${soft * dpr}px)`;
          g.translate(0, 9);
          scene.petal(g, 18);
          const f = g.createLinearGradient(0, 0, 0, -18);
          f.addColorStop(0, colors.bloom[tone - 1]);
          f.addColorStop(0.35, colors.bloom[tone]);
          f.addColorStop(1, colors.bloom[tone + 1]);
          g.fillStyle = f;
          g.fill();
        }),
      ),
    );
    petals = Array.from({ length: COUNT }, () => ({
      x: mix(-1.5, 1, rand()),
      y: mix(-1.2, 0.8, rand()),
      z: mix(0.45, 3, rand()),
      kind: (rand() * 3) | 0,
      a: rand() * 7,
      b: rand() * 7,
      spin: mix(0.5, 1.5, rand()) * (rand() < 0.5 ? -1 : 1),
      fall: mix(0.05, 0.1, rand()),
      age: 1,
    }));
  }
  const PACE = 1 / 16;
  function drift(dt, speed) {
    breath += dt;
    const gust = 1 + 0.35 * Math.sin(breath * 0.7) + 0.2 * Math.sin(breath * 1.9 + 1);
    for (const q of petals) {
      q.a += dt * q.spin * 1.1;
      q.b += dt * (1.2 + Math.abs(q.spin));
      q.x += dt * (0.085 * gust + 0.03 * Math.sin(q.b * 0.8));
      q.y += dt * (q.fall + 0.03 * Math.cos(q.b));
      q.z -= dt * (0.02 + speed);
      q.age = Math.min(1, q.age + dt * 1.4);
      const [W, H] = size,
        wide = (0.5 * q.z * W) / H + 0.5;
      if (q.z < 0.16 || q.x > wide + 0.6 || q.y > q.z * 0.6 + 0.35) {
        // Start again upwind, out of sight or far away.
        const far = q.z < 0.16;
        q.z = far ? mix(2, 3.2, Math.random()) : mix(0.4, 3, Math.random() ** 1.4);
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
      const x = vx + (q.x * H) / q.z,
        y = vy + (q.y * H) / q.z,
        r = clamp((0.021 * H) / q.z, 3, 90);
      if (x < -r || x > W + r || y < -r || y > H + r) continue;
      const flip = Math.cos(q.b);
      c.globalAlpha = (trial ? 1 : wind.value) * q.age * clamp((q.z - 0.16) / 0.16) * mix(0.95, 0.6, clamp(q.z / 3));
      const t = q.a + 0.6 * Math.sin(q.b * 0.5),
        w = r * mix(0.3, 1, Math.abs(flip)) * (flip < 0 ? -1 : 1);
      c.setTransform(dpr * Math.cos(t), dpr * Math.sin(t), -dpr * Math.sin(t), dpr * Math.cos(t), dpr * x, dpr * y);
      c.drawImage(sprites[q.kind * 2 + (q.z < 0.5 ? 1 : 0)], -w, -r, 2 * w, 2 * r);
    }
    c.globalAlpha = 1;
  }

  /* ---------- one frame ---------- */
  // The kanji's box: as large as the window comfortably holds.
  const plate = (W, H) => Math.min(W * 0.62, H * 0.98, 760);
  function frame() {
    if (n.hidden || !state) return;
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

    // The two words above the wordmark. The brush reaches them a little earlier.
    const k = leaving.value,
      small = mix(0.62, 1, k);
    if (!title.hidden) {
      const t = clamp(words.value * 1.25);
      put(title, {
        opacity: cover.value * (1 - clamp(k * 1.8)),
        transform: `translate(-50%,${(H / 2 - w * 0.2 * small - 46 - 16 * k).toFixed(2)}px)`,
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
          transform: `${at2(px + s * (ox - sx) - ox, py + s * (oy - sy) - oy)} scale(${s.toFixed(5)})`,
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
      // floe is written by the brush, then the same stroke turns it into 流氷.
      if (trial || (!lit && words.value)) {
        const s = unit * small;
        c.setTransform(
          dpr * s,
          0,
          0,
          dpr * s,
          dpr * (W / 2 - (BOX[0] + BOX[2] / 2) * s),
          dpr * (H / 2 - (BOX[1] + BOX[3] / 2) * s + 16 * (1 - k)),
        );
        const t = trial || change.value;
        if (t < 1) {
          c.fillStyle = stroke(t ? 1 - t : words.value, !!t);
          c.fill(word, "evenodd");
        }
        if (t) {
          c.fillStyle = stroke(t);
          c.fill(kanji);
        }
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
    if (petals && !trial) drawPetals(0.16, front || 9, vx, vy);
    put(haze, { opacity: veil.value });
  }

  // Ink with one wet edge, drawn from the left up to t. The wash takes it away
  // from the left as well, so what goes and what comes share that edge.
  function stroke(t, from) {
    const g = c.createLinearGradient(BOX[0], 0, BOX[0] + BOX[2], 0),
      wet = 0.3,
      ink = colors.text,
      at = from ? mix(-wet, 1, 1 - t) : mix(-wet, 1, t);
    for (let o = 0; o <= 20; o++) {
      const a = clamp((o / 20 - at) / wet),
        soft = a * a * (3 - 2 * a);
      g.addColorStop(o / 20, scene.fade(ink, WET * (from ? soft : 1 - soft)));
    }
    return g;
  }

  /* ---------- where it is seen ---------- */
  // Full bleed on the first page. Then it settles into the page area.
  function place(side) {
    if (n.hidden) return;
    const a = present.value,
      d = inPlay.has(6) ? Math.abs(beatAt(6)) : 1,
      l = Math.max(main.x, side),
      edges = [main.y, innerWidth - main.x - main.w, innerHeight - main.y - main.h, l],
      next = a
        ? `inset(${edges.map((v) => (v * a).toFixed(2) + "px").join(" ")} round ${
            l > main.x + 0.6 ? [0, 11, 11, 0].map((r) => r * a + "px").join(" ") : 11 * a + "px"
          })`
        : "";
    if (clip !== next) n.style.clipPath = clip = next;
    put(n, { opacity: clamp(d) });
    // The first page is narrower than the others, and so is its mist.
    const move = at2((l + main.x + main.w - innerWidth) * 0.5 * a, main.y * 0.5 * a);
    put(haze, { transform: `${move} scale(${mix(0.7, 1, a).toFixed(4)},${mix(0.9, 1, a).toFixed(4)})` });
  }
  function measure() {
    const W = innerWidth,
      H = innerHeight,
      dpr = Math.min(devicePixelRatio || 1, 2, Math.sqrt(5e6 / (W * H)));
    size = [W, H, dpr];
    air.width = Math.round(W * dpr);
    air.height = Math.round(H * dpr);
    draw();
  }

  /* ---------- petals run on their own clock ---------- */
  let clock = 0;
  function tick(now) {
    clock = 0;
    if (n.hidden || !petals || !blowing()) return;
    const dt = Math.min(1 / 30, (now - last) / 1000);
    last = now;
    drift(dt, Math.max(0, dive.velocity) * TRAVEL * 0.55);
    frame();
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
      [change, 0],
      [leaving, 0],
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
    skip.hidden = false;
    enter(skip, 0);
    light.set(0);
    closed = true;
    if (again) {
      // The paper comes back over the evening before the camera does.
      wind.to(0, "step");
      veil.to(0, "step");
      await cover.to(1, "glass");
      if (gone()) return;
    } else {
      cover.set(1);
      rehearsed = false;
      rehearse().then(() => (rehearsed = true));
    }
    for (const s of [words, change, leaving, dive, wind, veil]) s.set(0);
    closed = false;
    title.hidden = false;
    draw();
    // The landscape is painted behind the empty page, but nobody waits long for it.
    for (let left = 60; !(ready && rehearsed) && left > 0 && !gone(); left--) await rest(30);
    await rest(again ? 160 : 300);
    if (gone()) return;
    await words.to(1, "write");
    await rest(650);
    if (gone()) return;
    leaving.to(1, "wash");
    await rest(240);
    if (gone()) return;
    await change.to(1, "wash");
    while (!ready && !gone()) await nextFrame();
    await rest(260);
    if (gone()) return;
    wind.to(1, "wash");
    light.to(1, "write");
    breathe();
    await rest(480);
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
    skip.animate([{ opacity: 1 }, { opacity: 0 }], reduced() ? FADE : timing("step")).onfinish = () => {
      skip.hidden = true;
      skip.inert = false;
    };
  }
  // Skipping dissolves the paper, or lets a camera already on its way arrive.
  function cut() {
    if (!playing) return;
    take++;
    playing = false;
    dismissSkip();
    wind.to(1, "step");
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
    done();
  }
  function close() {
    take++;
    painting++;
    playing = false;
    for (const a of sway) a.cancel();
    sway = [];
    land?.remove();
    old?.remove();
    draft?.remove();
    ready = false;
    land = old = draft = petals = sprites = colors = null;
    done?.();
    n.hidden = title.hidden = skip.hidden = true;
    air.width = air.height = 0;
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
    place,
    tint,
    breathe,
    get playing() {
      return playing;
    },
    get on() {
      return !n.hidden;
    },
  };
})();
