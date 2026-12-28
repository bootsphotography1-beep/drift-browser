/* The places a new tab can look out on. Each one has its own pictures and light
   (tools/skies, src/daylight.rs), and here is what lives in it:
   `near` is how the two layers in front hang and how far and how slowly the wind
   leans them, `water` how far down the picture the water reaches at an x, `drift`
   what comes down in front, and `fog` the band where mist goes by. */
const PLACES = {
  sakura: {
    name: "Sakura",
    icon: "blossom",
    near: [["-16.7% 80%", 0.24, 10.4], ["127% 0", 0.45, 8.6]],
    water: () => 0.93,
    drift: ["petal", 38],
    fog: { box: [0.6, 0.8], lap: 420, much: 0.4 },
  },
  bamboo: {
    name: "Bamboo Mist",
    icon: "leaf",
    near: [["40% 112%", 0.2, 11.6], ["60% 112%", 0.24, 9.4]],
    drift: ["leaf", 20],
    // Where the lanterns hang, and how tall their paper is.
    lanterns: [[0.4813, 0.7273, 0.01], [0.5872, 0.7418, 0.012], [0.4625, 0.7652, 0.019], [0.6775, 0.8058, 0.03]],
    // What stands this close to the path takes the dark of the grove, and more of it.
    dark: 1.45,
    fog: { box: [0.4, 1], lap: 190, much: 0.6 },
  },
  alpine: {
    name: "Alpine Snow",
    icon: "snow",
    near: [["40% 108%", 0.1, 9.8], ["60% 108%", 0.12, 8.2]],
    water: (x) => 0.78 + 0.16 * Math.min(1, Math.max(0, x) / 0.4),
    drift: ["snow", 170],
    fog: { box: [0.5, 0.76], lap: 380, much: 0.5 },
  },
  coast: {
    name: "Coastal Tide",
    icon: "wave",
    near: [["-20% 12%", 0.26, 9.6], ["70% 106%", 0.9, 6.2]],
    water: (x) => 0.92 - 0.1 * Math.min(1, Math.max(0, x - 0.3) / 0.6),
    // Where the lanterns on the mole stand, from left to right.
    lamps: [0.264, 0.3, 0.337, 0.373, 0.409, 0.446, 0.482, 0.518],
    fog: { box: [0.56, 0.78], lap: 460, much: 0.35 },
  },
  custom: { name: "Your picture", icon: "none" },
};
// The setup takes place under the cherry trees, whatever was chosen before.
function placeNow() {
  if (!state || state.setup) return "sakura";
  const chosen = prefs.scene || "sakura";
  return chosen === "custom" && (!state.backdrop || own.broken === state.backdrop) ? "sakura" : chosen;
}

/* ---------- the mark in front of "New tab" ---------- */
// A cherry blossom, one path for each petal. The setup fills it in as well.
const BLOSSOM = `<svg class="blossom" viewBox="-13 -12.6 26 26" aria-hidden="true">${[0, 72, 144, 216, 288]
  .map((a) => `<path transform="rotate(${a})" d="M0-1.6C-3.4-3.4-6.6-8.6-2.5-12.2L0-10L2.5-12.2C6.6-8.6 3.4-3.4 0-1.6Z"/>`)
  .join("")}</svg>`;
const TAB_ICONS = {
  blossom: ["Blossom", BLOSSOM],
  // Bamboo as a brush paints it: slender leaves that hang from one knot.
  leaf: [
    "Leaf",
    `<svg class="leaf" viewBox="-13 -13 26 26" aria-hidden="true">${[[50, 0.94], [8, 1.08], [-37, 0.9]]
      .map(([a, k]) => `<path transform="translate(1.5 -8.6) rotate(${a}) scale(${k})" d="M0 0C-3.9 3.6-3.6 12.4 0 19.4C2.9 12.4 3.3 4 0 0Z"/>`)
      .join("")}<path d="M1 -8.2L4.6 -12.8L6 -11.8L2.4 -7.4Z"/></svg>`,
  ],
  snow: [
    "Snow",
    `<svg class="snow" viewBox="-13 -13 26 26" aria-hidden="true"><path d="${[0, 60, 120, 180, 240, 300]
      .map((a) => {
        const at = (r, x) => {
          const t = (a * Math.PI) / 180;
          return `${(r * Math.sin(t) + x * Math.cos(t)).toFixed(2)} ${(x * Math.sin(t) - r * Math.cos(t)).toFixed(2)}`;
        };
        return `M0 0L${at(11.4, 0)}M${at(9.8, -3.2)}L${at(6.6, 0)}L${at(9.8, 3.2)}`;
      })
      .join("")}"/></svg>`,
  ],
  // A wave about to break.
  wave: [
    "Wave",
    '<svg class="wave" viewBox="-13 -13 26 26" aria-hidden="true"><path d="M-12.4 9.4C-10.6-3-3.4-9.6 4.6-9.2C9.4-9 12.2-5.6 11.6-2.2C9.8-4.6 6.6-5 4.8-3C2.2-.2 4.6 5.4 12.4 5.8V9.4Z"/></svg>',
  ],
  dot: ["Dot", '<svg class="dot" viewBox="-13 -13 26 26" aria-hidden="true"><circle r="4.6"/></svg>'],
  none: ["None", ""],
};
const iconNow = () => {
  const chosen = prefs.tab_icon || "auto";
  return chosen === "auto" ? PLACES[placeNow()].icon : chosen;
};

