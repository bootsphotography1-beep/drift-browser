/* The opening film: "welcome to floe" on plain paper, which turns into 流氷, and
   one camera move through the brushstroke of 氷 into the country behind a new
   tab.

   Everything hangs on live springs, so it can be skipped or replayed at any
   moment. The kanji is cut out of a few sheets of paper, one behind the other.
   The country behind them is the real one (sky.js), in the place that is chosen.
   It never has a picture of its own here. */
const film = (() => {
  const GATE = [351, 262], // the upright stroke of 氷, in the logo's units
    BOX = [46, 184, 412, 182],
    SHEETS = 9,
    THICK = 0.034, // between two sheets, where 1 is the way to the first
    TRAVEL = 1.5,
    // Ink is never quite opaque. Graphics drivers prepare opaque gradients separately,
    // which would cost a few frames in the middle of the film.
    WET = 0.996,
    SMALL = 0.62; // floe, next to the kanji
  const n = el('<div id="film" aria-hidden="true" hidden><canvas class="air"></canvas></div>'),
    air = n.firstChild,
    c = air.getContext("2d"),
    title = el('<p id="title" class="disp" aria-hidden="true" hidden>welcome to</p>'),
    skip = el('<button id="skip" class="txt" hidden>Skip intro</button>'),
    word = new Path2D(P.word),
    kanji = new Path2D(P.kanji);
  air.width = air.height = 0; // measured when the film starts, and given back when it ends
  $("panes").prepend(n);
  $("panes").append(title, skip);

  const draw = batch(frame),
    ratio = (x) => S(x, draw, "ratio"),
    words = ratio(0), // "welcome to floe" being written
    turn = ratio(0), // floe fades, and 流氷 comes in where it was
    light = ratio(0), // the ink thins and lets the country through
    dive = ratio(1), // the camera, from the paper to its last position
    cover = ratio(0); // the paper itself
  let take = 0, // changes whenever a run is skipped or replaced
    playing = false,
    kept = false, // skipped before the words were exchanged, so they never are
    closed = false, // the paper stays shut while the country is already at rest
    done,
    colors = null,
    size = [0, 0, 1],
    trial = 0; // draws the dive once, unseen, so its first real frame is not the slow one

  const nextFrame = () => new Promise((done) => requestAnimationFrame(done));
  // Paper near the viewer, the light of the hour on the sheets behind it.
  function tint() {
    if (n.hidden) return;
    const { canvas: paper, wordmark: text } = THEMES[prefs.theme][isNight() ? "dark" : "light"],
      p = daylight.now && scene.palette(THEMES[prefs.theme], isNight()),
      warm = p ? scene.blend(p.sky[3], p.glow, 0.5) : paper;
    colors = {
      paper,
      text,
      sun: p?.sun ?? paper,
      sheets: Array.from({ length: SHEETS }, (_, i) => scene.blend(paper, warm, i ? 0.2 + (0.7 * i) / SHEETS : 0)),
    };
    draw();
  }

  /* ---------- one frame ---------- */
  // The kanji's box: as large as the window comfortably holds.
  const plate = (W, H) => Math.min(W * 0.62, H * 0.98, 760),
    ease = (v) => v * v * (3 - 2 * v);
  function frame() {
    if (n.hidden || !state || !colors) return;
    const [W, H, dpr] = size,
      d = trial || (closed ? 0 : dive.value),
      lit = trial || light.value,
      w = plate(W, H),
      unit = w / BOX[2],
      home = [W / 2 + (GATE[0] - BOX[0] - BOX[2] / 2) * unit, H / 2 + (GATE[1] - BOX[1] - BOX[3] / 2) * unit],
      // The point the camera flies to starts on the brushstroke and ends on the sun.
      vx = mix(home[0], scene.SUN.x * W, d),
      vy = mix(home[1], scene.SUN.y * H, d),
      // One word is gone before the other can be read.
      out = kept ? 0 : ease(clamp(turn.value / 0.52)),
      into = kept ? 0 : ease(clamp((turn.value - 0.48) / 0.52));

    // The two words above the wordmark. The brush reaches them a little earlier.
    if (!title.hidden) {
      const t = clamp(words.value * 1.25);
      put(title, {
        opacity: (1 - out) * cover.value,
        transform: `translate(-50%,${(H / 2 - w * 0.2 * SMALL - 46).toFixed(2)}px)`,
        maskImage: t < 1 ? "linear-gradient(90deg,#000 42%,transparent 58%)" : "",
        maskPosition: t < 1 ? `${((1 - t) * 100).toFixed(2)}% 0` : "",
      });
    }

    // Once the paper is gone its canvas is only a weight.
    if (!playing && !trial && cover.value <= 0.002) {
      air.width = air.height = 0;
      return;
    }
    c.setTransform(1, 0, 0, 1, 0, 0);
    c.clearRect(0, 0, air.width, air.height);
    const cam = d * TRAVEL,
      solid = trial ? 1 : cover.value;
    if (solid <= 0.002 || cam >= 1 + THICK * SHEETS) return;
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
    // floe is written by the brush. The kanji is larger and still coming closer.
    if (trial || (!lit && words.value)) {
      const write = (path, s, dy, alpha, rule) => {
        if (alpha <= 0.002) return;
        c.globalAlpha = solid * alpha;
        c.setTransform(dpr * s, 0, 0, dpr * s, dpr * (W / 2 - (BOX[0] + BOX[2] / 2) * s), dpr * (H / 2 - (BOX[1] + BOX[3] / 2) * s + dy));
        c.fillStyle = stroke(trial || words.value);
        c.fill(path, rule);
      };
      write(word, unit * SMALL, 16, trial ? 1 : 1 - out, "evenodd");
      write(kanji, unit * mix(0.97, 1, into), 0, trial ? 1 : into, "nonzero");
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

  // Ink with one wet edge, drawn from the left up to t.
  function stroke(t) {
    const g = c.createLinearGradient(BOX[0], 0, BOX[0] + BOX[2], 0),
      wet = 0.3,
      ink = colors.text,
      at = mix(-wet, 1, t);
    for (let o = 0; o <= 20; o++) {
      const soft = ease(clamp((o / 20 - at) / wet));
      g.addColorStop(o / 20, scene.fade(ink, WET * (1 - soft)));
    }
    return g;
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
    n.hidden = false;
    if (!air.width) measure();
    document.body.classList.add("filming");
    tint();
  }
  // Without motion, or when setup is entered halfway: the country, already there.
  function still() {
    take++;
    playing = closed = false;
    open();
    title.hidden = skip.hidden = true;
    for (const [s, v] of [[words, 0], [turn, 0], [light, 1], [dive, 1], [cover, 0]]) s.set(v);
  }
  // Resolves when the country is in view: at the end, or as soon as it is skipped.
  function play() {
    done?.();
    const mine = ++take;
    return new Promise((ready) => {
      done = ready;
      run(() => mine !== take)
        .then((complete) => {
          if (!complete) return;
          playing = false;
          ready();
        })
        // Nobody misses the setup because a film would not play.
        .catch(() => (still(), ready()));
    });
  }
  async function run(gone) {
    playing = true;
    kept = false;
    for (const s of [words, turn, light, dive]) s.set(0);
    cover.set(1);
    closed = false;
    open();
    typefaces();
    skip.hidden = false;
    skip.animate({ opacity: [0, 1] }, { duration: 640, easing: floeCurve.CSS });
    title.hidden = false;
    // The country gets ready behind the empty page, and the light of its hour
    // colors the paper. Nobody waits long for either.
    let ready = false;
    const land = sky.ready().then(() => ((ready = true), tint()));
    for (let left = 60; !ready && left > 0 && !gone(); left--) await rest(30);
    for (const d of [0.02, 0.3, 0.6]) {
      if (gone() || !colors) break;
      trial = d;
      frame();
      trial = 0;
      await nextFrame();
      if (!gone()) frame();
    }
    await rest(260);
    await typefaces();
    // Without its pictures the setup is still worth having.
    await Promise.race([land, rest(4000)]);
    if (gone()) return;
    await words.to(1, "write");
    await rest(700);
    if (gone()) return;
    await turn.to(1, "write");
    await rest(260);
    if (gone()) return;
    light.to(1, "write");
    await rest(440);
    if (gone()) return;
    dive.to(1, "dive").then((ok) => ok && cover.set(0));
    while (dive.value < 0.86 && !gone()) await nextFrame();
    if (gone()) return;
    title.hidden = true;
    dismissSkip();
    await rest(1000);
    return !gone();
  }
  function dismissSkip() {
    if (skip.hidden || skip.inert) return;
    skip.inert = true;
    // It may still be on its way in.
    skip.animate({ opacity: [getComputedStyle(skip).opacity, 0] }, reduced() ? FADE : { duration: 360, easing: floeCurve.CSS }).onfinish = () => {
      skip.hidden = true;
      skip.inert = false;
    };
  }
  // Skipping dissolves the paper, or lets a camera already on its way arrive.
  function cut() {
    if (!playing) return;
    const mine = ++take;
    playing = false;
    kept = turn.value < 0.5;
    dismissSkip();
    if (light.value) {
      title.hidden = true;
      light.to(1, "step");
      dive.to(1, "wash").then((ok) => ok && cover.set(0));
    } else {
      closed = true;
      dive.set(1);
      cover.to(0, "wash").then((ok) => ok && (title.hidden = true));
    }
    leavePaper(done, mine);
  }
  // The setup starts on an empty stage, not over the last word of the film.
  async function leavePaper(done, mine) {
    for (const from = performance.now(); cover.value > 0.06 && take === mine && performance.now() - from < 1600; ) await nextFrame();
    done();
  }
  // The setup is over. The country stays where it is, behind the new tab.
  function close() {
    if (n.hidden) return;
    take++;
    playing = false;
    for (const [s, v] of [[cover, 0], [dive, 1], [light, 1], [words, 0], [turn, 0]]) s.set(v);
    colors = null;
    done?.();
    n.hidden = title.hidden = skip.hidden = true;
    air.width = air.height = 0;
    document.body.classList.remove("filming");
  }
  addEventListener("resize", () => air.width && !n.hidden && measure());
  skip.onclick = cut;
  return {
    play,
    still,
    cut,
    close,
    tint,
    get playing() {
      return playing;
    },
    get on() {
      return !n.hidden;
    },
    // How much of the paper, and the word on it, is still in the way.
    get paper() {
      return n.hidden ? 0 : cover.value;
    },
    // Nothing behind the paper can be seen, so nothing there has to move.
    get shut() {
      return !n.hidden && cover.value === 1 && !light.value;
    },
  };
})();
