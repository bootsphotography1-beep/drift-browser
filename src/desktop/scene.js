/* The brushes of the country behind a new tab and the setup: its colors for the
   hour, the sky, clouds, mist, and what glitters, flies and glows in front of the
   pictures. sky.js puts them together and moves them. */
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
  // The same clouds and petals every time.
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
    g = c.createRadialGradient(sx, sy, 0, sx, sy, r * HALO);
    for (const [at, color] of disc(p)) g.addColorStop(at, color);
    c.fillStyle = g;
    c.fillRect(sx - r * HALO, sy - r * HALO, 2 * r * HALO, 2 * r * HALO);
  }
  /* The sun or the moon with the light around it, out to HALO times its size. A
     sun is too bright to have a face or a hard edge. The moon has both, softly. */
  const HALO = 5,
    disc = ({ disc: [high, low], sun, orb: { moon } }) =>
      (moon
        ? [[0, high], [0.7, blend(high, low, 0.35)], [0.97, blend(high, low, 0.8)], [1.02, fade(sun, 0.3)], [1.5, fade(sun, 0.15)], [2.6, fade(sun, 0.045)], [HALO, fade(sun, 0)]]
        : [[0, blend(high, "#ffffff", 0.7)], [0.72, blend(high, "#ffffff", 0.4)], [0.92, blend(high, low, 0.25)], [1.05, fade(sun, 0.62)], [1.45, fade(sun, 0.36)], [2.4, fade(sun, 0.13)], [3.6, fade(sun, 0.035)], [HALO, fade(sun, 0)]]
      ).map(([at, color]) => [at / HALO, color]);
  /* Three depths of cloud: thin ones high up, broken fields, and banks over the
     hills. `lap` is how many seconds one needs to cross the picture. `cells` is
     how many heaps fit across it and down its strip, `cover` how much of the sky
     stays open, and `soft` how gently a heap ends. */
  const CLOUDS = [
    { box: [0.02, 0.32], scale: 0.5, seed: 3, lap: 340, cells: [4, 7], cover: 0.5, soft: 0.42, much: 0.62 },
    { box: [0.16, 0.56], scale: 0.5, seed: 14, lap: 230, cells: [6, 6], cover: 0.56, soft: 0.3, much: 0.8 },
    { box: [0.36, 0.7], scale: 0.75, seed: 5, lap: 480, cells: [7, 6], cover: 0.5, soft: 0.2, much: 0.95 },
  ];
  // Noise that is the same at both ends, so a strip can start again unseen.
  function noise(seed) {
    const rand = dice(seed),
      grid = Float32Array.from({ length: 4096 }, rand),
      at = (x, y, wide) => grid[((((x % wide) + wide) % wide) + y * 167 + wide * 7) & 4095],
      ease = (t) => t * t * (3 - 2 * t);
    return (x, y, wide) => {
      const i = Math.floor(x),
        j = Math.floor(y),
        u = ease(x - i),
        v = ease(y - j);
      return mix(mix(at(i, j, wide), at(i + 1, j, wide), u), mix(at(i, j + 1, wide), at(i + 1, j + 1, wide), u), v);
    };
  }
  /* How thick each cloud is, and how much light from above reaches it. Worked out
     once: the hour only gives it other colors. */
  const banks = [];
  function bank(tier) {
    if (banks[tier]) return banks[tier];
    const { box: [top, bottom], seed, cells: [cx, cy], cover, soft, much } = CLOUDS[tier],
      w = 640,
      h = Math.round((w * (bottom - top) * PICTURE[1]) / PICTURE[0]),
      n = noise(seed),
      thick = new Float32Array(w * h),
      body = new Uint8ClampedArray(w * h),
      lit = new Uint8ClampedArray(w * h);
    for (let y = 0, i = 0; y < h; y++) {
      const v = y / h,
        // Nothing reaches the edge of the strip. Banks are flat below.
        room = Math.min(1, v / 0.3) * Math.min(1, (1 - v) / (tier === 2 ? 0.16 : 0.3));
      for (let x = 0; x < w; x++, i++) {
        const u = x / w;
        let sum = 0,
          size = 0.5,
          bend = 0;
        for (let o = 0, f = 1; o < 5; o++, f *= 2, size /= 2) {
          // Each finer layer is pushed aside a little by the one before it.
          const k = n(u * cx * f + bend, v * cy * f + o * 5.3, cx * f);
          sum += k * size;
          bend += (k - 0.5) * 0.5;
        }
        thick[i] = clamp((sum - mix(0.86, cover, room)) / soft);
      }
    }
    for (let y = 0, i = 0; y < h; y++)
      for (let x = 0; x < w; x++, i++) {
        const d = thick[i];
        // What lies above a spot stands between it and the sky.
        let over = 0;
        for (let k = 1; k <= 5; k++) if (y >= k * 2) over += thick[i - k * 2 * w];
        body[i] = 255 * much * d * (2 - d) * (0.55 + 0.45 * d);
        lit[i] = 255 * clamp(1.08 - over * 0.24);
      }
    return (banks[tier] = { w, h, body, lit });
  }
  // One lap of a strip, in the light of the hour. A low sun lights them from below.
  function clouds(tier, p) {
    const { w, h, body, lit } = bank(tier),
      [high, low] = p.cloud.map(rgb),
      under = p.orb.moon ? 0 : clamp((p.orb.y - 0.42) / 0.14) * 0.75,
      n = document.createElement("canvas"),
      c = n.getContext("2d");
    n.width = w;
    n.height = h;
    const img = c.createImageData(w, h);
    for (let i = 0, k = 0; i < body.length; i++, k += 4) {
      const t = lit[i] / 255,
        l = mix(t, 1 - 0.8 * t, under);
      for (let j = 0; j < 3; j++) img.data[k + j] = mix(low[j], high[j], l);
      img.data[k + 3] = body[i];
    }
    c.putImageData(img, 0, 0);
    return n;
  }
  /* Light that comes down past the clouds and the trees, in beams from the sun.
     Small, because nothing in it is sharp. */
  function rays(p) {
    const w = 400,
      h = 250,
      { x, y, moon } = p.orb,
      n = document.createElement("canvas"),
      c = n.getContext("2d"),
      waves = noise(52),
      grit = dice(9),
      color = rgb(blend(p.glow, "#ffffff", 0.35)),
      much = 255 * (moon ? 0.16 : 0.34) * mix(0.55, 1, p.glowing),
      img = ((n.width = w), (n.height = h), c.createImageData(w, h));
    for (let j = 0, k = 0; j < h; j++)
      for (let i = 0; i < w; i++, k += 4) {
        const dx = (i / w - x) * 1.6,
          dy = j / h - y,
          far = Math.hypot(dx, dy),
          turn = (Math.atan2(dy, dx) / (2 * Math.PI) + 1) * 26,
          beam = 0.62 * waves(turn, 3.5, 26) + 0.38 * waves(turn * 2, 9.5, 52),
          // Strongest a little way out, and gone before the far edge.
          reach = clamp(far / 0.16) * clamp(1.15 - far) ** 1.6;
        img.data[k] = color[0];
        img.data[k + 1] = color[1];
        img.data[k + 2] = color[2];
        img.data[k + 3] = much * reach * clamp((beam - 0.42) / 0.4) + grit() - 0.5;
      }
    c.putImageData(img, 0, 0);
    return n;
  }
  // The texture of film, as fine as a pixel, which also hides the steps in a sky.
  let grainy;
  function grain() {
    if (grainy) return grainy;
    const n = document.createElement("canvas"),
      // Read back at once. From the graphics card that waits for all it has to do.
      c = n.getContext("2d", { willReadFrequently: true }),
      rand = dice(17),
      img = ((n.width = n.height = 192), c.createImageData(192, 192));
    for (let k = 0; k < img.data.length; k += 4) {
      const v = rand() + rand() - 1;
      img.data[k] = img.data[k + 1] = img.data[k + 2] = v > 0 ? 255 : 0;
      img.data[k + 3] = 13 * Math.abs(v);
    }
    c.putImageData(img, 0, 0);
    return (grainy = `url(${n.toDataURL()})`);
  }
  /* The path the sun lays on the water: a few hundred flat strokes, close
     together far out and wide apart near the shore. Its sparkle moves (ambient). */
  function sheen(c, { W, H, p }, water) {
    const top = 0.708 * H,
      { x, y, moon } = p.orb,
      up = clamp((0.8 - y) / 0.08),
      rand = dice(33);
    if (!up) return;
    c.save();
    c.beginPath();
    c.moveTo(0, top);
    for (let i = 0; i <= 40; i++) c.lineTo((i / 40) * W, water(i / 40) * H);
    c.lineTo(W, top);
    c.clip();
    const long = water(x) * H - top;
    glow(c, x * W, top + long * 0.3, W * 0.15, long * 0.75, p.water, 0.2 * up * (moon ? 0.7 : 1));
    c.fillStyle = blend(p.water, "#ffffff", 0.2);
    for (let i = 0; i < 520; i++) {
      const d = rand() ** 1.35,
        off = rand() + rand() + rand() - 1.5,
        wide = mix(0.02, 0.075, d) * W;
      c.globalAlpha = up * (moon ? 0.17 : 0.24) * (1 - Math.abs(off) / 1.5) * mix(1, 0.45, d) * mix(0.3, 1, rand());
      c.beginPath();
      c.ellipse(x * W + off * wide, top + d * long, mix(5, 21, d) * mix(0.4, 1.5, rand()), mix(0.5, 1.7, d), 0, 0, 7);
      c.fill();
    }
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
      ripples: Array.from({ length: 130 }, () => ({ d: rand() ** 1.2, x: rand(), t: rand() * 7, v: mix(0.3, 0.9, rand()) })),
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
  /* `hand` is where the pointer is in the picture and how much of it is felt, from
     0 to 1. The water catches more light around it. */
  function ambient(c, at, dpr, clock, here, hand) {
    const f = daylight.now,
      A = AMBIENT,
      s = at.w / PICTURE[0];
    c.setTransform(dpr, 0, 0, dpr, at.x * dpr, at.y * dpr);
    const { x, y, moon } = f.orb,
      up = clamp((0.8 - y) / 0.08);
    c.fillStyle = blend(f.water, "#ffffff", 0.3);
    const deep = (x, d) => mix(0.708, here.water(clamp(x)), d) * at.h,
      near = (x, y) => (hand.felt ? hand.felt * Math.exp(-(((x - hand.x) * 1.6) ** 2 + ((y / at.h - hand.y) * 2.4) ** 2) / 0.022) : 0);
    for (const g of up && here.water ? A.glints : []) {
      const gx = x + g.x + 0.003 * Math.sin(clock * 0.7 + g.t),
        gy = deep(gx, g.d);
      c.globalAlpha = Math.min(1, up * (moon ? 0.5 : 0.72) * (1 + 0.5 * near(gx, gy)) * Math.max(0, Math.sin(clock * g.v + g.t)) ** 2.4);
      c.beginPath();
      c.ellipse(gx * at.w, gy, g.w * at.w, mix(0.45, 1.3, g.d) * s * 1.25, 0, 0, 7);
      c.fill();
    }
    for (const g of here.water ? A.ripples : []) {
      const gy = deep(g.x, g.d),
        k = near(g.x, gy);
      c.globalAlpha = (0.24 + 0.4 * k) * Math.max(0, Math.sin(clock * g.v + g.t) + 0.6 * k) ** 3 / (1 + 0.6 * k) ** 3;
      c.beginPath();
      c.ellipse((g.x + 0.006 * Math.sin(clock * 0.3 + g.t)) * at.w, gy, mix(6, 30, g.d) * s, mix(0.35, 0.9, g.d) * s, 0, 0, 7);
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
  /* ---------- petals ---------- */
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
  return { SUN, PICTURE, STOPS, CLOUDS, palette, blend, fade, petal, stamp, dice, clouds, rays, grain, disc, HALO, heaven, starlight, orbSize, ambient, sheen, fog, glow };
})();
