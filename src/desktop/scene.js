/* The countryside behind the setup. It is painted once, with canvas strokes, from
   the current ink and appearance: no pictures, no video. Every layer has its own
   depth, so the camera in intro.js only has to move finished layers. */
const scene = (() => {
  const SUN = { x: 0.715, y: 0.6 }, // where the camera is heading
    LAND = 0.7, // the horizon
    OVER = 0.14; // painted past every edge, for the camera's travel
  const rgb = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
  const blend = (a, b, t) =>
    "#" +
    rgb(a)
      .map((v, i) =>
        Math.round(mix(v, rgb(b)[i], t))
          .toString(16)
          .padStart(2, "0"),
      )
      .join("");
  const fade = (c, a) =>
    c +
    Math.round(clamp(a) * 255)
      .toString(16)
      .padStart(2, "0");
  // The same countryside every time.
  const flowerCache = new Map();
  function dice(seed) {
    return () => {
      seed = (seed + 0x6d2b79f5) | 0;
      let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  }
  // The hour decides the colors, and the ink runs through all of them a little.
  function palette(ink, dark) {
    const t = ink[dark ? "dark" : "light"],
      f = daylight.now;
    return {
      ...f,
      light: f,
      dark: f.daylight < 0.5,
      paper: t.canvas,
      text: t.wordmark,
      sky: f.sky.map((c) => blend(c, t.wave, 0.05)),
      deep: blend(f.deep, t.wave, 0.08),
      haze: blend(f.haze, t.wave, 0.08),
    };
  }

  /* ---------- brushes ---------- */
  // A ridge from a few waves and finer and finer noise.
  function ridge(rand, rough, waves) {
    let pts = [0, 0];
    for (let d = 0, amp = 1; d < 8; d++, amp *= rough) {
      const next = [];
      for (let i = 0; i < pts.length - 1; i++) next.push(pts[i], (pts[i] + pts[i + 1]) / 2 + (rand() - 0.5) * amp);
      pts = [...next, pts.at(-1)];
    }
    return (x) => {
      const at = clamp(x) * (pts.length - 1),
        i = Math.min(pts.length - 2, at | 0);
      return mix(pts[i], pts[i + 1], at - i) + waves(x);
    };
  }
  // Ink that is strong along the crest and thins into mist at the foot.
  function wash(c, { W, H }, height, top, foot, color, mist, trees) {
    const from = -OVER * W,
      to = (1 + OVER) * W;
    c.beginPath();
    c.moveTo(from, foot);
    for (let x = from; x <= to; x += 2) {
      let y = height((x - from) / (to - from)) * H;
      if (trees) y -= trees(x);
      c.lineTo(x, y);
    }
    c.lineTo(to, foot);
    const g = c.createLinearGradient(0, top * H, 0, foot);
    g.addColorStop(0, color);
    g.addColorStop(0.45, fade(color, mix(1, 0.72, mist)));
    g.addColorStop(1, fade(color, 1 - mist));
    c.fillStyle = g;
    c.fill();
  }
  // Light and mist without an edge.
  function glow(c, x, y, rx, ry, color, a) {
    c.save();
    c.translate(x, y);
    c.scale(1, ry / rx);
    const g = c.createRadialGradient(0, 0, 0, 0, 0, rx);
    for (let i = 0; i <= 8; i++) g.addColorStop(i / 8, fade(color, a * Math.pow(1 - (i / 8) ** 2, 2)));
    c.fillStyle = g;
    c.fillRect(-rx, -rx, 2 * rx, 2 * rx);
    c.restore();
  }
  // A cedar wood seen from far away: narrow crowns of uneven height.
  function cedars(rand, size) {
    const crowns = Array.from({ length: 700 }, () => [0.35 + rand() * 0.65, 0.7 + rand() * 0.6]);
    return (x) => {
      const at = Math.abs(x / size + 60),
        [h, w] = crowns[(at | 0) % 700],
        d = Math.abs((at % 1) - 0.5) * 2;
      return size * 1.9 * h * Math.max(0, 1 - d * w);
    };
  }

  /* ---------- layers, far to near ---------- */
  const PICTURE = [1600, 1001],
    STOPS = [0, 0.34, 0.62, 0.86, 1],
    // The sun looks largest close to the horizon.
    orbSize = (orb) => (orb.moon ? 0.046 : mix(0.05, 0.082, clamp((orb.y - 0.2) / 0.35)));
  const starfield = (() => {
    const rand = dice(60);
    return Array.from({ length: 190 }, () => [rand(), 0.6 * rand() ** 1.5, 0.4 + 1.1 * rand() ** 4, 0.35 + 0.65 * rand(), rand() * 7]);
  })();
  function starlight(c, W, H) {
    // A faint river of light behind the stars.
    for (let i = 0; i < 9; i++) glow(c, W * (0.2 + i * 0.085), H * (0.36 - i * 0.045), W * 0.13, H * 0.075, "#8fa6dc", 0.085);
    c.fillStyle = "#f2f5ff";
    for (const [x, y, r, a] of starfield) {
      c.globalAlpha = a * clamp((0.6 - y) / 0.2);
      c.beginPath();
      c.arc(x * W, y * H, (r * H) / 900, 0, 7);
      c.fill();
    }
    c.globalAlpha = 1;
  }
  function heaven(c, { W, H, p }) {
    const w = W * OVER,
      h = H * OVER,
      { x, y, moon } = p.orb,
      sx = x * W,
      sy = y * H,
      low = Math.min(y, 0.72) * H,
      R = Math.max(W, H);
    let g = c.createLinearGradient(0, 0, 0, LAND * H);
    p.sky.forEach((s, i) => g.addColorStop(STOPS[i], s));
    c.fillStyle = g;
    c.fillRect(-w, -h, W + 2 * w, H + 2 * h);
    if (p.stars) {
      c.save();
      c.globalAlpha = p.stars;
      const field = document.createElement("canvas");
      field.width = W;
      field.height = Math.round(H * 0.6);
      starlight(field.getContext("2d"), W, H);
      c.drawImage(field, 0, 0);
      field.width = field.height = 0;
      c.restore();
    }
    glow(c, sx, low, 0.64 * R, 0.4 * R, p.glow, 0.75 * p.glowing);
    glow(c, sx, low, 0.28 * R, 0.2 * R, p.glow, 0.75 * p.glowing);
    const r = Math.min(H * orbSize(p.orb), W * 0.1);
    glow(c, sx, sy, r * 3, r * 3, p.sun, moon ? 0.35 : 0.7);
    g = c.createLinearGradient(0, sy - r, 0, sy + r);
    g.addColorStop(0, p.disc[0]);
    g.addColorStop(1, p.disc[1]);
    c.fillStyle = g;
    c.beginPath();
    c.arc(sx, sy, r, 0, 7);
    c.fill();
  }
  /* Three depths of cloud: thin ones high up, long flat ones, and banks over the
     hills. `lap` is how many seconds one needs to cross the picture. */
  const CLOUDS = [
    { box: [0.02, 0.32], scale: 0.5, seed: 3, lap: 340 },
    { box: [0.16, 0.56], scale: 0.5, seed: 14, lap: 230 },
    { box: [0.36, 0.7], scale: 0.75, seed: 27, lap: 480 },
  ];
  // With `round` what leaves on one side comes back on the other.
  function clouds(c, { W, H, p, rand }, tier, round) {
    const [lit, shade] = p.cloud,
      turns = round ? [-W, 0, W] : [0],
      streak = (x, y, long, thick, color, a) => {
        for (const dx of turns) {
          if (x + dx + long < 0 || x + dx - long > W) continue;
          const g = c.createLinearGradient(x + dx - long, 0, x + dx + long, 0);
          for (const [at, k] of [[0, 0], [0.25, 0.55], [0.5, 1], [0.75, 0.55], [1, 0]]) g.addColorStop(at, fade(color, a * k));
          c.fillStyle = g;
          c.beginPath();
          c.ellipse(x + dx, y, long, thick, 0, 0, 7);
          c.fill();
        }
      },
      puff = (x, y, rx, ry, color, a) => {
        for (const dx of turns) if (x + dx + rx > 0 && x + dx - rx < W) glow(c, x + dx, y, rx, ry, color, a);
      };
    if (tier < 2)
      for (let i = 0; i < 9; i++) {
        const x = ((i + rand()) / 9) * W,
          y = (tier ? mix(0.22, 0.5, rand()) : mix(0.06, 0.28, rand())) * H,
          long = mix(0.08, tier ? 0.2 : 0.26, rand()) * W,
          thick = mix(0.003, tier ? 0.011 : 0.006, rand()) * H;
        if (tier) puff(x, y, long * 0.8, thick * 5, lit, 0.2);
        for (let k = 0; k < 5; k++)
          streak(
            x + (rand() - 0.5) * long * 0.8,
            y + (k - 2) * thick * 1.2,
            long * mix(0.25, 0.75, rand()),
            thick,
            k > 2 ? blend(lit, shade, 0.6) : lit,
            tier ? 0.34 : 0.24,
          );
      }
    else
      for (let i = 0; i < 6; i++) {
        const x = ((i + 0.7 * rand()) / 6) * W,
          y = mix(0.53, 0.63, rand()) * H,
          w = mix(0.07, 0.14, rand()) * W,
          h = mix(0.03, 0.062, rand()) * H,
          heads = Array.from({ length: 20 }, () => {
            const u = rand() + rand() - 1,
              r = h * mix(0.45, 1, rand()) * Math.sqrt(1 - 0.85 * Math.abs(u));
            return [x + u * w, y - r * mix(0.3, 1.35, rand()) * (1 - Math.abs(u)), r];
          });
        // Shade below, light on the heads.
        puff(x, y + h * 0.2, w * 1.25, h * 0.7, shade, 0.5);
        for (const [hx, hy, r] of heads) puff(hx, hy + r * 0.3, r * 1.7, r * 1.1, shade, 0.3);
        for (const [hx, hy, r] of heads) puff(hx, hy - r * 0.15, r * 1.25, r * 0.85, lit, 0.42);
      }
  }
  function allClouds(c, s) {
    c.globalAlpha = s.p.clouds;
    for (const [i, { seed }] of CLOUDS.entries()) clouds(c, { ...s, rand: dice(seed) }, i);
  }
  // The light of the sun or moon on the water: a glow, and short strokes that
  // are wider as they come closer.
  function reflection(c, { W, H, p, rand }, low = 0.99) {
    const top = LAND * H,
      { x, y, moon } = p.orb,
      up = clamp((0.8 - y) / 0.08), // none before it has risen
      a = up * (moon ? 0.62 : mix(0.55, 1, clamp((y - 0.2) / 0.3)));
    if (!a) return;
    c.save();
    c.beginPath();
    c.rect(-W, top, 3 * W, H);
    c.clip();
    glow(c, x * W, top, W * 0.26, H * 0.42, p.water, 0.7 * a);
    for (let i = 0; i < 130; i++) {
      const d = Math.pow(rand(), 1.5),
        w = mix(5, 52, d) * (0.3 + rand()) * (W / 1300 + 0.3);
      c.fillStyle = fade(blend(p.sun, "#ffffff", 0.3), a * mix(0.85, 0.16, d));
      c.beginPath();
      c.ellipse(x * W + (rand() + rand() - 1) * mix(16, 150, d), mix(top + 2, H * low, d), w, mix(0.45, 1.5, d), 0, 0, 7);
      c.fill();
    }
    c.restore();
  }
  // On a rendered lake the light only needs a glow. Its sparkle moves (ambient).
  function sheen(c, { W, H, p }, water) {
    const top = LAND * H,
      { x, y, moon } = p.orb,
      up = clamp((0.8 - y) / 0.08);
    if (!up) return;
    c.save();
    c.beginPath();
    c.moveTo(0, top);
    for (let i = 0; i <= 40; i++) c.lineTo((i / 40) * W, water(i / 40) * H);
    c.lineTo(W, top);
    c.clip();
    // Both end before the shore does, and are faint where the water begins.
    const mid = 0.785 * H;
    glow(c, x * W, mid, W * 0.2, H * 0.135, p.water, 0.5 * up * (moon ? 0.6 : 1));
    glow(c, x * W, mid, W * 0.085, H * 0.13, p.water, 0.3 * up * (moon ? 0.7 : 1));
    c.restore();
  }
  // Mist that goes by. The strip holds the same mist twice, like the clouds do.
  function fog(c, W, H, p, much) {
    const rand = dice(91),
      color = blend(p.haze, p.sky[4], 0.4);
    for (let i = 0; i < 26; i++) {
      const x = rand() * W,
        ry = mix(0.14, 0.34, rand()) * H,
        y = mix(ry, H - ry, rand()),
        rx = mix(0.1, 0.26, rand()) * W,
        a = much * mix(0.1, 0.3, rand());
      for (const dx of [-W, 0, W, 2 * W]) if (x + dx + rx > 0 && x + dx - rx < 2 * W) glow(c, x + dx, y, rx, ry, color, a);
    }
  }
  /* What moves in front of the picture: light on the water, a few stars, birds
     and fireflies. Each only depends on the time in seconds. `at` is the place of
     the picture on the canvas, and `here` the one in the country (places.js). */
  const AMBIENT = (() => {
    const rand = dice(71);
    return {
      // Many short glints read as water. A few long ones read as strokes.
      glints: Array.from({ length: 150 }, () => {
        const d = rand() ** 1.5;
        return { d, x: (rand() + rand() - 1) * mix(0.018, 0.085, d), w: mix(0.0014, 0.0062, d) * mix(0.5, 1.4, rand()), t: rand() * 7, v: mix(0.8, 2.4, rand()) };
      }),
      // Ripples all over the water, much fainter than the sun's path.
      ripples: Array.from({ length: 90 }, () => ({ d: rand() ** 1.2, x: rand(), t: rand() * 7, v: mix(0.3, 0.9, rand()) })),
      // The light of a lantern breaks up on the waves below it.
      shimmer: Array.from({ length: 12 }, () => ({ d: rand(), x: rand() + rand() - 1, t: rand() * 7, v: mix(1, 2.6, rand()) })),
      twinkles: starfield.filter(([x, y, r]) => r > 0.5 && x > 0.27 && x < 0.56 && y < 0.36),
      flies: Array.from({ length: 34 }, () => ({ x: rand(), y: mix(0.6, 0.97, rand() ** 0.8), t: rand() * 7, v: mix(0.5, 1.2, rand()), r: mix(0.6, 1.25, rand()) })),
      flock: Array.from({ length: 5 }, (_, i) => [((i + 1) >> 1) * (i % 2 ? 1 : -1), rand(), rand() * 7]),
      EVERY: 44, // seconds from one flock to the next
      CROSS: 27,
    };
  })();
  let lamp;
  function ambient(c, at, dpr, clock, here) {
    const f = daylight.now,
      A = AMBIENT,
      s = at.w / PICTURE[0];
    c.setTransform(dpr, 0, 0, dpr, at.x * dpr, at.y * dpr);
    const { x, y, moon } = f.orb,
      up = clamp((0.8 - y) / 0.08);
    c.fillStyle = blend(f.water, "#ffffff", 0.3);
    const deep = (x, d) => mix(0.708, here.water(clamp(x)), d) * at.h;
    for (const g of up && here.water ? A.glints : []) {
      const gx = x + g.x + 0.003 * Math.sin(clock * 0.7 + g.t);
      c.globalAlpha = up * (moon ? 0.5 : 0.72) * Math.max(0, Math.sin(clock * g.v + g.t)) ** 2.4;
      c.beginPath();
      c.ellipse(gx * at.w, deep(gx, g.d), g.w * at.w, mix(0.45, 1.3, g.d) * s * 1.25, 0, 0, 7);
      c.fill();
    }
    for (const g of here.water ? A.ripples : []) {
      c.globalAlpha = 0.24 * Math.max(0, Math.sin(clock * g.v + g.t)) ** 3;
      c.beginPath();
      c.ellipse((g.x + 0.006 * Math.sin(clock * 0.3 + g.t)) * at.w, deep(g.x, g.d), mix(6, 30, g.d) * s, mix(0.35, 0.9, g.d) * s, 0, 0, 7);
      c.fill();
    }
    const burning = here.lamps ? clamp((0.75 - f.daylight) / 0.45) : 0;
    if (burning) {
      c.fillStyle = "#ffb765";
      here.lamps.forEach((lx, i) => {
        for (const g of A.shimmer) {
          c.globalAlpha = burning * mix(0.6, 0.2, g.d) * Math.max(0, Math.sin(clock * g.v + g.t + i * 2.4)) ** 2;
          c.beginPath();
          c.ellipse((lx + g.x * mix(0.0025, 0.009, g.d)) * at.w, mix(0.722, 0.8, g.d) * at.h, mix(1.6, 5.5, g.d) * s, mix(0.4, 0.9, g.d) * s, 0, 0, 7);
          c.fill();
        }
      });
    }
    if (f.stars) {
      c.fillStyle = "#fff";
      for (const [x, y, r, , t] of A.twinkles) {
        c.globalAlpha = f.stars * 0.9 * Math.max(0, Math.sin(clock * 1.1 + t * 9)) ** 3;
        c.beginPath();
        c.arc(x * at.w, y * at.h, r * 1.7 * s, 0, 7);
        c.fill();
      }
    }
    const beat = clock % A.EVERY,
      u = (beat - 3) / A.CROSS;
    if (f.birds && u > 0 && u < 1) {
      const trip = Math.floor(clock / A.EVERY),
        way = trip % 2 ? -1 : 1,
        height = 0.17 + 0.05 * (trip % 3);
      // Gulls are white with the sun on them. Any other bird is a shadow.
      c.strokeStyle = here.lamps ? blend("#ffffff", f.deep, 0.75 - 0.65 * f.daylight) : blend(f.deep, f.haze, 0.2);
      c.lineCap = "round";
      for (const [place, off, t] of A.flock.slice(0, 3 + (trip % 3))) {
        const far = mix(-0.1, 1.1, u) - Math.abs(place) * 0.022 - off * 0.008,
          x = (way > 0 ? far : 1 - far) * at.w,
          y = (height + place * 0.011 + off * 0.01 - 0.05 * Math.sin(u * 3) + 0.004 * Math.sin(clock * 0.9 + t)) * at.h,
          // A few beats of the wings, then a glide.
          beatIt = clamp(Math.sin(clock * 0.8 + t) * 3 + 1),
          wing = mix(0.22, Math.sin(clock * 9 + t), beatIt),
          r = (7.5 + 2.5 * off) * s;
        c.globalAlpha = f.birds * 0.78;
        c.lineWidth = 1.5 * s;
        c.beginPath();
        for (const side of [-1, 1]) {
          c.moveTo(x, y);
          c.quadraticCurveTo(x + side * r * 0.5, y - r * (0.35 + 0.35 * wing), x + side * r * (1.1 - 0.15 * Math.abs(wing)), y - r * 0.62 * wing);
        }
        c.stroke();
      }
    }
    const lit = here.lanterns ? clamp((0.7 - f.daylight) / 0.45) : 0;
    if (f.fireflies || lit)
      lamp ??= stamp(48, 1, (g) => {
        glow(g, 0, 0, 23, 23, "#ffc65c", 0.42);
        glow(g, 0, 0, 9, 9, "#ffe59a", 0.85);
        glow(g, 0, 0, 3.6, 3.6, "#fffbe0", 1);
      });
    // The paper of a lantern warms the mist in front of it, and flickers a little.
    for (const [i, [lx, ly, size]] of lit ? here.lanterns.entries() : []) {
      const r = size * 5.5 * at.h;
      c.globalAlpha = lit * (0.62 + 0.05 * Math.sin(clock * 1.7 + i * 2.1) + 0.03 * Math.sin(clock * 4.3 + i));
      c.drawImage(lamp, lx * at.w - r / 2, ly * at.h - r / 2, r, r);
    }
    if (f.fireflies) {
      for (const q of A.flies) {
        const lit = Math.max(0, Math.sin(clock * q.v + q.t) + 0.25) / 1.25,
          size = 27 * q.r * s * (0.8 + 0.2 * lit);
        c.globalAlpha = f.fireflies * lit ** 1.3;
        c.drawImage(
          lamp,
          (q.x + 0.022 * Math.sin(clock * 0.21 * q.v + q.t) + 0.007 * Math.sin(clock * 0.9 + 2 * q.t)) * at.w - size / 2,
          (q.y + 0.016 * Math.sin(clock * 0.33 * q.v + 3 * q.t) + 0.006 * Math.cos(clock * 1.1 + q.t)) * at.h - size / 2,
          size,
          size,
        );
      }
    }
    c.globalAlpha = 1;
  }
  function mountains(c, s) {
    const { W, H, p, rand } = s,
      foot = (LAND + 0.03) * H,
      far = blend(p.haze, p.deep, p.dark ? 0.42 : 0.36),
      px = 0.3 * W,
      py = 0.41 * H,
      wide = Math.max(0.33 * W, 0.42 * H);
    // The great mountain: long concave slopes and a small uneven crater.
    const slope = (d) => py + (foot - py) * Math.pow(clamp(d), 0.74);
    const side = (dir, i) => [px + dir * wide * (i / 90) + dir * wide * 0.042 * (1 - i / 90), slope(i / 90)];
    c.beginPath();
    for (let i = 90; i >= 0; i--) c.lineTo(...side(-1, i));
    c.lineTo(px - wide * 0.016, py + H * 0.006);
    c.lineTo(px + wide * 0.018, py + H * 0.003);
    for (let i = 0; i <= 90; i++) c.lineTo(...side(1, i));
    let g = c.createLinearGradient(0, py, 0, foot);
    g.addColorStop(0, far);
    g.addColorStop(0.55, fade(far, 0.7));
    g.addColorStop(1, fade(far, 0));
    c.fillStyle = g;
    c.fill();
    c.save();
    c.clip();
    // Snow runs down the gullies in thin strokes, warmer on the side of the sun.
    g = c.createLinearGradient(px - wide * 0.2, 0, px + wide * 0.24, 0);
    g.addColorStop(0, blend(p.sky[1], p.haze, p.dark ? 0.45 : 0.12));
    g.addColorStop(1, blend(p.sun, p.haze, 0.12));
    c.fillStyle = g;
    for (const [reach, a] of [
      [0.24, 0.62],
      [0.34, 0.3],
      [0.43, 0.2],
    ]) {
      c.globalAlpha = a;
      c.beginPath();
      c.moveTo(px, py - 0.05 * H);
      const teeth = 34;
      for (let i = 0; i <= teeth; i++) {
        const u = (i / teeth) * 2 - 1,
          long = reach * (i % 2 ? mix(0.34, 0.6, rand()) : mix(0.62, 1.12, rand())),
          x = px + u * wide * (0.07 + Math.pow(long, 1.3) * 1.12),
          y = py + (foot - py) * long;
        i ? c.quadraticCurveTo(x - (u * wide) / 60, y - (i % 2 ? 0.01 : 0.03) * H, x, y) : c.lineTo(x, y);
      }
      c.fill();
    }
    // The far side falls into shade.
    g = c.createLinearGradient(px - wide * 0.25, 0, px + wide * 0.08, 0);
    g.addColorStop(0, fade(far, 0.42));
    g.addColorStop(1, fade(far, 0));
    c.globalAlpha = 1;
    c.fillStyle = g;
    c.fillRect(px - wide, py, 2 * wide, foot - py);
    c.restore();
    const a = ridge(rand, 0.5, (x) => Math.sin(x * 7 + 1) * 0.12);
    wash(c, s, (x) => 0.63 + a(x) * 0.075, 0.56, foot, blend(p.haze, p.deep, 0.44), 0.9);
  }
  function hills(c, s) {
    const { H, p, rand } = s,
      foot = (LAND + 0.035) * H;
    const a = ridge(rand, 0.5, (x) => 0.5 * Math.cos(x * 6.3 - 0.4)),
      b = ridge(rand, 0.52, () => 0);
    // A valley, open towards the sun.
    const valley = (x, k) => k * Math.pow(Math.abs(x - 0.68) * 1.7, 1.7);
    wash(c, s, (x) => 0.668 + a(x) * 0.035 - valley(x, 0.06), 0.56, foot, blend(p.haze, p.deep, 0.6), 0.75);
    wash(
      c,
      s,
      (x) => 0.7 + b(x) * 0.05 - valley(x, 0.15),
      0.55,
      foot + 0.01 * H,
      blend(p.haze, p.deep, 0.78),
      0.6,
      cedars(rand, Math.max(3, H * 0.0062)),
    );
  }
  function house(c, x, y, w, p, lit) {
    const h = w * 0.3;
    c.fillStyle = blend(p.deep, p.bark, 0.4);
    c.fillRect(x - w * 0.38, y - h, w * 0.76, h);
    // A thatched roof with a raised ridge.
    c.beginPath();
    c.moveTo(x - w * 0.56, y - h * 0.8);
    c.quadraticCurveTo(x - w * 0.34, y - h * 1.35, x - w * 0.24, y - h * 2.35);
    c.lineTo(x - w * 0.27, y - h * 2.55);
    c.lineTo(x + w * 0.27, y - h * 2.55);
    c.lineTo(x + w * 0.24, y - h * 2.35);
    c.quadraticCurveTo(x + w * 0.34, y - h * 1.35, x + w * 0.56, y - h * 0.8);
    c.fill();
    // Lamps are lit in the evening and put out in the morning.
    c.fillStyle = blend(blend(p.deep, "#000000", 0.25), "#ffd48c", clamp((0.97 - p.daylight) / 0.15));
    for (const k of lit) c.fillRect(x + w * k, y - h * 0.66, w * 0.1, h * 0.44);
  }
  function torii(c, x, y, h) {
    const part = (...points) => {
      c.beginPath();
      for (const [a, b] of points) c.lineTo(x + a * h, y - b * h);
      c.fill();
    };
    for (const k of [-1, 1]) part([k * 0.4, 0], [k * 0.33, 0.9], [k * 0.27, 0.9], [k * 0.32, 0]);
    part([-0.43, 0.72], [0.43, 0.72], [0.43, 0.655], [-0.43, 0.655]);
    part([-0.03, 0.88], [0.03, 0.88], [0.03, 0.7], [-0.03, 0.7]);
    c.beginPath();
    c.moveTo(x - h * 0.62, y - h * 1.02);
    c.quadraticCurveTo(x, y - h * 0.9, x + h * 0.62, y - h * 1.02);
    c.lineTo(x + h * 0.56, y - h * 0.87);
    c.quadraticCurveTo(x, y - h * 0.8, x - h * 0.56, y - h * 0.87);
    c.fill();
  }
  async function fields(c, s) {
    const { W, H, p, rand, pause } = s,
      top = LAND * H,
      end = (1 + OVER) * H,
      tall = end - top,
      x0 = -OVER * W,
      x1 = (1 + OVER) * W,
      sx = SUN.x * W;
    // Everything but the village stays below the horizon.
    c.save();
    c.beginPath();
    c.rect(x0, top, x1 - x0, tall);
    c.clip();
    // Flooded paddies hold the sky upside down.
    let g = c.createLinearGradient(0, top, 0, end);
    g.addColorStop(0, blend(p.sky[4], p.water, 0.5));
    g.addColorStop(0.14, blend(p.sky[3], p.water, 0.3));
    g.addColorStop(0.42, blend(p.sky[2], p.deep, p.dark ? 0.28 : 0.1));
    g.addColorStop(1, blend(p.sky[1], p.deep, p.dark ? 0.5 : 0.42));
    c.fillStyle = g;
    c.fillRect(x0, top, x1 - x0, tall);
    // The hills, upside down in the water.
    g = c.createLinearGradient(0, top, 0, top + 0.13 * H);
    g.addColorStop(0, fade(blend(p.haze, p.deep, 0.7), 0.5));
    g.addColorStop(1, fade(blend(p.haze, p.deep, 0.7), 0));
    c.fillStyle = g;
    c.beginPath();
    c.moveTo(x0, top);
    for (let x = x0; x <= x1; x += 8)
      c.lineTo(x, top + (0.01 + 0.16 * Math.pow(Math.abs(x / W - 0.68) * 1.55, 1.5) + rand() * 0.004) * H);
    c.lineTo(x1, top);
    c.fill();
    // A picture is kept without it: the sun moves on.
    if (!p.still) reflection(c, s);
    // Banks between the paddies follow the land. They thicken as they come closer.
    const rows = [0.03, 0.075, 0.145, 0.25, 0.41, 0.66, 1],
      line = (i, x) =>
        top +
        rows[i] * tall +
        (Math.sin(x * 4.2 + i * 2.1) * 0.3 + Math.sin(x * 9.7 + i * 4.4) * 0.09) * rows[i] * 0.16 * H,
      shade = (d) => blend(p.haze, p.deep, mix(0.55, 0.93, Math.sqrt(d)));
    for (let i = 0; i < rows.length - 1; i++) {
      await pause();
      const d = rows[i],
        t = mix(1, 8.5, d);
      // Some paddies are already green, or lie in the shade.
      const cuts = [-0.3];
      while (cuts.at(-1) < 1.3) cuts.push(cuts.at(-1) + mix(0.1, 0.24, rand()) * (0.55 + d));
      const lean = (u, y) => sx + (u * W - sx) * mix(1, 1.42, (y - line(i, 0.5)) / (line(i + 1, 0.5) - line(i, 0.5)));
      for (let q = 0; q < cuts.length - 1; q++) {
        const [a, b] = [cuts[q], cuts[q + 1]],
          sun = Math.abs((a + b) / 2 - SUN.x) < 0.16,
          ya = line(i, 0.5),
          yb = line(i + 1, 0.5);
        if (!sun && rand() < 0.62) {
          c.fillStyle = fade(p.deep, mix(0.06, 0.26, rand()));
          c.beginPath();
          c.moveTo(lean(a, ya), line(i, a));
          c.lineTo(lean(b, ya), line(i, b));
          c.lineTo(lean(b, yb), line(i + 1, b));
          c.lineTo(lean(a, yb), line(i + 1, a));
          c.fill();
        }
        // Young rice in rows.
        const sparse = sun ? 0.35 : 1;
        c.strokeStyle = fade(shade(d + 0.15), mix(0.34, 0.72, d) * sparse);
        c.lineWidth = mix(0.55, 1.4, d);
        c.beginPath();
        for (let r = 1; r < 7; r++) {
          const y = mix(ya, yb, r / 7 + 0.02),
            h = mix(1.6, 12, mix(d, rows[i + 1], r / 7)),
            step = h * 1.25 + 2.4;
          for (let x = lean(a, y) + step; x < lean(b, y) - step * 0.5; x += step) {
            const xx = x + (rand() - 0.5) * step * 0.4,
              yy = y + line(i, x / W) - ya + (rand() - 0.5) * h * 0.2;
            for (const k of [-0.4, 0.06, 0.42]) {
              c.moveTo(xx, yy);
              c.quadraticCurveTo(xx + k * h * 0.3, yy - h * 0.6, xx + k * h, yy - h * (0.8 + rand() * 0.3));
            }
          }
        }
        c.stroke();
        if (Math.abs(a - SUN.x) < 0.02) continue;
        c.fillStyle = fade(shade(d), 0.9);
        c.beginPath();
        c.moveTo(lean(a, ya) - t * 0.4, line(i, a));
        c.lineTo(lean(a, ya) + t * 0.4, line(i, a));
        c.quadraticCurveTo(lean(a + 0.012, (ya + yb) / 2), (ya + yb) / 2, lean(a, yb) + t, line(i + 1, a) + t * 0.6);
        c.lineTo(lean(a, yb) - t, line(i + 1, a) + t * 0.6);
        c.quadraticCurveTo(lean(a + 0.008, (ya + yb) / 2), (ya + yb) / 2, lean(a, ya) - t * 0.4, line(i, a));
        c.fill();
      }
      c.fillStyle = shade(d);
      c.beginPath();
      for (let k = 0; k <= 160; k++) {
        const x = mix(x0, x1, k / 160);
        c.lineTo(x, line(i, x / W) - rand() * t * 0.55);
      }
      for (let k = 160; k >= 0; k--) {
        const x = mix(x0, x1, k / 160);
        c.lineTo(x, line(i, x / W) + t * mix(0.5, 0.9, rand()));
      }
      c.fill();
    }
    c.restore();
    await pause();
    // The village, and the trees around it.
    const u = Math.max(W * 0.034, H * 0.042),
      y = top + H * 0.014;
    const wood = (x, size, n) => {
      for (let i = 0; i < n; i++) {
        const cx = W * x + (rand() - 0.5) * size * n * 0.5,
          h = size * mix(0.75, 1.5, rand()),
          pine = rand() < 0.5;
        c.fillStyle = blend(p.haze, p.deep, mix(0.74, 0.92, rand()));
        c.beginPath();
        if (pine) {
          // Tiers of drooping branches.
          c.moveTo(cx, y - h * 1.6);
          for (const dir of [1, -1])
            for (let j = 1; j <= 14; j++) {
              const t = (dir > 0 ? j : 15 - j) / 14;
              c.lineTo(cx + dir * h * 0.3 * Math.pow(t, 0.85) * (j % 2 ? 1 : 0.62), y - h * 1.6 * (1 - t));
            }
        } else
          for (let j = 0; j < 26; j++) {
            const r = h * mix(0.07, 0.19, rand()),
              bx = cx + (rand() + rand() - 1) * h * 0.5,
              by = y - h * mix(0.08, 0.8, rand());
            c.moveTo(bx + r, by);
            c.arc(bx, by, r, 0, 7);
          }
        c.fill();
      }
    };
    wood(0.3, u * 0.85, 6);
    wood(0.1, u * 0.95, 9);
    wood(0.95, u * 0.95, 7);
    await pause();
    house(c, W * 0.352, y + 1, u * 1.2, p, [-0.2, 0.08]);
    house(c, W * 0.4, y + 2, u * 0.88, p, [-0.05]);
    wood(0.435, u * 0.7, 3);
    house(c, W * 0.885, y + 2, u * 1.3, p, [-0.22, -0.04, 0.16]);
    // A gate standing in the water, with its reflection.
    const gx = W * 0.638,
      gy = top + 0.085 * H,
      gh = Math.max(0.092 * H, 26);
    c.fillStyle = p.dark ? blend("#8d2f2d", p.deep, 0.3) : blend("#bb3f2d", p.deep, 0.2);
    torii(c, gx, gy, gh);
    c.save();
    c.translate(0, 2 * gy);
    c.scale(1, -1);
    c.globalAlpha = 0.3;
    torii(c, gx, gy, gh);
    c.restore();
    // Mist lying over the far fields.
    const mist = blend(p.haze, p.sun, 0.5);
    glow(c, W * 0.2, top + 0.012 * H, W * 0.5, H * 0.032, mist, 0.75);
    glow(c, W * 0.8, top + 0.004 * H, W * 0.5, H * 0.022, mist, 0.7);
  }

  /* ---------- cherry trees ---------- */
  function petal(c, r) {
    c.beginPath();
    c.moveTo(0, 0);
    c.bezierCurveTo(-r * 0.72, -r * 0.3, -r * 0.55, -r * 1.02, -r * 0.13, -r);
    c.lineTo(0, -r * 0.83);
    c.lineTo(r * 0.13, -r);
    c.bezierCurveTo(r * 0.55, -r * 1.02, r * 0.72, -r * 0.3, 0, 0);
  }
  function stamp(size, dpr, draw) {
    const n = document.createElement("canvas");
    n.width = n.height = Math.ceil(size * dpr);
    const c = n.getContext("2d");
    c.scale(dpr, dpr);
    c.translate(size / 2, size / 2);
    draw(c);
    return n;
  }
  function flowers(p, dpr) {
    // Bloom colors are independent of the ink, so cache per mode and DPR.
    const key = `${p.dark}:${dpr.toFixed(2)}`;
    if (flowerCache.has(key)) return flowerCache.get(key);
    // Three tones of open flowers.
    const made = [1, 2, 3].map((k) =>
      stamp(26, dpr, (c) => {
        for (let i = 0; i < 5; i++) {
          c.save();
          c.rotate((i * Math.PI * 2) / 5);
          petal(c, 12);
          const g = c.createRadialGradient(0, 0, 0, 0, 0, 12);
          g.addColorStop(0, p.bloom[k - 1]);
          g.addColorStop(0.5, p.bloom[k]);
          g.addColorStop(1, p.bloom[k + 1]);
          c.fillStyle = g;
          c.fill();
          c.restore();
        }
        c.fillStyle = blend(p.bloom[0], "#8a2f4a", 0.4);
        for (let i = 0; i < 6; i++) {
          c.beginPath();
          c.arc(Math.cos(i * 1.05) * 3, Math.sin(i * 1.05) * 3, 0.75, 0, 7);
          c.fill();
        }
      }),
    );
    if (flowerCache.size > 4) flowerCache.clear();
    flowerCache.set(key, made);
    return made;
  }
  async function tree(c, s, trunk) {
    const { p, rand, dpr, k, pause } = s,
      tips = [];
    c.strokeStyle = p.bark;
    c.lineCap = "round";
    // Each limb bends a little, tapers, and splits.
    const limb = (x, y, a, long, w, deep) => {
      const n = 7;
      for (let i = 0; i < n; i++) {
        a += (rand() - 0.5) * 0.34;
        const nx = x + Math.cos(a) * (long / n),
          ny = y + Math.sin(a) * (long / n);
        c.lineWidth = Math.max(0.7, w * mix(1, deep ? 0.35 : 0.62, i / n));
        c.beginPath();
        c.moveTo(x, y);
        c.lineTo(nx, ny);
        c.stroke();
        x = nx;
        y = ny;
        if ((deep < 3 && i > 1) || i > n - 3) tips.push([x, y]);
        if (deep && i > 1 && i % 2) {
          const side = rand() < 0.5 ? -1 : 1;
          limb(
            x,
            y,
            a + side * mix(0.45, 0.95, rand()),
            long * mix(0.42, 0.62, rand()),
            w * mix(0.62, 0.36, i / n),
            deep - 1,
          );
        }
      }
    };
    for (const t of trunk) limb(...t);
    await pause();
    const kinds = flowers(p, dpr);
    // Clouds of color first: shade below, light above. Then the open flowers.
    const some = async (draw) => {
      for (let i = 0; i < tips.length; i++) {
        if (i % 40 === 39) await pause();
        c.save();
        draw(...tips[i]);
        c.restore();
      }
      await pause();
    };
    await some((x, y) => glow(c, x, y + 3 * k, 34 * k, 30 * k, p.bloom[1], 0.3));
    for (const [tone, count, spread, size, a] of [
      [0, 5, 17, 6, 0.42],
      [1, 8, 17, 5, 0.5],
      [2, 9, 16, 4.2, 0.62],
      [3, 8, 14, 3.2, 0.75],
    ])
      await some((x, y) => {
        c.fillStyle = fade(p.bloom[tone], a);
        c.beginPath();
        for (let i = 0; i < count; i++) {
          const t = rand() * 6.3,
            far = Math.sqrt(rand()) * spread * k,
            r = size * k * (0.35 + rand() * 0.75),
            cx = x + Math.cos(t) * far * 1.15,
            cy = y + Math.sin(t) * far + (4 - tone * 2.6) * k;
          c.moveTo(cx + r, cy);
          c.ellipse(cx, cy, r, r * mix(0.6, 1, rand()), t, 0, 7);
        }
        c.fill();
      });
    for (let i = 0; i < 4; i++)
      await some((x, y) => {
        const size = mix(6, 15, rand()) * k,
          t = rand() * 6.3,
          far = Math.sqrt(rand()) * 19 * k;
        c.translate(x + Math.cos(t) * far * 1.15, y + Math.sin(t) * far);
        c.rotate(rand() * 7);
        c.scale(1, mix(0.45, 1, rand()));
        c.globalAlpha = mix(0.7, 1, rand());
        c.drawImage(kinds[(rand() * 3) | 0], -size / 2, -size / 2, size, size);
      });
  }
  function grove(c, s) {
    const { W, H, k } = s,
      x = -0.05 * W;
    return tree(c, s, [
      [x, 1.02 * H, -1.42, 0.6 * H, 34 * k, 0],
      [x + 0.05 * W, 0.45 * H, -1.0, 0.36 * H, 18 * k, 2],
      [x + 0.05 * W, 0.44 * H, -0.72, 0.22 * W, 15 * k, 3],
      [x + 0.03 * W, 0.62 * H, -0.5, 0.14 * W, 9 * k, 2],
      [x - 0.02 * W, 0.2 * H, -0.3, 0.26 * W, 12 * k, 3],
    ]);
  }
  function branch(c, s) {
    const { W, H, k } = s;
    return tree(c, s, [
      [1.1 * W, -0.04 * H, 2.62, 0.3 * W, 12 * k, 3],
      [1.1 * W, 0.1 * H, 2.7, 0.19 * W, 8 * k, 2],
    ]);
  }
  async function bank(c, s) {
    const { W, H, p, rand, k, pause } = s,
      a = ridge(rand, 0.5, (x) => Math.cos(x * 5.2) * 0.25);
    const y = (x) =>
      (0.925 - a(clamp(x / W / (1 + 2 * OVER) + 0.11)) * 0.05 - Math.pow(Math.abs(x / W - 0.56), 2) * 0.16) * H;
    const color = blend(p.deep, p.bark, 0.35),
      lit = blend(color, p.haze, p.dark ? 0.16 : 0.3);
    const g = c.createLinearGradient(0, 0.9 * H, 0, 1.06 * H);
    g.addColorStop(0, lit);
    g.addColorStop(1, color);
    c.fillStyle = g;
    c.beginPath();
    c.moveTo(-OVER * W, 1.2 * H);
    for (let x = -OVER * W; x <= (1 + OVER) * W; x += 6) c.lineTo(x, y(x));
    c.lineTo((1 + OVER) * W, 1.2 * H);
    c.fill();
    // Grass bending in the wind.
    c.strokeStyle = lit;
    c.lineCap = "round";
    for (let i = 0; i < W * 0.75; i++) {
      if (i % 200 === 199) await pause();
      const x = mix(-OVER, 1 + OVER, rand()) * W,
        h = mix(6, 30, rand() * rand()) * k,
        lean = mix(0.1, 0.75, rand()) * h;
      c.lineWidth = mix(0.7, 1.7, rand()) * k;
      c.beginPath();
      c.moveTo(x, y(x) + 3);
      c.quadraticCurveTo(x + lean * 0.2, y(x) - h * 0.7, x + lean, y(x) - h);
      c.stroke();
    }
    // Fallen petals.
    for (let i = 0; i < W * 0.24; i++) {
      const x = mix(-OVER, 1 + OVER, rand() < 0.7 ? rand() * rand() * 0.6 : rand()) * W;
      c.fillStyle = fade(p.bloom[1 + ((rand() * 3) | 0)], 0.8);
      c.beginPath();
      c.ellipse(x, mix(y(x) + 4, 1.02 * H, rand()), 2.6 * k, 1.2 * k, rand() * 3, 0, 7);
      c.fill();
    }
  }
  // Each layer: how far away it is once the camera has arrived (farther moves
  // less), its seed, the part of the window it covers, and how the wind moves it.
  const E = 1 + OVER,
    LAYERS = [
      [heaven, 60, 3, [-OVER, -OVER, E, LAND + 0.05]],
      [allClouds, 40, 3, [-OVER, 0, E, LAND]],
      [mountains, 24, 11, [-OVER, 0.36, E, LAND + 0.04]],
      [hills, 11, 4, [-OVER, 0.42, E, LAND + 0.05]],
      [fields, 6, 8, [-OVER, LAND - 0.12, E, E]],
      [bank, 3.2, 21, [-OVER, 0.76, E, E]],
      [grove, 2.6, 5, [-OVER, -OVER, 0.6, E], [-0.1, 0.8], [0.22, 5200]],
      [branch, 2.1, 9, [0.56, -OVER, E, 0.66], [1.12, 0], [0.4, 4300]],
    ];
  // Painted into the page a little per frame, so nothing else has to wait for it.
  async function paint(n, W, H, ink, dark, pause) {
    const p = palette(ink, dark),
      dpr = Math.min(devicePixelRatio || 1, 2, Math.sqrt(3.2e6 / (W * H)));
    n.p = p;
    n.layers = [];
    for (const [draw, depth, seed, [x, y, r, b], pivot = [SUN.x, SUN.y], sway] of LAYERS) {
      const node = document.createElement("canvas"),
        c = node.getContext("2d");
      node.width = Math.ceil((r - x) * W * dpr);
      node.height = Math.ceil((b - y) * H * dpr);
      Object.assign(node.style, {
        left: x * 100 + "%",
        top: y * 100 + "%",
        width: (r - x) * 100 + "%",
        height: (b - y) * 100 + "%",
        transformOrigin: `${(100 * (pivot[0] - x)) / (r - x)}% ${(100 * (pivot[1] - y)) / (b - y)}%`,
      });
      c.setTransform(dpr, 0, 0, dpr, -x * W * dpr, -y * H * dpr);
      n.append(node);
      n.layers.push({ n: node, depth, pivot, sway, drifts: draw === allClouds });
      await draw(c, { W, H, p, dpr, pause, rand: dice(seed), k: clamp(Math.min(W / 1200, H / 780), 0.42, 1.5) });
      await pause();
    }
    return n;
  }
  function clearCache() {
    for (const list of flowerCache.values())
      for (const c of list) c.width = c.height = 0;
    flowerCache.clear();
  }
  return {
    SUN, OVER, PICTURE, STOPS, CLOUDS, LAYERS, palette, blend, fade, petal, stamp, paint, dice, clearCache,
    clouds, reflection, heaven, starlight, orbSize, ambient, sheen, fog, glow,
  };
})();