/* ---------- a picture of one's own ---------- */
// It is kept beside the preferences and read again when somebody can see it.
const own = (() => {
  const LONGEST = 2560;
  let kept, broken;
  window.receiveBackdrop = async (data) => {
    const mine = kept;
    if (!mine) return;
    const img = new Image();
    try {
      if (!data) throw 0;
      img.src = data;
      await img.decode();
      mine.done(look(img));
    } catch {
      broken = mine.stamp;
      mine.done(null);
    }
  };
  // The picture, and how light it is where the words stand.
  function look(img) {
    const small = document.createElement("canvas"),
      c = small.getContext("2d", { willReadFrequently: true });
    small.width = 32;
    small.height = 20;
    cover(c, img, 0, 0, 32, 20);
    const { data } = c.getImageData(8, 5, 16, 8),
      sum = [0, 0, 0];
    data.forEach((v, i) => i % 4 < 3 && (sum[i % 4] += v / (data.length / 4)));
    const [r, g, b] = sum;
    return {
      img,
      color: "#" + sum.map((v) => Math.round(v).toString(16).padStart(2, "0")).join(""),
      light: clamp((0.3 * r + 0.59 * g + 0.11 * b) / 190),
    };
  }
  function cover(c, img, x, y, w, h) {
    const s = Math.max(w / img.width, h / img.height),
      iw = w / s,
      ih = h / s;
    c.drawImage(img, (img.width - iw) / 2, (img.height - ih) / 2, iw, ih, x, y, w, h);
  }
  window.backdropSaved = (yes) => {
    if (yes) {
      notice("");
      choose("scene", "custom");
    } else notice("The picture couldn’t be saved. Try again, or choose another one.");
  };
  return {
    cover,
    // The one that is there and cannot be read, if any.
    get broken() {
      return broken;
    },
    get() {
      const stamp = state?.backdrop;
      if (!stamp) return Promise.resolve(null);
      if (kept?.stamp !== stamp) {
        kept = { stamp };
        kept.ready = new Promise((done) => (kept.done = done));
        send({ backdrop: "load" });
      }
      return kept.ready;
    },
    forget() {
      kept = undefined;
    },
    // No window shows more than this, and a photo from a phone is 12 MB.
    async save(file) {
      let photo;
      try {
        photo = await createImageBitmap(file);
      } catch {
        return notice("That picture can’t be opened. Try a JPEG, PNG or WebP.");
      }
      const s = Math.min(1, LONGEST / Math.max(photo.width, photo.height)),
        n = document.createElement("canvas"),
        c = n.getContext("2d");
      n.width = Math.max(1, Math.round(photo.width * s));
      n.height = Math.max(1, Math.round(photo.height * s));
      // Whatever shines through lies on paper.
      c.fillStyle = "#f4f1ea";
      c.fillRect(0, 0, n.width, n.height);
      c.imageSmoothingQuality = "high";
      c.drawImage(photo, 0, 0, n.width, n.height);
      photo.close();
      send({ backdrop: { save: n.toDataURL("image/jpeg", 0.9).split(",")[1] } });
      n.width = n.height = 0;
    },
    remove() {
      if (prefs.scene === "custom") choose("scene", "sakura");
      send({ backdrop: "remove" });
    },
  };
})();
