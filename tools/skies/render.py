"""Render the pictures behind a new tab, into assets/sky.

uv run --python 3.13 --no-project --with bpy==5.3.1 --with numpy --with pillow \
    tools/skies/render.py sakura --lights day dusk

Blender does the work, as a Python module, on the processor. Every picture has a
transparent sky, because floe draws the sky, the sun and the clouds itself.
"""

import argparse
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from common import LIGHTS, ROOT, codes
from places import PLACES
from PIL import Image, ImageColor

TOP = {"sakura": 0.3, "bamboo": 0.0, "alpine": 0.2, "coast": 0.3}

# The hour each place shows in Settings.
BEST = {"sakura": "golden", "bamboo": "day", "alpine": "dusk", "coast": "golden"}


def over_sky(folder, place, light, wide):
    """The picture with its sky, much like floe puts it together."""
    high = round(wide * 1001 / 1600)
    stops = [round(0.7 * high * at) for at in (0, 0.34, 0.62, 0.86, 1)]
    sky = Image.new("RGB", (1, high), ImageColor.getrgb("#" + codes(place, light)[4]))
    colors = [ImageColor.getrgb("#" + c) for c in codes(place, light)[:5]]
    for i in range(4):
        for y in range(stops[i], stops[i + 1]):
            t = (y - stops[i]) / (stops[i + 1] - stops[i])
            sky.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip(colors[i], colors[i + 1])))
    out = sky.resize((wide, high))
    land = Image.open(folder / f"{light}.webp").convert("RGBA")
    land = land.resize((wide, round(land.height * wide / land.width)), Image.LANCZOS)
    out.paste(land, (0, high - land.height), land)
    for side in ("left", "right"):
        if (folder / f"{side}.webp").exists():
            near = Image.open(folder / f"{side}.webp").convert("RGBA")
            near = near.resize((round(near.width * high / near.height), high), Image.LANCZOS)
            out.paste(near, (0 if side == "left" else wide - near.width, 0), near)
    return out


def main():
    ask = argparse.ArgumentParser()
    ask.add_argument("place", choices=PLACES)
    ask.add_argument("--lights", nargs="*", default=list(LIGHTS))
    ask.add_argument("--near", action="store_true", help="also the two layers in front")
    ask.add_argument("--wide", type=int, default=1600)
    ask.add_argument("--samples", type=int, default=32)
    ask.add_argument("--out", type=Path, default=ROOT / "assets/sky")
    args = ask.parse_args()
    folder = args.out / args.place
    folder.mkdir(parents=True, exist_ok=True)
    start = time.time()
    place = PLACES[args.place]()
    print(f"built in {time.time() - start:.0f} s", flush=True)
    # What stands in front stays out of the land. floe moves it in the wind.
    front = {o.name for group in place.near.values() for o in group}
    for o in place.scene.collection.objects:
        o.hide_render = o.name in front
    for light in args.lights:
        place.light(light)
        raw = folder / f"{light}.png"
        place.render(raw, args.wide, args.samples)
        image = Image.open(raw).convert("RGBA")
        image = image.crop((0, round(image.height * TOP[args.place]), image.width, image.height))
        image.save(folder / f"{light}.webp", quality=82, alpha_quality=90, method=6)
        raw.unlink()
        print(light, image.size, (folder / f"{light}.webp").stat().st_size, f"{time.time() - start:.0f} s", flush=True)
    # They are painted once, by day, and floe lays the hour over them.
    for name, group in place.near.items() if args.near else ():
        place.only(group)
        place.light("day")
        # Seen against the light, but never as a black shape.
        place.key.data.energy *= 1.5
        place.glow.inputs[1].default_value = 1.5
        raw = folder / f"{name}.png"
        place.render(raw, args.wide, args.samples)
        image = Image.open(raw).convert("RGBA")
        box = image.getchannel("A").point(lambda v: 255 * (v > 6)).getbbox()
        # Each keeps to its own side of the window.
        box = (0, 0, box[2], image.height) if name == "left" else (box[0], 0, image.width, image.height)
        image = image.crop(box)
        image.save(folder / f"{name}.webp", quality=80, alpha_quality=88, method=6)
        raw.unlink()
        print(name, image.size, (folder / f"{name}.webp").stat().st_size, f"{time.time() - start:.0f} s", flush=True)
    if (folder / f"{BEST[args.place]}.webp").exists():
        over_sky(folder, args.place, BEST[args.place], 1280).resize((320, 200), Image.LANCZOS).save(folder / "small.webp", quality=82, method=6)


if __name__ == "__main__":
    main()
