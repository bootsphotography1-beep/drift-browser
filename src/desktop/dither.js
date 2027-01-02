/* Light as an ordered dither: a dot is there or it is not, and how many there are
   makes the tone. `much` answers 0 to 1 for a place. A dot is 1.5px, on whole pixels
   of the screen. The vault and the update button are shaded with it. */
const dither = (() => {
  const ORDER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
  const DOT = Math.max(1, Math.round(1.5 * devicePixelRatio)) / devicePixelRatio;
  function canvas(name, wide, high, color) {
    const n = document.createElement("canvas");
    n.className = "dots " + name;
    n.width = Math.ceil(wide / DOT);
    n.height = Math.ceil(high / DOT);
    n.style.width = n.width * DOT + "px";
    n.style.height = n.height * DOT + "px";
    n.getContext("2d").fillStyle = color;
    return n;
  }
  // The columns from `from` up to `to`, in px. What was there is gone.
  function fill(n, much, from = 0, to = Infinity) {
    const c = n.getContext("2d"), a = Math.max(0, Math.floor(from / DOT)), b = Math.min(n.width, Math.ceil(to / DOT));
    if (b <= a) return;
    c.clearRect(a, 0, b - a, n.height);
    for (let y = 0; y < n.height; y++)
      for (let x = a; x < b; x++)
        if (much(x * DOT, y * DOT) > (ORDER[(y % 4) * 4 + (x % 4)] + .5) / 16) c.fillRect(x, y, 1, 1);
  }
  function dots(name, wide, high, color, much) {
    const n = canvas(name, wide, high, color);
    fill(n, much);
    return n;
  }
  return { canvas, fill, dots };
})();
