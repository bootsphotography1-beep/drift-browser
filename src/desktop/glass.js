/* Ice. A slab that bends what lies behind its rim and frosts what lies under its
   words. Three sheets make it: a lens (the displaced backdrop), a frost that
   fades out before it reaches the rim, and the light on the edge. A backdrop
   sees nothing through a parent that is itself fading, so a slab is brought in
   with --on, which every sheet uses for its own opacity. */
const ice = (() => {
  // WebKit draws no backdrop through an SVG filter. It keeps the plain blur.
  const bends = !/Mac/.test(navigator.platform) && !/Macintosh|Mac OS X/.test(navigator.userAgent),
    NS = "http://www.w3.org/2000/svg",
    held = new WeakMap();
  let shelf,
    count = 0;

  /* The slope of the rim, as a picture. Red and green say how far to look
     inwards for every pixel: nothing in the middle, most at the very edge.
     The browser decodes it again for every frame, three times over, so a big
     slab gets a small picture that is stretched. The slope is smooth anyway. */
  function slope(w, h, r, band) {
    const c = document.createElement("canvas"),
      g = c.getContext("2d", { willReadFrequently: true }), // read back at once
      k = Math.max(1, Math.sqrt((w * h) / 28000)),
      cw = (c.width = Math.round(w / k)),
      ch = (c.height = Math.round(h / k)),
      img = g.createImageData(cw, ch),
      px = img.data,
      hw = w / 2,
      hh = h / 2;
    for (let y = 0, i = 0; y < ch; y++)
      for (let x = 0; x < cw; x++, i += 4) {
        const dx = ((x + 0.5) * w) / cw - hw,
          dy = ((y + 0.5) * h) / ch - hh,
          qx = Math.abs(dx) - hw + r,
          qy = Math.abs(dy) - hh + r,
          out = Math.hypot(Math.max(qx, 0), Math.max(qy, 0)),
          deep = r - out - Math.min(Math.max(qx, qy), 0), // from the edge inwards
          t = clamp(1 - deep / band);
        let nx = 0,
          ny = 0;
        if (t > 0) {
          if (qx > 0 && qy > 0) [nx, ny] = [qx / (out || 1), qy / (out || 1)];
          else if (qx > qy) nx = 1;
          else ny = 1;
          // A quarter circle, like the edge of a thick pane.
          const m = 1 - Math.sqrt(1 - t * t);
          nx *= -Math.sign(dx) * m;
          ny *= -Math.sign(dy) * m;
        }
        px[i] = 127.5 + 127.5 * nx;
        px[i + 1] = 127.5 + 127.5 * ny;
        px[i + 2] = 0;
        px[i + 3] = 255;
      }
    g.putImageData(img, 0, 0);
    return c.toDataURL();
  }
  const only = (k) => [0, 1, 2].map((i) => (i === k ? [0, 1, 2, 3, 4].map((j) => +(j === k)) : [0, 0, 0, 0, 0]).join(" ")).join(" ") + " 0 0 0 1 0";
  function grind(s) {
    const { node, lens, band, bend, soft } = s,
      w = Math.round(lens.offsetWidth),
      h = Math.round(lens.offsetHeight);
    if (!w || !h || !node.isConnected) {
      s.filter?.remove();
      s.filter = null;
      s.key = "";
      return;
    }
    const r = Math.min(parseFloat(getComputedStyle(lens).borderTopLeftRadius) || 0, w / 2, h / 2),
      key = [w, h, r].join();
    if (s.key === key) return;
    s.key = key;
    if (!shelf) document.body.append((shelf = el('<svg width="0" height="0" aria-hidden="true" style="position:absolute"></svg>')));
    const id = "ice" + ++count,
      map = slope(w, h, r, Math.min(band, w / 2, h / 2)),
      filter = document.createElementNS(NS, "filter");
    // Red bends a little more than blue, which leaves a thread of color on the rim.
    filter.id = id;
    for (const [k, v] of Object.entries({ x: 0, y: 0, width: w, height: h, filterUnits: "userSpaceOnUse", "color-interpolation-filters": "sRGB" }))
      filter.setAttribute(k, v);
    filter.innerHTML =
      `<feImage href="${map}" x="0" y="0" width="${w}" height="${h}" preserveAspectRatio="none" result="m"/><feGaussianBlur in="SourceGraphic" stdDeviation="${soft}" result="s"/>` +
      [1.1, 1, 0.9]
        .map(
          (k, i) =>
            `<feDisplacementMap in="s" in2="m" scale="${(2 * bend * k).toFixed(1)}" xChannelSelector="R" yChannelSelector="G"/><feColorMatrix values="${only(i)}" result="c${i}"/>`,
        )
        .join("") +
      '<feBlend in="c0" in2="c1" mode="screen" result="d"/><feBlend in="d" in2="c2" mode="screen"/>';
    shelf.append(filter);
    lens.style.setProperty("--lens", `url(#${id})`);
    s.filter?.remove();
    s.filter = filter;
  }
  const sizes = new ResizeObserver((all) => {
    for (const { target } of all) {
      const s = held.get(target);
      if (s) grind(s);
    }
  });

  /* Lay a slab under everything in `node`, which needs `isolation: isolate`. */
  function lay(node, { band = 20, bend = 26, soft = 0.6, lens = true, touch = true } = {}) {
    const slab = el('<i class="ice" aria-hidden="true"><i class="fall"></i><i class="lens"></i><i class="frost"></i><i class="rim"></i></i>'),
      rim = slab.lastChild;
    node.prepend(slab);
    if (lens && bends) {
      const s = { node, lens: slab.children[1], band, bend, soft, key: "" };
      held.set(s.lens, s);
      sizes.observe(s.lens);
    }
    // The light on the edge leans towards the pointer.
    if (touch && !reduced()) {
      const x = S(0.24, (v) => rim.style.setProperty("--mx", (v * 100).toFixed(1) + "%"), "ratio"),
        y = S(0, (v) => rim.style.setProperty("--my", (v * 100).toFixed(1) + "%"), "ratio"),
        lit = S(0, (v) => rim.style.setProperty("--lit", v.toFixed(3)), "ratio");
      node.addEventListener("pointermove", (e) => {
        if (!node.isConnected) return;
        const r = node.getBoundingClientRect();
        if (!r.width || !r.height) return;
        x.to((e.clientX - r.x) / r.width, "snap");
        y.to((e.clientY - r.y) / r.height, "snap");
        lit.to(1, "glass");
      });
      node.addEventListener("pointerleave", () => lit.to(0, "shift"));
    }
    return slab;
  }
  return lay;
})();
