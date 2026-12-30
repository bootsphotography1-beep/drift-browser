"use strict";
/* One brushstroke, and the country it is painted into. A single fragment shader
   on one canvas: paper, a sky, far ridges, the sea with its drift ice, and the
   stroke, which is the shore between them. It reads left to right. The camera
   follows its wet tip, and on the way the stroke gathers other lines, parts into
   the colors of the containers, dries out, and closes into a ring.

   Lengths are in heights of the picture, so its size in pixels does not matter.
   Nothing here knows the tour. tools/ink.py paints the installers with it. */
const strokeArt = (() => {
  const STEP = 1.36; // from one question to the next
  const VERTEX = "attribute vec2 p;void main(){gl_Position=vec4(p,0.,1.);}";
  const FRAGMENT = `
precision highp float;
uniform vec3 view;      // where the picture begins, left and bottom, and its height. Pixels
uniform vec2 focus;     // its middle, and half its width
uniform vec4 quiet;     // the words: from where lines may be drawn, and the bottom, right and top of the words
uniform float cam, tip, time, dusk, ring, gone, bloom, parted, seed;
uniform vec3 shown;     // how much there is of each colored line
uniform vec3 paper, ink, first, second, third;

float hash(vec2 p) {
  vec3 q = fract(vec3(p.xyx) * .1031);
  q += dot(q, q.yzx + 33.33);
  return fract((q.x + q.y) * q.z);
}
float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p);
  f = f * f * (3. - 2. * f);
  return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
}
float cloud(vec2 p) {
  float v = 0., a = .5;
  for (int i = 0; i < 4; i++) { v += a * noise(p); p = p * 2.03 + 17.1; a *= .5; }
  return v;
}

/* ---------- the way of the stroke ---------- */
float way(float x) {
  return .37 + .034 * sin(x * 1.55 + .4) + .02 * sin(x * 3.1 + 1.9) + .008 * sin(x * 7.3);
}
// Heavy at first, thin where others join, broad and dry at the light, thin at the end.
float heft(float x) {
  float s = x / ${STEP.toFixed(2)};
  float w = .03 + .016 * sin(x * 2.3 + .8);
  w = mix(w, .017, smoothstep(.75, 1.2, s));
  w = mix(w, .012, smoothstep(1.75, 2.1, s));
  w = mix(w, .044, smoothstep(2.85, 3.3, s));
  w = mix(w, .009, smoothstep(3.75, 4.35, s));
  return w;
}
/* Ink on paper. u runs along the stroke, v across it from -1 to 1. */
float brush(float u, float v, float dry, float s) {
  float hair = noise(vec2(u * 2.6, v * 17. + s)) * .62 + noise(vec2(u * 7., v * 41. + s * 3.)) * .38;
  float rim = abs(v) + (noise(vec2(u * 19., v * 2. + s)) - .5) * .3 + (noise(vec2(u * 71., v * 5. + s)) - .5) * .14;
  float body = 1. - smoothstep(.78, 1., rim);
  float cover = smoothstep(dry - .16, dry + .12, hair + .16 * (1. - abs(v)));
  float pool = .2 * smoothstep(.45, .85, rim) * body;
  return clamp(body * cover * (.7 + .3 * hair) + pool * cover, 0., 1.);
}
// How far the wet tip has come, uneven as hairs are.
float reach(float u, float v, float s) {
  float hair = noise(vec2(v * 9. + s, s));
  return smoothstep(0., .05, tip - u - .13 * hair - .05 * v * v);
}
float line(vec2 q, float y, float slope, float w, float dry, float s) {
  float v = (q.y - y) / (w * sqrt(1. + slope * slope));
  if (abs(v) > 1.4) return 0.;
  return brush(q.x, v, dry, s) * reach(q.x, v, s);
}

/* ---------- the country ---------- */
float ridge(float x, float s) {
  return cloud(vec2(x * 1.15 + s, s)) * .8 + .13 * noise(vec2(x * 7. + s, 3.)) + .035 * noise(vec2(x * 29., s));
}
vec4 wash(vec4 under, vec3 pigment, float a) {
  return vec4(mix(under.rgb, pigment, clamp(a, 0., 1.)), 1.);
}

void main() {
  vec2 px = (gl_FragCoord.xy - view.xy) / view.z;
  vec2 q = vec2(px.x + cam, px.y);
  float sway = time * .012;

  // Paper, with its fibers.
  float grain = noise(gl_FragCoord.xy * .72) * .5 + noise(gl_FragCoord.xy * .21) * .3 + noise(vec2(px.x * 46., px.y * 210.)) * .2;
  float tooth = cloud(px * 34. + seed);
  vec4 c = vec4(paper + (grain - .5) * mix(.022, .016, dusk), 1.);

  // The picture is densest around the focus and leaves the words alone.
  float blot = cloud(vec2(px.x * 2.1 + cam * .3, px.y * 2.6) + seed) - .5;
  float frayed = cloud(vec2(px.x * 9. + cam * 1.1, px.y * 7.) + seed) - .5;
  vec2 d = vec2(px.x - quiet.z, max(quiet.y - px.y, px.y - quiet.w));
  float away = length(max(d, 0.)) + min(max(d.x, d.y), 0.);
  // How deep this is inside the wet part of the paper. Its rim dries darker.
  float in_ = min((1. - abs(px.x - focus.x) / focus.y) * focus.y, away - .05) + blot * .34 + frayed * .09;
  // On blank paper the color soaks outwards from the stroke.
  in_ -= (1. - bloom) * (.35 + 1.1 * abs(px.y - .37) + .55 * max(px.x - focus.x + focus.y, 0.));
  float open = smoothstep(.0, .022, in_) * (.62 + .38 * smoothstep(.0, .24, in_));
  float rim_ = smoothstep(.0, .012, in_) * smoothstep(.05, .012, in_);
  float hush = smoothstep(-.06, .20, away + blot * .16);

  // Dawn is thin and cool with one warm edge. Sunset is deep and burns low.
  vec3 high = mix(vec3(.66, .77, .89), vec3(.16, .14, .33), dusk);
  vec3 mid = mix(vec3(.95, .80, .78), vec3(.55, .20, .36), dusk);
  vec3 low = mix(vec3(.99, .86, .69), vec3(.95, .47, .20), dusk);
  float shore = way(q.x);
  float rise = (px.y - shore) / (1. - shore), up = clamp(rise, 0., 1.);
  float drift = cloud(vec2(px.x * 1.5 + cam * .12 - sway, px.y * 3.4 + seed));
  float streak = cloud(vec2(px.x * 1.1 + cam * .16 - sway * 1.6, px.y * 9. + 4.));
  vec3 sky = mix(low, mid, smoothstep(.02, .36, up + (drift - .5) * .34));
  sky = mix(sky, high, smoothstep(.34, .86, up + (drift - .5) * .5));
  float aired = open * (.55 + .6 * drift) * (1. - smoothstep(.72, 1.04, max(rise, 0.) + blot * .5)) * mix(.86, 1.05, dusk) + rim_ * mix(.16, .10, dusk) * smoothstep(1., .6, up);
  float isSky = smoothstep(-.012, .012, px.y - shore);
  c = wash(c, sky, aired * isSky);
  c = wash(c, mix(paper, vec3(1., .72, .46), dusk), isSky * open * smoothstep(.52, .74, streak) * mix(.55, .42, dusk) * (1. - up));

  // The sun hangs far away. It hardly moves with the camera, and sinks at dusk.
  vec2 sun = vec2(focus.x + .06 - (cam - ${(STEP * 4).toFixed(2)}) * .035, mix(.665, .545 + .06 * smoothstep(3.3, 4., cam / ${STEP.toFixed(2)}), dusk));
  float far = length(px - sun);
  float disc = .088 + .012 * dusk;
  float shape = 1. - smoothstep(disc - .004, disc + .003, far + (tooth - .5) * .012);
  vec3 sunny = mix(vec3(.96, .52, .42), vec3(1., .70, .30), dusk);
  c = wash(c, sunny, exp(-max(far - disc, 0.) * mix(9., 6.5, dusk)) * mix(.17, .5, dusk) * isSky * open);
  c = wash(c, sunny * (1. - .10 * (tooth - .3)), shape * (.80 + .2 * tooth) * isSky * smoothstep(.3, .9, bloom));

  // Three ridges of thinned ink, each dark along its top and lost in mist below.
  for (int i = 0; i < 3; i++) {
    float k = float(i);
    float x = px.x + cam * (.26 + .2 * k);
    float top = shore + .012 + (.235 - .062 * k) * smoothstep(.12, .82, ridge(x * (1. + .35 * k), 5.3 + 9.7 * k));
    float under = top - px.y + (tooth - .5) * .008;
    float a = smoothstep(-.0015, .004, under) * (exp(-under * (15. + 5. * k)) * .8 + mix(.12, .42, dusk));
    vec3 tone = mix(mix(vec3(.55, .64, .80), ink, .24 + .23 * k), mix(vec3(.46, .20, .38), vec3(.10, .07, .19), .34 + .3 * k), dusk);
    c = wash(c, tone, a * open * mix(.46 + .15 * k, .74 + .12 * k, dusk) * (.78 + .44 * tooth) * isSky);
  }

  // The sea, and the ice that drifts on it. Paper left bare, as a painter would.
  float below = shore - px.y;
  float isSea = smoothstep(-.004, .02, below);
  vec3 deep = mix(mix(vec3(.60, .76, .84), ink, .16), vec3(.20, .13, .31), dusk);
  vec3 shine = mix(vec3(.93, .84, .80), vec3(.86, .38, .25), dusk);
  float rows = cloud(vec2(q.x * 2.2 - sway * 2., px.y * 22.));
  float sea = isSea * open * smoothstep(.44, .04, below + blot * .3);
  float path = exp(-pow((px.x - sun.x) * (4.4 - below * 5.), 2.));
  c = wash(c, mix(deep, shine, clamp(path * .75 + .25 * smoothstep(.12, .0, below), 0., 1.)), sea * (.36 + .62 * rows));
  c = wash(c, sunny, isSea * open * path * smoothstep(.56, .68, rows) * smoothstep(.34, .05, below) * mix(.45, .85, dusk));
  float depth = .12 / (max(.375 - px.y, 0.) + .055);
  vec2 cell = vec2((px.x - focus.x) * depth * 4.2 + cam * 3.1 + time * .022, depth * 8.6);
  vec2 id = floor(cell), at = fract(cell);
  vec2 whose = id;
  float near = 9., second_ = 9.;
  for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) {
    vec2 g = vec2(float(i), float(j));
    vec2 o = .5 + .36 * vec2(hash(id + g) * 2. - 1., hash(id + g + 41.) * 2. - 1.);
    float r = length(g + o - at);
    if (r < near) { second_ = near; near = r; whose = id + g; } else if (r < second_) second_ = r;
  }
  float plate = smoothstep(.16, .22, second_ - near + (tooth - .5) * .12) * step(.42, hash(whose + 7.)) * smoothstep(.62, .5, near);
  c = wash(c, mix(paper, vec3(.98, .80, .72), dusk * .72), plate * sea * 1.35 * smoothstep(.03, .09, below) * mix(.95, .62, dusk));

  // The stroke, with what it gathers and what it parts into.
  float s = q.x / ${STEP.toFixed(2)};
  float slope = (way(q.x + .01) - way(q.x - .01)) / .02;
  float w = heft(q.x);
  float dry = .20 + .16 * smoothstep(.2, .7, s) - .1 * smoothstep(.8, 1.3, s) + .13 * smoothstep(2.9, 3.5, s) - .20 * smoothstep(3.8, 4.2, s);
  dry += .16 * smoothstep(.35, .75, noise(vec2(q.x * 1.7, 8.)));
  vec3 wet = mix(ink, mix(ink, vec3(1., .72, .36), .55), dusk * .8);
  vec3 warm = mix(mix(ink, vec3(.88, .36, .27), .62), vec3(1., .66, .28), dusk);
  vec3 tone = mix(wet, warm, smoothstep(2.9, 3.45, s) * (1. - .55 * smoothstep(3.9, 4.4, s)));
  float bare = hush * smoothstep(quiet.x - .02, quiet.x + .16, px.x);

  // Lines from elsewhere come down and join it.
  for (int i = 0; i < 3; i++) {
    float k = float(i);
    float meet = ${STEP.toFixed(2)} + .92 + .17 * k;
    float left = max(meet - q.x, 0.);
    float side_ = i == 1 ? -.62 : 1.;
    float off = side_ * (.30 + .11 * k) * pow(left, 1.75) / (.24 + left) ;
    float fall = side_ * -(.30 + .11 * k) * 1.2;
    float on = smoothstep(meet + .05, meet - .22, q.x) * smoothstep(${STEP.toFixed(2)} - .06 + .10 * k, ${STEP.toFixed(2)} + .24 + .10 * k, q.x) * smoothstep(${STEP.toFixed(2)} + .4, ${STEP.toFixed(2)} + .9, tip);
    if (on > 0.) {
      float a = line(q, way(q.x) + off, slope + fall * smoothstep(0., .5, left), .0075 + .002 * k, .30, 31. + 11. * k);
      vec3 hue = i == 0 ? first : i == 1 ? second : third;
      c = wash(c, mix(hue, wet, smoothstep(.5, 0., left)), a * on * bare * .92);
    }
  }
  // It parts into three, one for every container, and they come back together.
  float apart = smoothstep(1.72, 2.25, s) * (1. - smoothstep(2.62, 3.02, s));
  for (int i = 0; i < 3; i++) {
    float k = float(i) - 1.;
    // The middle one goes on alone. The others are gone before they lie on it.
    float own = i == 1 ? 1. : smoothstep(.0, .22, apart);
    if (own <= 0.) continue;
    float y = shore + apart * (k * .062 + .017 * sin(q.x * 3.6 + k * 2.1 + time * .05));
    float chosen = 1. - smoothstep(0., .9, abs(k + parted));
    float thick = mix(w, w * mix(.62, 1.75, chosen), apart);
    float a = line(q, y, slope + apart * .06 * cos(q.x * 3.6 + k * 2.1), thick, mix(dry, .24, apart), 3. + 23. * k * apart);
    vec3 hue = i == 0 ? third : i == 1 ? second : first;
    float much = i == 0 ? shown.z : i == 1 ? shown.y : shown.x;
    c = wash(c, mix(tone, hue, apart), a * own * bare * mix(.95, mix(.62, .97, chosen) * much, apart));
  }
  // Specks that the brush throws where it is quick.
  vec2 spot = q * vec2(26., 30.);
  vec2 sid = floor(spot);
  float speck = step(.965, hash(sid + 3.)) * (1. - smoothstep(.05, .13, length(fract(spot) - .5 + .5 * (hash(sid) - .5)) + .1 * hash(sid + 9.)));
  c = wash(c, tone, speck * step(q.x, tip - .1) * smoothstep(.16, .03, abs(q.y - shore)) * (1. - apart) * bare * .8 * smoothstep(-.1, .3, s) * smoothstep(3.7, 3.4, s));

  // At the end it runs around the sun, once.
  if (ring > 0.) {
    vec2 o = px - sun;
    float r = length(o);
    float turn = fract(atan(o.x, -o.y) / 6.2831853 + .06);
    float circle = disc + .062 + .010 * sin(turn * 6.28 + 1.) + .012 * turn;
    float thick = mix(.019, .007, turn) * (1. + .25 * sin(turn * 9.));
    float v = (r - circle) / thick;
    if (abs(v) < 1.4) {
      float hair = noise(vec2(v * 9., 2.));
      float a = brush(turn * 1.5 + 9., v, mix(.16, .55, turn), 77.) * smoothstep(0., .03, ring * 1.09 - turn - .07 * hair) * smoothstep(-.004, .012, turn - .012 * v * v - .01 * hair);
      c = wash(c, mix(wet, warm, dusk), a * .96);
    }
  }

  // Leaving, the painting breaks into specks that the wind takes to the right.
  float a = 1.;
  if (gone > 0.) {
    float speckle = hash(floor(gl_FragCoord.xy / max(1., view.z / 520.)));
    float front = (px.x - focus.x + focus.y) / focus.y * .28 + cloud(px * 3.2 + vec2(-gone * .8, seed)) * .6;
    a = smoothstep(0., .22, front - gone * 1.5 + .26 + (speckle - .5) * .42);
    a = mix(a, step(.5, a), .5);
  }
  gl_FragColor = vec4(c.rgb * a, a);
}`;

  const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);

  /* Returns null where there is no WebGL. Whoever asks has something else then. */
  function make(canvas, { fragment = FRAGMENT, keep = false } = {}) {
    const gl = canvas.getContext("webgl", { alpha: true, antialias: false, depth: false, stencil: false, premultipliedAlpha: true, preserveDrawingBuffer: keep, powerPreference: "low-power" });
    if (!gl) return null;
    const program = gl.createProgram();
    for (const [kind, source] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, fragment]]) {
      const shader = gl.createShader(kind);
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      gl.attachShader(program, shader);
      if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS) && !gl.isContextLost()) {
        console.error(gl.getShaderInfoLog(shader));
        return null;
      }
    }
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return null;
    gl.useProgram(program);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.bindAttribLocation(program, 0, "p");
    gl.vertexAttribPointer(gl.getAttribLocation(program, "p"), 2, gl.FLOAT, false, 0, 0);
    const places = {};
    const count = gl.getProgramParameter(program, gl.ACTIVE_UNIFORMS);
    for (let i = 0; i < count; i++) {
      const { name } = gl.getActiveUniform(program, i);
      places[name] = gl.getUniformLocation(program, name);
    }
    return {
      gl,
      // Everything that can change, by name. Colors are "#rrggbb".
      paint(values) {
        if (gl.isContextLost()) return false;
        gl.viewport(0, 0, canvas.width, canvas.height);
        for (const name in values) {
          if (!places[name]) continue;
          const v = values[name],
            list = typeof v === "string" ? rgb(v) : Array.isArray(v) ? v : [v];
          gl[`uniform${list.length}fv`](places[name], list);
        }
        gl.drawArrays(gl.TRIANGLES, 0, 3);
        return true;
      },
      drop() {
        gl.getExtension("WEBGL_lose_context")?.loseContext();
      },
    };
  }
  return { make, STEP, FRAGMENT };
})();
if (typeof module !== "undefined") module.exports = strokeArt;
