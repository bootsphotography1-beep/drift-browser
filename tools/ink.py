"""Paint the art of the installers with the shader of the tour.

    python tools/ink.py [folder]

Writes the window of the macOS disk image and the pictures of the Windows
setup wizard, at every size they are shown in, over the ones in packaging/.
Requires Playwright with Edge or Chromium, and Pillow. The same numbers always
give the same picture, on one computer: the grain differs a little by GPU.
"""

import base64
import sys
from io import BytesIO
from pathlib import Path

from PIL import Image
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
STROKE = (ROOT / "src/desktop/stroke.js").read_text(encoding="utf8")
FONT = base64.b64encode((ROOT / "assets/fonts/junicode.woff2").read_bytes()).decode()
INK = "#0D2B52"
DAWN = dict(ink=INK, first="#2B4EA7", second="#922F0A", third="#2C6427", dusk=0, time=3, gone=0, seed=4, bloom=1, shown=[1, 1, 1], parted=0, ring=0)

# The arrow is one more stroke of the same brush.
ARROW = """
uniform vec3 box;
void main() {
  vec2 p = (gl_FragCoord.xy - box.xy) / box.z;
  float along = clamp(p.x, 0., 1.), a = 0.;
  // Pressed down after it begins, and lighter towards the point.
  float sag = .085 * sin(along * 3.1416);
  float thick = .036 * smoothstep(-.12, .3, along) * mix(1., .62, smoothstep(.4, 1., along));
  float ends = smoothstep(.0, .05, p.x - .05 * noise(vec2(p.y * 70., 4.))) * smoothstep(1., .97, p.x);
  a = brush(along * 1.5 + 2., (p.y - sag) / thick, .12 + .34 * smoothstep(.5, .0, along), 12.) * ends;
  for (int i = 0; i < 2; i++) {
    float side = i == 0 ? 1. : -1.;
    // One flick to the point, and one away from it.
    vec2 head = vec2(1., .004), tail = vec2(.845 + .02 * side, .038 + side * .118), go = tail - head;
    float t = dot(p - head, go) / dot(go, go), bow = .016 * side * sin(clamp(t, 0., 1.) * 3.1416);
    float v = dot(p - head, vec2(-go.y, go.x)) / length(go) + bow;
    a = max(a, brush(t * .5 + 5. * float(i), v / mix(.025, .012, clamp(t, 0., 1.)), .10 + .25 * clamp(t, 0., 1.), 40. + 9. * float(i)) * smoothstep(-.05, .03, t) * smoothstep(1.02, .92, t + .1 * noise(vec2(v * 90., 2.))));
  }
  gl_FragColor = vec4(ink * a, a);
}"""

PAGE = """<style>
@font-face { font-family: L; src: url(data:font/woff2;base64,%s); font-weight: 300 700 }
body { margin: 0; background: transparent } canvas, p { position: absolute; left: 0; top: 0 }
p { width: 100%%; margin: 0; text-align: center; font: 400 27px/1.2 L; color: %s }
</style><canvas></canvas><canvas></canvas><p></p><script>%s</script>"""


def paint(browser, width, height, scale, scene, words="", arrow=None):
    """One picture of width by height points. Lengths in `scene` are in points too."""
    page = browser.new_page(viewport={"width": width, "height": height}, device_scale_factor=scale)
    faults = []
    page.on("console", lambda m: faults.append(m.text))
    page.set_content(PAGE % (FONT, INK, STROKE))
    page.evaluate(
        """async ({ scene, words, arrow, main, scale }) => {
          const [back, front] = document.querySelectorAll('canvas');
          for (const c of [back, front]) {
            c.width = Math.round(innerWidth * scale); c.height = Math.round(innerHeight * scale);
            c.style.cssText = 'width:100%;height:100%';
          }
          scene.view = scene.view.map((n) => n * scale);
          const art = strokeArt.make(back, { keep: true });
          if (!art || !art.paint(scene)) throw Error('No WebGL here');
          if (arrow) strokeArt.make(front, { keep: true, fragment: strokeArt.FRAGMENT.split('void main()')[0] + main })
            .paint({ ink: scene.ink, tip: 9, box: arrow.map((n) => n * scale) });
          const p = document.querySelector('p');
          p.textContent = words[0] || ''; p.style.top = (words[1] || 0) + 'px'; p.style.width = (words[2] || innerWidth) + 'px';
          await document.fonts.load('400 27px L'); await document.fonts.ready;
          await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
        }""",
        dict(scene=scene, words=words, arrow=arrow, main=ARROW, scale=scale),
    )
    shot = Image.open(BytesIO(page.screenshot())).convert("RGB")
    page.close()
    if faults:
        raise SystemExit("\n".join(faults))
    return shot


def disk(browser, scale):
    # The window shows 660 by 400 from the top left. Finder makes it wider for its
    # tab bar and people pull it larger, so the painting goes on past that.
    # The icons stand at 170 and 490, 170 from the top. packaging/macos/dmg.py says so too.
    width, height, unit, below = 660, 400, 225, 200
    scene = dict(DAWN, paper="#FEF8EC", view=[0, below - 36, unit], focus=[width / unit / 2 - .36, 5], quiet=[-9, -1, 9, -1])
    # Before the first question of the tour the shore is one plain dark stroke.
    scene.update(cam=-3.4, tip=99)
    words = ("Drag floe to Applications", 38, width)
    return paint(browser, 1000, height + below, scale, scene, words, [268, height + below - 170, 124])


def side(browser, width, height):
    # The panel beside it is white, and the paper runs over into it.
    unit = height
    scene = dict(DAWN, paper="#FFFFFF", view=[0, 0, unit], focus=[width / unit * .08, width / unit * 1.15], quiet=[-9, -1, 9, -1])
    # The stroke runs dry before the picture ends.
    scene.update(cam=-1, tip=width / unit - 1.02)
    return paint(browser, width, height, 1, scene)


def corner(size):
    mark = Image.open(ROOT / "assets/floe-mark.png").convert("RGBA")
    mark.thumbnail((round(size * .8), size), Image.Resampling.LANCZOS)
    tile = Image.new("RGB", (size, size), "white")
    tile.paste(mark, ((size - mark.width) // 2, (size - mark.height) // 2), mark)
    return tile


def main():
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "packaging"
    mac, windows = out / "macos", out / "windows/assets"
    for folder in (mac, windows):
        folder.mkdir(parents=True, exist_ok=True)
    with sync_playwright() as p:
        options = {"channel": "msedge"} if sys.platform == "win32" else {}
        browser = p.chromium.launch(args=["--ignore-gpu-blocklist"], **options)
        disk(browser, 1).save(mac / "dmg.png", optimize=True)
        disk(browser, 2).save(mac / "dmg@2x.png", optimize=True)
        for name, w, h, small in (("", 164, 314, 55), ("-125", 192, 386, 64), ("-150", 246, 459, 83), ("-200", 328, 604, 110)):
            side(browser, w, h).save(windows / f"wizard-large{name}.bmp")
            corner(small).save(windows / f"wizard-small{name}.bmp")
        browser.close()


if __name__ == "__main__":
    main()
