/* The country behind a new tab. The land and two cherry trees are pictures, one
   for each light of the day, mixed for the minute it is. Everything else is
   drawn here and never stops: clouds in three depths, trees that lean in the
   wind, petals or fireflies, birds, and light on the water. One clock at 30
   frames a second moves all of it. The type in front never moves. */
const sky = (() => {
  const n = $("scenery"),
    view = el(
      `<div class="sky-view"><canvas class="sky-stars"></canvas><i class="sky-orb"></i><i class="sky-glow"></i>${scene.CLOUDS.map(
        () => '<canvas class="sky-cloud"></canvas>',
      ).join("")}<canvas class="sky-land"></canvas><canvas class="sky-tree"></canvas><canvas class="sky-tree"></canvas></div>`,
    ),
    dim = el('<i class="sky-dim"></i>'),
    air = el('<canvas id="air"></canvas>'),
    c = air.getContext("2d"),
    [stars, orb, glow] = view.children,
    clouds = [...view.querySelectorAll(".sky-cloud")],
    land = view.querySelector(".sky-land"),
    trees = [...view.querySelectorAll(".sky-tree")],
    [WIDE, HIGH] = scene.PICTURE,
    TREES = ["grove", "branch"],
    VEIL = "#0b1a3e",
    FRAME_MS = 32, // about 30 a second is enough for a breeze and keeps a laptop cool
    WATCH_MS = 20000;
  n.append(view, dim, air);

  let petals,
    sprites,
    bloom,
    raf = 0,
    timer = 0,
    watch = 0,
    last = 0,
    clock = 0,
    on = false,
    calm = false,
    held = false, // the pictures are wanted
    clash = false,
    size = [0, 0, 1],
    box = { x: 0, y: 0, w: 0, h: 0 },
    baked = "",
    waiting = [];
  const pictures = new Map(), // null while one is on its way
    lean = [0, 0].map(() => S(0, () => place(), "ratio")),
    wind = S(0, () => {}, "ratio"); // a gust, in windows per second
  function place() {
    n.style.setProperty("--px", (-9 * lean[0].value).toFixed(2) + "px");
    n.style.setProperty("--py", (-6 * lean[1].value).toFixed(2) + "px");
  }
  function measure() {
    const W = n.offsetWidth,
      H = n.offsetHeight,
      dpr = Math.min(devicePixelRatio || 1, 1.5),
      s = Math.max(W / WIDE, H / HIGH);
    size = [W, H, dpr];
    air.width = Math.round(W * dpr);
    air.height = Math.round(H * dpr);
    box = { x: (W - WIDE * s) / 2, y: (H - HIGH * s) * 0.6, w: WIDE * s, h: HIGH * s };
    put(view, { left: box.x + "px", top: box.y + "px", width: box.w + "px", height: box.h + "px" });
  }

  /* ---------- the pictures ---------- */
  window.receiveSky = async (name, data) => {
    if (!held || !pictures.has(name)) return;
    const img = new Image();
    img.src = "data:image/webp;base64," + data;
    await img.decode();
    if (!held || !pictures.has(name)) return;
    pictures.set(name, img);
    bake();
  };
  // Which pictures the light needs. Asks for the missing ones and drops the rest.
  function gather(f) {
    const need = new Set([...(f.blend ? f.lands : f.lands.slice(0, 1)), ...TREES]);
    for (const name of pictures.keys()) if (!need.has(name)) pictures.delete(name);
    for (const name of need)
      if (!pictures.has(name)) {
        pictures.set(name, null);
        send({ sky: name });
      }
    return [...need].every((name) => pictures.get(name));
  }
  // Drawn once and then only moved. `fine` is how many of its pixels the window
  // can show. Bitmap renderers and software canvases both took more memory.
  function lay(canvas, w, h, fine, draw) {
    canvas.width = Math.ceil(w * fine);
    canvas.height = Math.ceil(h * fine);
    const g = canvas.getContext("2d");
    g.scale(fine, fine);
    draw(g);
  }
  function drop(canvas) {
    canvas.width = canvas.height = 0;
  }
  // Mix the land, light the blossom and lay the sun's path on the water. Once,
  // and again when the light has moved on far enough to be seen.
  function bake() {
    const f = daylight.now;
    if (!held || !f) return;
    const p = scene.palette(THEMES[prefs.theme], isNight()),
      fine = clamp((box.w * size[2]) / WIDE, 0.5, 1),
      key = [fine.toFixed(2), f.lands, f.blend.toFixed(2), f.shade, f.shading.toFixed(2), f.orb.x.toFixed(2), f.orb.y.toFixed(2), f.cloud, prefs.theme].join();
    if (key !== baked) {
      if (!gather(f)) return;
      baked = key;
      const at = { W: WIDE, H: HIGH, p, rand: scene.dice(8) },
        one = pictures.get(f.lands[0]);
      lay(land, one.width, one.height, fine, (g) => {
        // Added up, two halves of the same mist are the same mist.
        g.globalCompositeOperation = "lighter";
        g.globalAlpha = 1 - f.blend;
        g.drawImage(one, 0, 0);
        if (f.blend) {
          g.globalAlpha = f.blend;
          g.drawImage(pictures.get(f.lands[1]), 0, 0);
        }
        g.globalAlpha = 1;
        g.globalCompositeOperation = "source-atop";
        g.translate(0, one.height - HIGH);
        scene.reflection(g, at, 0.9);
      });
      trees.forEach((tree, i) => {
        const img = pictures.get(TREES[i]);
        lay(tree, img.width, img.height, fine, (g) => {
          g.drawImage(img, 0, 0);
          g.globalCompositeOperation = "source-atop";
          g.globalAlpha = f.shading;
          g.fillStyle = f.shade;
          g.fillRect(0, 0, img.width, img.height);
        });
      });
      scene.CLOUDS.forEach(({ box: [top, bottom], scale, seed }, i) =>
        lay(clouds[i], 2 * WIDE, (bottom - top) * HIGH, scale * fine, (g) => {
          g.translate(0, -top * HIGH);
          // The same clouds twice, so the strip can start again unseen.
          for (const x of [0, WIDE]) {
            g.save();
            g.beginPath();
            g.rect(x, 0, WIDE, HIGH);
            g.clip();
            g.translate(x, 0);
            scene.clouds(g, { ...at, rand: scene.dice(seed) }, i, true);
            g.restore();
          }
        }),
      );
      // The host has them. A decoded copy is worth 4 MB each, and minutes pass
      // before they are needed again.
      pictures.clear();
      if (!f.stars) drop(stars);
      else lay(stars, WIDE, Math.round(HIGH * 0.6), fine, (g) => scene.starlight(g, WIDE, HIGH));
    }
    n.dataset.phase = f.phase;
    view.classList.add("baked");
    for (const done of waiting.splice(0)) done();
  }
  // The parts that are only styles follow every minute.
  function paint() {
    const f = daylight.now;
    if (!f) return;
    const p = scene.palette(THEMES[prefs.theme], isNight()),
      r = scene.orbSize(f.orb) * 2;
    put(view, { backgroundImage: `linear-gradient(${p.sky.map((s, i) => `${s} ${scene.STOPS[i] * 70}%`).join()})` });
    put(orb, {
      left: f.orb.x * 100 + "%",
      top: f.orb.y * 100 + "%",
      height: r * 100 + "%",
      backgroundImage:
        (f.orb.moon ? "radial-gradient(22% 20% at 36% 38%,#8f9cbd40,transparent),radial-gradient(30% 24% at 60% 62%,#8f9cbd38,transparent)," : "") +
        `linear-gradient(${p.disc})`,
      boxShadow: `0 0 3vmax .4vmax ${scene.fade(p.sun, f.orb.moon ? 0.3 : 0.6)}`,
    });
    const a = (k) => scene.fade(p.glow, f.glowing * k),
      at = `${f.orb.x * 100}% ${Math.min(f.orb.y, 0.72) * 100}%`;
    put(glow, {
      backgroundImage: `radial-gradient(28% 32% at ${at},${a(0.75)},transparent),radial-gradient(64% 58% at ${at},${a(0.75)},${a(0.3)} 45%,transparent)`,
    });
    put(stars, { opacity: f.stars });
    for (const cloud of clouds) put(cloud, { opacity: f.clouds });
    contrast(f, p);
  }

  /* ---------- words on the sky ---------- */
  // The light follows the clock and the paper follows the appearance, so they can
  // disagree. Words on the bare sky then take the other ink, glass takes on more
  // paper, and a dark window turns the daylight down.
  const channel = (v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4),
    luminance = (hex) => [0.2126, 0.7152, 0.0722].reduce((sum, k, i) => sum + k * channel(parseInt(hex.slice(1 + 2 * i, 3 + 2 * i), 16) / 255), 0),
    ratio = (a, b) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
  const shadeOf = (f) => (isNight() ? 0.34 * f.daylight : 0);
  function contrast(f, p) {
    const night = isNight(),
      veil = shadeOf(f),
      inks = ["light", "dark"].map((k) => THEMES[prefs.theme][k].ink),
      behind = luminance(scene.blend(scene.blend(p.sky[1], p.sky[2], 0.82), VEIL, veil)),
      [mine, other] = (night ? inks.reverse() : inks).map((ink) => ratio(luminance(ink), behind)),
      flip = mine < 3 && other > mine;
    shade(dim);
    panes.style.setProperty("--say", inks[+flip]);
    disagree(on && flip);
  }
  const shade = (node) => put(node, { backgroundColor: VEIL, opacity: shadeOf(daylight.now) });
  function disagree(yes) {
    if (clash === yes) return;
    clash = yes;
    if (state) updateChoices();
  }

  /* ---------- what flies ---------- */
  function press() {
    const f = daylight.now;
    if (!f || bloom === f.bloom.join()) return;
    bloom = f.bloom.join();
    const dpr = size[2],
      petal = (g, k) => {
        g.translate(0, 10);
        scene.petal(g, 20);
        const shine = g.createLinearGradient(0, 0, 0, -20);
        shine.addColorStop(0, f.bloom[k - 1]);
        shine.addColorStop(0.4, f.bloom[k]);
        shine.addColorStop(1, f.bloom[k + 1]);
        g.fillStyle = shine;
        g.fill();
      };
    // Soft layered stamps avoid slow/inconsistent canvas ctx.filter blur on WKWebView.
    sprites = [1, 2, 3].flatMap((k) =>
      [0, 1, 2].map((soft) =>
        scene.stamp(60, dpr * 1.25, (g) => {
          if (!soft) return petal(g, k);
          const passes = soft === 2
            ? [[1.42, 0.16], [1.22, 0.24], [1.02, 0.34]]
            : [[1.22, 0.24], [1.04, 0.46]];
          for (const [sc, a] of passes) {
            g.save();
            g.globalAlpha = a;
            g.scale(sc, sc);
            petal(g, k);
            g.restore();
          }
        }),
      ),
    );
  }
  function scatter() {
    const rand = scene.dice(44);
    petals = Array.from({ length: 38 }, (_, i) => {
      const z = i < 5 ? mix(0.44, 0.68, rand()) : mix(0.85, 2.7, rand());
      return { x: rand() * 1.2 - 0.1, y: rand() * 1.2 - 0.1, z, kind: (rand() * 3) | 0, a: rand() * 7, b: rand() * 7, spin: mix(0.4, 1.2, rand()) * (rand() < 0.5 ? -1 : 1) };
    }).sort((a, b) => a.kind - b.kind);
  }
  function blow(dt) {
    const [W, H, dpr] = size,
      breeze = 1 + 0.35 * Math.sin(clock * 0.55) + 0.2 * Math.sin(clock * 1.5 + 1),
      gust = wind.value,
      many = daylight.now.petals * petals.length;
    petals.forEach((q, i) => {
      const near = 1 / q.z,
        there = clamp(many - i); // the last one fades as they get fewer
      q.a += dt * q.spin * (1 + Math.abs(gust) * 5);
      q.b += dt * (0.9 + Math.abs(q.spin)) * (1 + Math.abs(gust) * 3);
      q.x += dt * near * (0.03 * breeze + 0.01 * Math.sin(q.b * 0.8) + gust);
      q.y += dt * near * (0.028 + 0.011 * Math.cos(q.b) - 0.1 * Math.abs(gust) * Math.sin(q.b));
      if (q.x > 1.12) q.x -= 1.24;
      else if (q.x < -0.12) q.x += 1.24;
      if (q.y > 1.12) q.y -= 1.24;
      if (!there) return;
      const r = clamp(14 * near, 4.5, 34) * clamp(H / 780, 0.7, 1.4),
        flip = Math.cos(q.b),
        w = r * mix(0.32, 1, Math.abs(flip)) * (flip < 0 ? -1 : 1),
        t = q.a + 0.6 * Math.sin(q.b * 0.5),
        cos = Math.cos(t) * dpr,
        sin = Math.sin(t) * dpr;
      c.globalAlpha = there * (q.z < 0.8 ? 0.84 : mix(0.95, 0.62, clamp(q.z / 3)));
      c.setTransform(cos, sin, -sin, cos, (q.x * W - 14 * near * lean[0].value) * dpr, (q.y * H - 9 * near * lean[1].value) * dpr);
      c.drawImage(sprites[q.kind * 3 + (q.z < 0.8 ? 2 : q.z > 2 ? 1 : 0)], -w * 1.5, -r * 1.5, 3 * w, 3 * r);
    });
  }
  function draw(dt) {
    const [W, H, dpr] = size;
    if (!W || !H || !daylight.now || !sprites) return;
    c.setTransform(1, 0, 0, 1, 0, 0);
    c.globalAlpha = 1;
    c.clearRect(0, 0, air.width, air.height);
    ambient(c, box, dpr, clock);
    blow(dt);
    // The big layers only move. Nothing in them is drawn again.
    clouds.forEach((cloud, i) => {
      const { lap } = scene.CLOUDS[i];
      cloud.style.transform = `translate3d(${(-50 * ((clock / lap + i * 0.37) % 1)).toFixed(4)}%,0,0)`;
    });
    trees.forEach((tree, i) => {
      const [deg, s] = [[0.24, 10.4], [0.45, 8.6]][i],
        turn = Math.sin((clock * 2 * Math.PI) / s) + 0.35 * Math.sin((clock * 2 * Math.PI) / (s * 0.37)) + 3 * wind.value;
      tree.style.transform = `rotate(${(deg * turn).toFixed(4)}deg)`;
    });
    glow.style.opacity = (0.82 + 0.18 * Math.sin(clock * 0.42)).toFixed(3);
  }
  const { ambient } = scene;

  /* ---------- the clock ---------- */
  const awake = () => on && !calm && !document.hidden;
  function stop() {
    clearTimeout(timer);
    cancelAnimationFrame(raf);
    timer = raf = 0;
    n.classList.remove("living");
  }
  // Sleeping between two frames keeps a 144 Hz screen from waking the page 144 times.
  function next() {
    timer = setTimeout(() => (raf = requestAnimationFrame(tick)), FRAME_MS - 10);
  }
  function tick(now) {
    timer = raf = 0;
    if (!awake() || reduced()) return stop();
    const dt = Math.min(0.08, (now - last) / 1000);
    last = now;
    clock += dt;
    draw(dt);
    next();
  }
  function run() {
    clearInterval(watch);
    watch = 0;
    if (on && !document.hidden) {
      daylight.ask();
      watch = setInterval(daylight.ask, WATCH_MS);
    }
    if (!awake() || !daylight.now) return stop();
    if (!petals) scatter();
    if (!size[0]) measure();
    press();
    if (reduced()) {
      stop();
      return draw(0);
    }
    n.classList.add("living");
    if (raf || timer) return;
    draw(0);
    last = performance.now();
    next();
  }
  addEventListener("resize", () => {
    if (!on) return;
    measure();
    bake();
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
  function hold() {
    held = true;
    if (!size[0]) measure();
    daylight.ask();
    bake();
  }
  return {
    // Paint the first frame without advancing the wind or starting a clock.
    prepare() {
      if (!petals) scatter();
      measure();
      press();
      paint();
      draw(0);
    },
    show(yes) {
      on = yes;
      if (yes) {
        hold();
        measure();
        paint();
        return run();
      }
      stop();
      clearInterval(watch);
      watch = 0;
      air.width = air.height = 0;
      size = [0, 0, 1];
      sprites = bloom = null;
      disagree(false);
    },
    // Nobody can see it any more. Nothing of it stays in memory.
    clear() {
      if (on) return;
      held = false;
      baked = "";
      pictures.clear();
      waiting = [];
      view.classList.remove("baked");
      delete n.dataset.phase;
      for (const canvas of [stars, land, ...trees, ...clouds]) drop(canvas);
    },
    // The same evening in small, for the windows drawn in the setup.
    async postcard() {
      hold();
      if (!baked) await new Promise((done) => waiting.push(done));
      const w = 800,
        h = Math.round((w * HIGH) / WIDE),
        card = document.createElement("canvas"),
        g = card.getContext("2d"),
        p = scene.palette(THEMES[prefs.theme], isNight());
      card.width = w;
      card.height = h;
      scene.heaven(g, { W: w, H: h, p });
      for (const [i, cloud] of clouds.entries()) {
        const [top, bottom] = scene.CLOUDS[i].box;
        g.globalAlpha = daylight.now.clouds;
        g.drawImage(cloud, 0, 0, cloud.width / 2, cloud.height, 0, top * h, w, (bottom - top) * h);
      }
      g.globalAlpha = 1;
      const across = w / land.width; // it is as wide as the picture
      for (const part of [land, ...trees]) {
        const pw = part.width * across,
          ph = part.height * across;
        g.drawImage(part, part === trees[1] ? w - pw : 0, part === land ? h - ph : 0, pw, ph);
      }
      return card.toDataURL("image/jpeg", 0.86);
    },
    set calm(yes) {
      if (calm === yes) return;
      calm = yes;
      n.classList.toggle("calm", yes);
      run();
    },
    // New light, a new ink or another appearance.
    tint() {
      if (held) bake();
      if (!on) return;
      paint();
      if (!calm) run();
    },
    // Something changed place: the petals feel it go by.
    gust(way) {
      if (!on || calm || reduced()) return;
      wind.to(0.42 * way, "menu").then((ok) => ok && wind.to(0, "wash"));
    },
    // The film turns its daylight down in the same way.
    shade,
    get clash() {
      return clash;
    },
    // Tests look at one moment: seconds since the first tab opened.
    set clock(s) {
      clock = s;
    },
  };
})();
