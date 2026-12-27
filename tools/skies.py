"""Paint the pictures in assets/sky with the app's own brushes.

uv run --with pillow --with psutil --with websocket-client tools/skies.py
Build floe before and after: it carries the pictures inside.
"""

import argparse
import base64
import io
import tempfile
from pathlib import Path

from perf import App
from PIL import Image

HOURS = {"dawn": 6, "day": 13, "golden": 18, "dusk": 19.5, "night": 23}
# The land starts above the summit. The trees are cut to where they grow.
PAINT = """(async (layers, box, tree)=>{
  const [W,H]=scene.PICTURE,[x,y,r,b]=box,n=document.createElement('canvas');
  n.width=(r-x)*W;n.height=Math.round((b-y)*H);
  const c=n.getContext('2d');c.translate(-x*W,-Math.round(y*H));
  const p={...scene.palette(THEMES.gunjo,false),still:true};
  for(const [draw,,seed] of scene.LAYERS.filter(l=>layers.includes(l[0].name)))
    await draw(c,{W,H,p,dpr:1,pause:async()=>{},rand:scene.dice(seed),k:Math.min(W/1200,H/780)});
  return n.toDataURL('image/png').split(',')[1]})"""


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", default="target/release/floe.exe")
    exe = Path(parser.parse_args().exe).resolve()
    out = Path(__file__).parent.parent / "assets/sky"
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None)

        def save(name, layers, box):
            data = app.js(f"{PAINT}({layers},{box})")
            image = Image.open(io.BytesIO(base64.b64decode(data)))
            image.save(out / f"{name}.webp", quality=80, alpha_quality=88, method=6)
            print(name, image.size, (out / f"{name}.webp").stat().st_size)

        def light(hour):
            app.js(f"daylight.preview({hour * 60})")
            app.check(f"daylight.now?.minute==={hour * 60}")

        try:
            app.attach()
            for name, hour in HOURS.items():
                light(hour)
                land = ["mountains", "hills", "fields", "bank"]
                save(name, land, [0, 0.36, 1, 1])
            light(HOURS["day"])
            save("grove", ["grove"], [0, 0, 0.6, 1])
            save("branch", ["branch"], [0.56, 0, 1, 0.66])
        finally:
            app.cleanup()


if __name__ == "__main__":
    main()
