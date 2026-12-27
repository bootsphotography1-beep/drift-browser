"""Regenerate floe artwork from the approved RGB source. Requires Pillow and NumPy."""

from io import BytesIO
from pathlib import Path
from struct import pack

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

ASSETS = Path(__file__).resolve().parents[1] / "assets"
ICONS = ASSETS / "icons"
LANCZOS = Image.Resampling.LANCZOS


def extract(dark):
    # Use red (the strongest paper/ink separation) to recover coverage, then
    # remove the paper contribution from anti-aliased edges and dry brushwork.
    source = Image.open(ASSETS / "floe-logo-source.png").convert("RGB")
    rgb = np.asarray(source.crop((512, 378, 1024, 716)), dtype=float)
    lettering = np.arange(len(rgb))[:, None, None] >= 158
    paper = np.array([254, 248, 236])
    ink = np.where(lettering, [10, 39, 76], [8, 49, 159])
    coverage = ((paper[0] - rgb[:, :, :1]) / (paper[0] - ink[:, :, :1])).clip(0, 1)
    coverage[coverage < 0.032] = 0
    recovered = paper + (rgb - paper) / coverage.clip(0.01)
    # Very fine edge samples do not contain enough data to reconstruct hue.
    weight = ((coverage - 0.25) / 0.6).clip(0, 1)
    color = ink + weight * (recovered - ink)
    if dark:
        tint = np.where(lettering, [229, 239, 255], [132, 183, 255])
        color = tint + (color - ink) * 0.62
    color[coverage[:, :, 0] == 0] = 0
    rgba = np.dstack((color, coverage * 255)).round().clip(0, 255).astype("uint8")
    return Image.fromarray(rgba)


def tile(mark, size, dark):
    # A permanent contrast surface keeps the file icon readable on any wallpaper.
    side = 4 * size
    icon = Image.new("RGBA", (side, side))
    inset = round(side * (0.08 if size >= 64 else 0.035))
    edge = side - 1 - inset
    ImageDraw.Draw(icon).rounded_rectangle(
        (inset, inset, edge, edge), radius=round(side * 0.19),
        fill="#18243b" if dark else "#fef8ec",
    )
    width = round(side * (0.76 if size >= 64 else 0.9))
    if size <= 48:
        # Keep the thin wave visible below one device pixel.
        mark = mark.filter(ImageFilter.MaxFilter(9 if size <= 24 else 5))
    stamp = mark.resize((width, round(width * mark.height / mark.width)), LANCZOS)
    icon.alpha_composite(stamp, ((side - width) // 2, (side - stamp.height) // 2))
    return icon.resize((size, size), LANCZOS)


def png(image):
    out = BytesIO()
    image.save(out, format="PNG", optimize=True)
    return out.getvalue()


def main():
    ICONS.mkdir(exist_ok=True)
    for dark in (False, True):
        suffix = "-dark" if dark else ""
        logo = extract(dark)
        mark = logo.crop((0, 0, 512, 134))
        for name, artwork in (("logo", logo), ("mark", mark)):
            (ASSETS / f"floe-{name}{suffix}.png").write_bytes(png(artwork))
            width = 320 if name == "logo" else 144
            small = artwork.resize((width, round(artwork.height * width / 512)), LANCZOS)
            (ASSETS / f"floe-{name}{suffix}-ui.png").write_bytes(png(small))
        sizes = (16, 20, 24, 32, 40, 48, 64, 128, 256, 512, 1024)
        images = {n: tile(mark, n, dark) for n in sizes}
        for n in (16, 32, 64, 128, 256, 512, 1024):
            (ICONS / f"floe{suffix}-{n}.png").write_bytes(png(images[n]))
        images[256].save(
            ICONS / f"floe{suffix}.ico",
            sizes=[(n, n) for n in sizes if n <= 256],
            append_images=[images[n] for n in sizes if n < 256],
        )
        if not dark:
            # Modern ICNS includes both 1x and 2x PNG representations.
            chunks = []
            for tag, n in (("icp4", 16), ("icp5", 32), ("ic07", 128),
                           ("ic08", 256), ("ic09", 512), ("ic11", 32),
                           ("ic12", 64), ("ic13", 256), ("ic14", 512), ("ic10", 1024)):
                data = png(images[n])
                chunks.append(pack(">4sI", tag.encode(), 8 + len(data)) + data)
            body = b"".join(chunks)
            (ICONS / "floe.icns").write_bytes(pack(">4sI", b"icns", 8 + len(body)) + body)


if __name__ == "__main__":
    main()
