/* The country behind a new tab (places.js). The land and what stands close by
   are pictures, one of the land for each light of the day, mixed for the minute
   it is. Everything else is drawn here and never stops: clouds in three depths,
   mist, branches that lean in the wind, petals, leaves, snow or fireflies, birds,
   and light on the water. One clock at 30 frames a second moves all of it. The
   type in front never moves, and the picture never changes its size: a new tab
   fades in at the scale it stays at. */
const sky = (() => {
  const n = $("scenery"),
    view = el(
      `<div class="sky-view"><canvas class="sky-stars"></canvas><i class="sky-orb"></i><i class="sky-glow"></i>${scene.CLOUDS.map(
        () => '<canvas class="sky-cloud"></canvas>',
      ).join("")}<canvas class="sky-land"></canvas><canvas class="sky-fog"></canvas><canvas class="sky-tree"></canvas><canvas class="sky-tree"></canvas></div>`,
    ),
    mine = el('<canvas class="sky-own"></canvas>'),
    dim = el('<i class="sky-dim"></i>'),
    air = el('<canvas id="air"></canvas>'),
    was = el('<canvas class="sky-was"></canvas>'), // the last place, while it goes
    c = air.getContext("2d"),
    [stars, orb, glow] = view.children,
    clouds = [...view.querySelectorAll(".sky-cloud")],
    land = view.querySelector(".sky-land"),
    fog = view.querySelector(".sky-fog"),
    trees = [...view.querySelectorAll(".sky-tree")],
    [WIDE, HIGH] = scene.PICTURE,
    SIDES = ["left", "right"],
    VEIL = "#0b1a3e",
    FRAME_MS = 32, // about 30 a second is enough for a breeze and keeps a laptop cool
    WATCH_MS = 20000;
  n.append(view, mine, dim, air, was, el('<i class="sky-veil"></i>'));

  let place = "sakura",
    photo = null, // a picture of one's own
    flakes,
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
    lean = [0, 0].map(() => S(0, () => tilt(), "ratio")),
    wind = S(0, () => {}, "ratio"); // a gust, in windows per second
  // Set on the element itself and without a transition: one that starts over on
  // every step of the pointer is what used to zoom the picture out twice.
  function tilt() {
    n.style.transform = `translate3d(${(-9 * lean[0].value).toFixed(2)}px,${(-6 * lean[1].value).toFixed(2)}px,0)`;
  }
  const PLACE = () => PLACES[place],
    lightNow = () => (daylight.now?.scene === place ? daylight.now : null);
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
    if (name.endsWith("/small")) return receiveSmall(name, data);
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
    const need = new Set([...(f.blend ? f.lands : f.lands.slice(0, 1)), ...SIDES].map((name) => `${place}/${name}`));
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
  // How many of its pixels a picture needs, if it is `full` wide in all.
  const fineFor = (full) => clamp((box.w * size[2]) / full, 0.4, 1);
  // Mix the land, light what stands close by and lay the sun on the water. Once,
  // and again when the light has moved on far enough to be seen.
  function bake() {
    const f = lightNow();
    if (!held || !f) return;
    if (place === "custom") return hang(f);
    const p = scene.palette(THEMES[prefs.theme], isNight()),
      here = PLACE(),
      fine = fineFor(WIDE),
      key = [place, fine.toFixed(2), f.lands, f.blend.toFixed(2), f.shade, f.shading.toFixed(2), f.orb.x.toFixed(2), f.orb.y.toFixed(2), f.cloud, prefs.theme].join();
    if (key !== baked) {
      if (!gather(f)) return;
      baked = key;
      const at = { W: WIDE, H: HIGH, p, rand: scene.dice(8) },
        [one, two] = f.lands.map((name) => pictures.get(`${place}/${name}`)),
        size1 = one.width / WIDE;
      lay(land, one.width, one.height, fineFor(one.width), (g) => {
        // Added up, two halves of the same mist are the same mist.
        g.globalCompositeOperation = "lighter";
        g.globalAlpha = 1 - f.blend;
        g.drawImage(one, 0, 0);
        if (f.blend) {
          g.globalAlpha = f.blend;
          g.drawImage(two, 0, 0);
        }
        g.globalAlpha = 1;
        if (!here.water) return;
        g.globalCompositeOperation = "source-atop";
        g.scale(size1, size1);
        g.translate(0, one.height / size1 - HIGH);
        scene.sheen(g, at, here.water);
      });
      trees.forEach((tree, i) => {
        const img = pictures.get(`${place}/${SIDES[i]}`),
          full = (img.height * WIDE) / HIGH; // they are cut at one side only
        put(tree, { width: (img.width / full) * 100 + "%", transformOrigin: here.near[i][0] });
        lay(tree, img.width, img.height, fineFor(full), (g) => {
          g.drawImage(img, 0, 0);
          g.globalCompositeOperation = "source-atop";
          g.globalAlpha = Math.min(1, f.shading * (here.dark || 1));
          g.fillStyle = here.dark ? f.deep : f.shade;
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
      {
        const [top, bottom] = here.fog.box;
        put(fog, { top: top * 100 + "%", height: (bottom - top) * 100 + "%" });
        // It has no edges anywhere, so a quarter of the pixels is plenty.
        lay(fog, 2 * WIDE, (bottom - top) * HIGH, 0.25, (g) => scene.fog(g, WIDE, (bottom - top) * HIGH, p, here.fog.much));
      }
      // The host has them. A decoded copy is worth 4 MB each, and minutes pass
      // before they are needed again.
      pictures.clear();
      if (!f.stars) drop(stars);
      else lay(stars, WIDE, Math.round(HIGH * 0.6), fine, (g) => scene.starlight(g, WIDE, HIGH));
    }
    ready(f);
  }
  function ready(f) {
    n.dataset.phase = f.phase;
    n.dataset.place = place;
    view.classList.add("baked");
    for (const done of waiting.splice(0)) done();
    // Behind Settings no clock runs, and the new place still needs its first frame.
    if (on && calm && place !== "custom") {
      if (!flakes) scatter();
      press();
      draw(0);
    }
    uncover();
  }
  // A picture of one's own fills the window and holds still.
  async function hang(f) {
    const key = "custom " + state.backdrop;
    if (key !== baked) {
      const found = await own.get();
      if (!held || place !== "custom") return;
      if (!found) return move(); // it cannot be read, so placeNow has another answer
      const { img, ...rest } = found,
        s = Math.min(1, Math.max((screen.width * size[2]) / img.width, (screen.height * size[2]) / img.height));
      photo = rest;
      baked = key;
      lay(mine, img.width, img.height, s, (g) => {
        g.imageSmoothingQuality = "high";
        g.drawImage(img, 0, 0);
      });
      own.forget();
      if (on) paint();
    }
    ready(f);
  }

  /* ---------- from one place to another ---------- */
  // What is seen now, in small, lies on top until the new place is there.
  let going;
  function cover() {
    going?.cancel();
    const [W, H] = size,
      k = Math.min(1, 1200 / W);
    if (!was.width || going) {
      was.width = Math.round(W * k);
      was.height = Math.round(H * k);
      const g = was.getContext("2d");
      if (place === "custom") own.cover(g, mine, 0, 0, was.width, was.height);
      else picture(g, box.x * k, box.y * k, box.w * k, box.h * k);
    }
    going = null;
  }
  function uncover() {
    if (!was.width || going) return;
    if (reduced()) return drop(was);
    const fade = (going = was.animate({ opacity: [1, 0] }, { duration: 620, easing: floeCurve.CSS }));
    fade.onfinish = () => {
      drop(was);
      going = null;
    };
  }
  let hung = "";
  function move() {
    const next = placeNow(),
      key = next + (next === "custom" ? state.backdrop : "");
    if (key === hung) return;
    hung = key;
    if (on && baked) cover();
    place = next;
    baked = "";
    photo = flakes = sprites = bloom = null;
    pictures.clear();
    if (place === "custom") stop();
    c.setTransform(1, 0, 0, 1, 0, 0);
    c.clearRect(0, 0, air.width, air.height);
    drop(mine);
    if (!held) return;
    daylight.ask();
    bake();
  }
  // The parts that are only styles follow every minute.
  function paint() {
    const f = lightNow();
    if (!f) return;
    const p = scene.palette(THEMES[prefs.theme], isNight());
    if (place === "custom") return photo && contrast(f, p);
    const r = scene.orbSize(f.orb) * 2;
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
  const shadeOf = (f) => (isNight() && f ? 0.34 * (place === "custom" ? (photo?.light ?? 0) : f.daylight) : 0);
  function contrast(f, p) {
    const night = isNight(),
      veil = shadeOf(f),
      inks = ["light", "dark"].map((k) => THEMES[prefs.theme][k].ink),
      behind = luminance(scene.blend(photo?.color ?? scene.blend(p.sky[1], p.sky[2], 0.82), VEIL, veil)),
      [mine, other] = (night ? inks.reverse() : inks).map((ink) => ratio(luminance(ink), behind)),
      flip = mine < 3 && other > mine;
    put(dim, { backgroundColor: VEIL, opacity: veil });
    disagree(on && flip);
  }
  function disagree(yes) {
    if (clash === yes) return;
    clash = yes;
    if (state) updateChoices();
  }

  /* ---------- what comes down ---------- */
  // Every kind has three tones, each sharp, a little soft and out of focus.
  const LEAF = (g) => {
    g.beginPath();
    g.moveTo(0, -20);
    g.bezierCurveTo(4.6, -9, 4, 6, 0, 20);
    g.bezierCurveTo(-3.4, 7, -4.2, -8, 0, -20);
  };
  function press() {
    const f = lightNow(),
      kind = PLACE().drift?.[0];
    if (!f || !kind || bloom === kind + f.bloom + f.haze) return;
    bloom = kind + f.bloom + f.haze;
    const dpr = size[2],
      dim = (hex) => scene.blend(hex, f.deep, 0.62 * (1 - f.daylight)),
      leaves = ["#5f8a35", "#86a544", "#b9b45a", "#d9c878", "#e8dc9a"].map(dim),
      tones = kind === "leaf" ? leaves : f.bloom,
      body = (g, k) => {
        const shine = g.createLinearGradient(0, kind === "leaf" ? 20 : 0, 0, -20);
        if (kind === "leaf") LEAF(g);
        else {
          g.translate(0, 10);
          scene.petal(g, 20);
        }
        shine.addColorStop(0, tones[k - 1]);
        shine.addColorStop(0.4, tones[k]);
        shine.addColorStop(1, tones[k + 1]);
        g.fillStyle = shine;
        g.fill();
      };
    // Soft layered stamps avoid slow/inconsistent canvas ctx.filter blur on WKWebView.
    const SOFT = [
      [[1, 1]],
      [[1.22, 0.24], [1.04, 0.46]],
      [[1.42, 0.16], [1.22, 0.24], [1.02, 0.34]],
    ];
    sprites = [1, 2, 3].flatMap((k) =>
      SOFT.map((passes, soft) =>
        scene.stamp(60, dpr * 1.25, (g) => {
          // A snowflake is a speck of light at this distance, never a star.
          if (kind === "snow") {
            const white = scene.blend("#ffffff", f.haze, (k - 1) * 0.12 + 0.3 * (1 - f.daylight));
            return scene.glow(g, 0, 0, 28, 28, white, [1, 0.8, 0.5][soft]);
          }
          for (const [sc, a] of passes) {
            g.save();
            g.globalAlpha = a;
            g.scale(sc, sc);
            body(g, k);
            g.restore();
          }
        }),
      ),
    );
  }
  function scatter() {
    const rand = scene.dice(44),
      [kind, count] = PLACE().drift || ["", 0],
      close = kind === "snow" ? 9 : 5;
    flakes = Array.from({ length: count }, (_, i) => {
      const z = i < close ? mix(0.44, 0.68, rand()) : mix(0.85, kind === "snow" ? 4.2 : 2.7, rand());
      return { x: rand() * 1.2 - 0.1, y: rand() * 1.2 - 0.1, z, kind: (rand() * 3) | 0, a: rand() * 7, b: rand() * 7, spin: mix(0.4, 1.2, rand()) * (rand() < 0.5 ? -1 : 1) };
    }).sort((a, b) => a.kind - b.kind);
  }
  function blow(dt) {
    const [W, H, dpr] = size,
      breeze = 1 + 0.35 * Math.sin(clock * 0.55) + 0.2 * Math.sin(clock * 1.5 + 1),
      gust = wind.value,
      kind = PLACE().drift?.[0],
      snow = kind === "snow",
      // How fast it is carried and how fast it falls.
      [carry, fall] = { petal: [0.03, 0.028], leaf: [0.016, 0.036], snow: [0.014, 0.062] }[kind] || [0, 0],
      many = daylight.now.petals * flakes.length;
    flakes.forEach((q, i) => {
      const near = 1 / q.z,
        there = clamp(many - i); // the last one fades as they get fewer
      q.a += dt * q.spin * (1 + Math.abs(gust) * 5);
      q.b += dt * (0.9 + Math.abs(q.spin)) * (1 + Math.abs(gust) * 3);
      q.x += dt * near * (carry * breeze + 0.01 * Math.sin(q.b * 0.8) + gust);
      q.y += dt * near * (fall + (snow ? 0.004 : 0.011) * Math.cos(q.b) - 0.1 * Math.abs(gust) * Math.sin(q.b));
      if (q.x > 1.12) q.x -= 1.24;
      else if (q.x < -0.12) q.x += 1.24;
      if (q.y > 1.12) q.y -= 1.24;
      if (!there) return;
      const X = (q.x * W - 14 * near * lean[0].value) * dpr,
        Y = (q.y * H - 9 * near * lean[1].value) * dpr,
        soft = q.z < 0.8 ? 2 : q.z > 2 ? 1 : 0,
        tall = clamp(H / 780, 0.7, 1.4);
      if (snow) {
        const r = clamp(4.6 * near, 1.3, 9) * tall;
        c.globalAlpha = there * (soft === 2 ? 0.55 : mix(0.95, 0.5, clamp(q.z / 4.2)));
        c.setTransform(dpr, 0, 0, dpr, X, Y);
        c.drawImage(sprites[q.kind * 3 + soft], -r, -r, 2 * r, 2 * r);
        return;
      }
      const r = clamp((kind === "leaf" ? 12 : 14) * near, 4.5, 34) * tall,
        flip = Math.cos(q.b),
        w = r * mix(0.32, 1, Math.abs(flip)) * (flip < 0 ? -1 : 1),
        t = q.a + 0.6 * Math.sin(q.b * 0.5),
        cos = Math.cos(t) * dpr,
        sin = Math.sin(t) * dpr;
      c.globalAlpha = there * (q.z < 0.8 ? 0.84 : mix(0.95, 0.62, clamp(q.z / 3)));
      c.setTransform(cos, sin, -sin, cos, X, Y);
      c.drawImage(sprites[q.kind * 3 + soft], -w * 1.5, -r * 1.5, 3 * w, 3 * r);
    });
  }
  function draw(dt) {
    const [W, H, dpr] = size;
    if (!W || !H || !lightNow() || place === "custom" || !flakes) return;
    c.setTransform(1, 0, 0, 1, 0, 0);
    c.globalAlpha = 1;
    c.clearRect(0, 0, air.width, air.height);
    ambient(c, box, dpr, clock, PLACE());
    if (sprites) blow(dt);
    // The big layers only move. Nothing in them is drawn again.
    clouds.forEach((cloud, i) => {
      const { lap } = scene.CLOUDS[i];
      cloud.style.transform = `translate3d(${(-50 * ((clock / lap + i * 0.37) % 1)).toFixed(4)}%,0,0)`;
    });
    fog.style.transform = `translate3d(${(-50 * ((clock / PLACE().fog.lap) % 1)).toFixed(4)}%,0,0)`;
    trees.forEach((tree, i) => {
      const [, deg, s] = PLACE().near[i],
        turn = Math.sin((clock * 2 * Math.PI) / s) + 0.35 * Math.sin((clock * 2 * Math.PI) / (s * 0.37)) + 3 * wind.value;
      tree.style.transform = `rotate(${(deg * turn).toFixed(4)}deg)`;
    });
    glow.style.opacity = (0.82 + 0.18 * Math.sin(clock * 0.42)).toFixed(3);
  }
  const { ambient } = scene;

  /* ---------- the clock ---------- */
  const awake = () => on && !calm && !document.hidden && place !== "custom";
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
    if (!awake() || !lightNow()) return stop();
    if (!flakes) scatter();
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
  // Everything but what flies, painted into one canvas.
  function picture(g, x, y, w, h) {
    g.save();
    g.translate(x, y);
    scene.heaven(g, { W: w, H: h, p: scene.palette(THEMES[prefs.theme], isNight()) });
    for (const [i, cloud] of clouds.entries()) {
      const { box: [top, bottom], lap } = scene.CLOUDS[i],
        half = cloud.width / 2;
      if (!half) continue;
      g.globalAlpha = daylight.now.clouds;
      g.drawImage(cloud, half * ((clock / lap + i * 0.37) % 1), 0, half, cloud.height, 0, top * h, w, (bottom - top) * h);
    }
    g.globalAlpha = 1;
    if (land.width) {
      const ph = (land.height * w) / land.width;
      g.drawImage(land, 0, h - ph, w, ph);
    }
    for (const tree of trees)
      if (tree.width) {
        const pw = (tree.width * h) / tree.height;
        g.drawImage(tree, tree === trees[1] ? w - pw : 0, 0, pw, h);
      }
    g.restore();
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
    move();
    daylight.ask();
    bake();
  }
  return {
    // Paint the first frame without advancing the wind or starting a clock.
    prepare() {
      move();
      if (!flakes) scatter();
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
      going?.cancel();
      going = null;
      drop(was);
      disagree(false);
    },
    // Nobody can see it any more. Nothing of it stays in memory.
    clear() {
      if (on) return;
      held = false;
      baked = "";
      pictures.clear();
      waiting = [];
      photo = null;
      own.forget();
      view.classList.remove("baked");
      delete n.dataset.phase;
      for (const canvas of [stars, land, fog, mine, ...trees, ...clouds]) drop(canvas);
    },
    // The same evening in small, for the windows drawn in the setup.
    async postcard() {
      hold();
      if (!baked) await new Promise((done) => waiting.push(done));
      const w = 800,
        h = Math.round((w * HIGH) / WIDE),
        card = document.createElement("canvas");
      card.width = w;
      card.height = h;
      picture(card.getContext("2d"), 0, 0, w, h);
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
      if (held) {
        move();
        bake();
      }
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
    shade: (node) => put(node, { backgroundColor: VEIL, opacity: isNight() ? 0.34 * daylight.now.daylight : 0 }),
    get clash() {
      return clash;
    },
    // Tests look at one moment: seconds since the first tab opened.
    set clock(s) {
      clock = s;
    },
  };
})();
