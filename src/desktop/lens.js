// The OS supplies refraction on macOS 26. WebView2 pages live in sibling
// HWNDs, so sample their visible strip once on entry. Only the outer 20px
// need displaced pixels. Composite the cached strip while the drawer moves.
const floeLens = (() => {
  const band = 20;
  const bend = depth => 27 * (1 - Math.sqrt(1 - (1 - depth / band) ** 2));
  function paint(img, bounds, width) {
    const h = bounds.height;
    const ratio = Math.min(2, devicePixelRatio || 1);
    const strip = document.createElement("canvas");
    strip.width = Math.ceil(width * ratio);
    strip.height = Math.ceil(h * ratio);
    // Rasterize only on a new sample, then let the compositor move the
    // texture. Avoid uploading an entire JPEG to draw eighty narrow strips.
    const ctx = strip.getContext("2d", {willReadFrequently:true});
    ctx.scale(ratio,ratio);
    // Low-pass the strip into a small texture. Bilinear upsampling avoids
    // compiling a full-resolution Gaussian blur shader on the first peek.
    const soft = document.createElement("canvas");
    soft.width = Math.max(2,Math.round(width/17));
    soft.height = Math.max(2,Math.round(h/17));
    const low = soft.getContext("2d", {willReadFrequently:true});
    low.imageSmoothingQuality = "medium";
    low.drawImage(img,0,0,width*img.width/bounds.width,img.height,0,0,soft.width,soft.height);
    ctx.drawImage(soft,0,0,width,h);
    const sx = img.width / bounds.width, sy = img.height / h;
    for (let i=0;i<band;i++) {
      const depth = i+.5, offset = bend(depth);
      const edge = 1-depth/band;
      ctx.globalAlpha = Math.min(1,1.35*edge*edge*(3-2*edge));
      for (const end of [false,true]) {
        const x = end ? width-i-1 : i, y = end ? h-i-1 : i;
        const shift = end ? -offset : offset;
        ctx.drawImage(img,(x+shift)*sx,0,sx,img.height,x,0,1,h);
        ctx.drawImage(img,0,(y+shift)*sy,width*sx,sy,0,y,width,1);
      }
    }
    return strip;
  }
  return {paint, bend};
})();