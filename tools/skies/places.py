"""The four places."""

import math

import numpy as np
from common import Place, fbm, noise, ridged, smooth


def firs(place, snow=0.0):
    """A few conifers, with snow on whatever faces up."""

    def needles(n):
        chance = n.add("ShaderNodeObjectInfo", 5)
        green = n.blend(chance, (0.012, 0.03, 0.018), (0.03, 0.05, 0.026))
        if snow:
            up = n.add("ShaderNodeSeparateXYZ", 2, i0=n.add("ShaderNodeNewGeometry", 3))
            where = n.add("ShaderNodeTexCoord", 3)
            spots = n.add("ShaderNodeTexNoise", 0, Vector=where, Scale=16.0, Detail=3.0)
            cover = n.math("ADD", n.math("ABSOLUTE", up), n.math("MULTIPLY", spots, 0.9))
            cover = n.ramp(cover, (1.32 - 0.5 * snow, (0, 0, 0)), (1.5 - 0.5 * snow, (1, 1, 1)))
            green = n.blend(cover, green, (0.72, 0.78, 0.86))
        return n.add("ShaderNodeBsdfPrincipled", Base_Color=green, Roughness=0.8)

    mat = place.material("needles", needles)
    return [place.fir(f"fir{i}", [mat], seed=i, layers=30 + 3 * i, wide=0.17 + 0.022 * (i % 3)) for i in range(5)]


def alpine():
    p = Place("alpine", seed=4, air=27000, height=2300, mist=0.55, mist_top=70, mist_from=(500, 2600))

    def peaks(x, y):
        u, v = x / 4200, y / 4200
        bend = 0.22 * fbm(u * 1.3, v * 1.3, 4, 90)
        crest = ridged(u * 0.95 + bend + 3.1, v * 0.95 - bend + 1.7, 11, 5, 0.47)
        fine = fbm(u * 5, v * 5, 8, 33, 0.55, 0.6)
        # One great summit left of the middle, lower ones around it.
        top = 4000 * np.exp(-(((x + 3300) / 2500) ** 2) - ((y - 12500) / 3300) ** 2)
        east = 1750 * np.exp(-(((x - 6200) / 2700) ** 2) - ((y - 14500) / 3800) ** 2)
        west = 1650 * np.exp(-(((x + 9000) / 2700) ** 2) - ((y - 12500) / 3600) ** 2)
        wall = smooth(5200, 11500, y)
        return (top + east + west + 650) * wall * (0.42 + 0.52 * crest) + 130 * fine * wall - 60

    def rock(n):
        geo = n.add("ShaderNodeNewGeometry", 0)
        up = n.add("ShaderNodeSeparateXYZ", 2, i0=n.add("ShaderNodeNewGeometry", 1))
        z = n.add("ShaderNodeSeparateXYZ", 2, i0=geo)
        big = n.add("ShaderNodeTexNoise", 0, Vector=geo, Scale=0.004, Detail=9.0)
        bands = n.add("ShaderNodeTexNoise", 0, Vector=n.add("ShaderNodeMapping", Vector=geo, Scale=(0.002, 0.002, 0.03)), Scale=1.0, Detail=8.0)
        stone = n.ramp(bands, (0.3, (0.035, 0.036, 0.042)), (0.7, (0.13, 0.125, 0.125)))
        lies = n.math("ADD", up, n.math("MULTIPLY", n.math("SUBTRACT", big, 0.5), 0.55))
        lies = n.math("ADD", lies, n.math("MULTIPLY", n.math("SUBTRACT", z, 1400.0), 0.00006))
        cover = n.ramp(lies, (0.56, (0, 0, 0)), (0.68, (1, 1, 1)))
        bump = n.add("ShaderNodeBump", Height=big, Strength=0.7, Distance=45.0)
        return n.add("ShaderNodeBsdfPrincipled", Base_Color=n.blend(cover, stone, (0.86, 0.89, 0.94)), Roughness=0.75, Normal=bump)

    p.land("peaks", peaks, 5000, 24000, p.material("rock", rock), 1200, 760)

    def hills(x, y):
        side = 420 * smooth(150, 2600, np.abs(x + 350)) * (0.7 + 0.3 * np.sign(-x))
        rise = smooth(1500, 4800, y)
        lumps = 1 + 0.45 * fbm(x / 900, y / 900, 5, 12)
        shore = 900 + 260 * noise(x / 420, np.zeros_like(x) + 3.3, 8)[0] + 130 * noise(x / 120, np.zeros_like(x), 9)[0]
        return np.where(y > shore, (side + 60) * rise * lumps + smooth(0, 500, y - shore) * 16, 0) + np.clip((y - shore) * 0.06, -4, 3)

    def snow(n):
        geo = n.add("ShaderNodeNewGeometry", 0)
        drift = n.add("ShaderNodeTexNoise", 0, Vector=geo, Scale=0.5, Detail=8.0)
        bump = n.add("ShaderNodeBump", Height=drift, Strength=0.35, Distance=0.5)
        return n.add("ShaderNodeBsdfPrincipled", Base_Color=(0.84, 0.88, 0.94), Roughness=0.6, Normal=bump, Subsurface_Weight=0.0)

    white = p.material("snow", snow)
    p.land("hills", hills, 560, 6500, white, 800, 520)
    trees = firs(p, 0.55)
    points = []
    while len(points) < 16000:
        y = p.rand.uniform(700, 5200, 4000)
        x = p.rand.uniform(-0.7, 0.7, 4000) * y
        z = hills(x, y)
        dense = fbm(x / 500, y / 500, 4, 40) + 0.35 * smooth(200, 1500, np.abs(x + 200)) - 0.25
        points += [q for q, d in zip(zip(x, y, z - 0.6), dense) if q[2] > 1 and d > p.rand.uniform(-0.2, 0.4)]
    p.scatter(trees, points, p.rand.uniform(16, 34, len(points)))
    p.water(6, 5200, wave=0.02, size=1.6, tint=(0.012, 0.035, 0.05), stretch=4)

    # The near bank, under deep snow.
    def bank(x, y):
        edge = 23.5 - 0.35 * x + 3.2 * noise(x / 9, x * 0 + 1.5, 3)[0] + 0.02 * x * x
        lie = np.clip(edge - y, -4, 40)
        return np.where(lie > 0, 0.75 * (1 - np.exp(-lie * 0.8)) + 0.028 * lie, 0.3 * lie) + 0.12 * fbm(x / 3, y / 3, 6, 7) * smooth(0, 2, lie)

    p.land("bank", bank, 7, 60, white, 600, 400, spread=1.3)
    # A cabin with a fire inside, and firs around it on the far shore.
    wood = p.plain("wood", (0.05, 0.03, 0.02), scale=2)
    lamp = p.lamp("window", (1, 0.55, 0.2), 9)
    x, y = 168, 640
    p.land("point", lambda u, v: 3.4 - ((u - 185) / 60) ** 2 * 3 - ((v - 660) / 50) ** 2 * 3, 560, 760, white, 500, 160)
    cabin(p, x, y, 2.6, 15, 10, 6, wood, white, lamp)
    spots = [(x + dx, y + dy, 1.8) for dx, dy in [(-20, 14), (-13, 22), (17, 12), (25, 20), (34, 8), (44, 16), (-28, 26), (54, 24)]]
    p.scatter(trees, spots, p.rand.uniform(14, 25, len(spots)))
    laden = firs(p, 1.0)[0].data.materials[0]
    near = [p.fir(f"near{i}", [laden], seed=50 + i, layers=40, wide=0.19, needles=40) for i in range(2)]
    p.near = {
        "left": p.scatter(near, [(-10.6, 14.5, 0.2), (-9.9, 19, 0.6)], [13.5, 8.5], 0.01),
        "right": p.scatter(near[::-1], [(12.6, 17, -0.6), (12.3, 21.5, -0.4), (15.6, 22, 0)], [8.2, 6.2, 10], 0.01),
    }
    return p


def cabin(p, x, y, z, w, d, h, wall, roof, lamp, turn=0.0):
    """A house with a steep roof and windows that face the water."""
    p.box(x, y, z, w, d, h, wall)
    v = [(-0.62, -0.66, 0.86), (0.62, -0.66, 0.86), (0.62, 0.66, 0.86), (-0.62, 0.66, 0.86), (-0.62, 0, 1.75), (0.62, 0, 1.75)]
    v = np.array(v) * (w, d, h) + (x, y, z)
    p.mesh("roof", v, [[0, 1, 5], [0, 5, 4], [3, 4, 5], [3, 5, 2], [0, 4, 3], [1, 2, 5]], roof, soft=False)
    for k in (-0.27, 0.05, 0.3):
        p.box(x + k * w, y - d * 0.505, z + h * 0.34, w * 0.13, 0.1, h * 0.3, lamp)


def grass(p, name, mat, ground, spots, tall, blades=26, wide=0.012):
    """Tufts of bent blades. `ground` gives the height under a point."""
    shapes = []
    for seed in range(4):
        r = np.random.default_rng(seed)
        verts, faces = [], []
        for _ in range(blades):
            x, y = r.normal(0, 0.09, 2)
            a, bend, h = r.uniform(0, 6.283), r.uniform(0.15, 0.7), r.uniform(0.45, 1)
            side = np.array([-math.sin(a), math.cos(a), 0]) * wide
            start = len(verts)
            for t in (0, 0.35, 0.7, 1):
                at = np.array([x + math.cos(a) * bend * h * t * t, y + math.sin(a) * bend * h * t * t, h * (t - 0.22 * bend * t * t)])
                verts += [at - side * (1 - t * 0.95), at + side * (1 - t * 0.95)]
            faces += [[start + k, start + k + 1, start + k + 3, start + k + 2] for k in (0, 2, 4)]
        shapes.append(p.mesh(name, verts, faces, mat, link=False))
    x, y = spots
    z = ground(x, y)
    return p.scatter(shapes, list(zip(x, y, z - 0.02)), p.rand.uniform(0.55, 1.1, len(x)) * tall, 0.05)


def forest_paint(n, dark, light):
    """Woods seen from far away: crowns are only a bump and a change of tone."""
    geo = n.add("ShaderNodeNewGeometry", 0)
    crowns = n.add("ShaderNodeTexVoronoi", 0, Vector=geo, Scale=0.075)
    broad = n.add("ShaderNodeTexNoise", 0, Vector=geo, Scale=0.004, Detail=7.0)
    tone = n.math("ADD", n.math("MULTIPLY", crowns, -0.5), n.math("MULTIPLY", broad, 1.5))
    bump = n.add("ShaderNodeBump", Height=crowns, Strength=0.9, Distance=-9.0)
    return n.add("ShaderNodeBsdfPrincipled", Base_Color=n.ramp(tone, (0.25, dark), (0.75, light)), Roughness=0.9, Normal=bump)


def sakura():
    p = Place("sakura", seed=11, air=30000, height=2600, mist=0.8, mist_top=34, mist_from=(380, 1500))
    fx, fy, tall = -2500, 20000, 5900

    def fuji(x, y):
        dx, dy = x - fx, y - fy
        r = np.hypot(dx, dy) + 1
        a = np.arctan2(dy, dx)
        slope = tall * (1 - np.clip(r / 11500, 0, 1) ** 0.56) ** 1.12 * 1.28
        # Water has cut gullies from the summit down.
        cut = ridged(a * 7 + 0.0002 * r, np.log(r) * 0.9, 6, 21, 0.55)
        depth = 330 * smooth(300, 3200, r) * smooth(12500, 5000, r)
        rim = 4980 + 60 * noise(a * 1.7, a * 0 + 4, 2)[0] + 0.035 * (dx)
        z = slope - depth * (1 - cut) + 60 * fbm(x / 500, y / 500, 7, 3)
        return np.minimum(z, rim - 0.25 * np.clip(420 - r, 0, 420)) - 30

    def slopes(n):
        geo = n.add("ShaderNodeNewGeometry", 0)
        z = n.add("ShaderNodeSeparateXYZ", 2, i0=geo)
        up = n.add("ShaderNodeSeparateXYZ", 2, i0=n.add("ShaderNodeNewGeometry", 1))
        rough = n.add("ShaderNodeTexNoise", 0, Vector=geo, Scale=0.0035, Detail=9.0)
        lies = n.math("ADD", n.math("MULTIPLY", z, 1 / 4200), n.math("MULTIPLY", n.math("SUBTRACT", rough, 0.5), 0.42))
        lies = n.math("ADD", lies, n.math("MULTIPLY", n.math("SUBTRACT", up, 0.82), 0.7))
        cover = n.ramp(lies, (0.47, (0, 0, 0)), (0.56, (1, 1, 1)))
        stone = n.ramp(n.math("MULTIPLY", z, 1 / 4200), (0.12, (0.03, 0.055, 0.04)), (0.5, (0.075, 0.06, 0.062)))
        bump = n.add("ShaderNodeBump", Height=rough, Strength=0.6, Distance=60.0)
        return n.add("ShaderNodeBsdfPrincipled", Base_Color=n.blend(cover, stone, (0.88, 0.89, 0.93)), Roughness=0.8, Normal=bump)

    p.land("fuji", fuji, 9500, 24000, p.material("slopes", slopes), 1200, 700)

    def hills(x, y):
        open_to = 0.2 * y  # a valley towards the evening sun
        side = np.abs(x - open_to)
        rise = 760 * smooth(300, 5200, side) * smooth(1500, 5200, y) * np.where(x < open_to, 1.0, 0.72)
        lumps = 1 + 0.6 * fbm(x / 1500, y / 1500, 8, 60, 0.5, 0.4)
        return rise * lumps + 90 * smooth(1700, 4200, y) * (1 + fbm(x / 700, y / 700, 5, 61)) - 6

    woods = p.material("woods", lambda n: forest_paint(n, (0.012, 0.03, 0.02), (0.05, 0.075, 0.035)))
    p.land("hills", hills, 1500, 9000, woods, 1000, 560)

    def shore(x, y):
        edge = 560 + 120 * noise(x / 260, x * 0 + 2, 5)[0] + 40 * noise(x / 60, x * 0, 6)[0] + 0.25 * np.abs(x)
        return np.where(y > edge, 0.5 + 3.2 * smooth(0, 160, y - edge) + 0.004 * (y - edge), -2.0)

    meadow = p.plain("meadow", (0.05, 0.075, 0.03), scale=0.05, vary=0.4)
    p.land("shore", shore, 380, 2200, meadow, 900, 500)
    trees = firs(p)
    spots = []
    for _ in range(4):
        y = p.rand.uniform(640, 1700, 900)
        x = p.rand.uniform(-0.75, 0.75, 900) * y
        keep = fbm(x / 160, y / 160, 3, 77) + 0.5 * smooth(0.12, 0.6, np.abs(x / y - 0.17)) > p.rand.uniform(0.1, 0.75, 900)
        spots += [q for q, k in zip(zip(x, y, shore(x, y) - 0.4), keep) if k and q[2] > 0]
    p.scatter(trees, spots, p.rand.uniform(9, 24, len(spots)))
    # Blossom on the far shore: pale round crowns.
    pink = p.plain("far blossom", (0.72, 0.42, 0.47), scale=0.6, vary=0.3, through=0.3)
    crowns = [crown(p, pink, i) for i in range(4)]
    y = p.rand.uniform(620, 800, 120)
    x = p.rand.uniform(-0.62, 0.62, 120) * y
    spots = [q for q in zip(x, y, shore(x, y) + 0.5) if q[2] > 0]
    p.scatter(crowns, spots, p.rand.uniform(4, 7.5, len(spots)))
    # A small village.
    wood, thatch = p.plain("wood", (0.045, 0.03, 0.022), scale=1), p.plain("thatch", (0.06, 0.05, 0.042), scale=1)
    lamp = p.lamp("window", (1, 0.56, 0.22), 7)
    for x, y, w, turn in [(-132, 640, 17, 0), (-98, 650, 12, 0), (-166, 668, 14, 0), (-70, 690, 13, 0), (292, 660, 18, 0), (330, 690, 13, 0)]:
        cabin(p, x, y, float(shore(np.array(float(x)), np.array(float(y)))) - 0.5, w, w * 0.7, w * 0.36, wood, thatch, lamp)
    p.water(4, 1500, wave=0.022, size=1.3, tint=(0.01, 0.03, 0.045), stretch=3.5)
    torii(p, p.plain("vermilion", (0.42, 0.045, 0.02), rough=0.5, scale=3, vary=0.18), p.plain("black", (0.02, 0.02, 0.022), rough=0.5))

    # The bank in front, with grass and fallen petals.
    def bank(x, y):
        edge = 21.5 - 0.16 * np.abs(x + 2) ** 1.15 * np.sign(x + 2) * 1.1 + 2.2 * noise(x / 7, x * 0 + 9, 3)[0] + 0.012 * x * x
        lie = np.clip(edge - y, -5, 30)
        return np.where(lie > 0, 0.5 * (1 - np.exp(-lie)) + 0.055 * lie, 0.3 * lie) + 0.05 * fbm(x, y, 5, 7)

    p.land("bank", bank, 7, 40, p.plain("soil", (0.035, 0.05, 0.02), scale=1.5, vary=0.4, bump=0.05), 700, 400, spread=1.2)
    y = p.rand.uniform(12, 27, 60000)
    x = p.rand.uniform(-0.75, 0.75, 60000) * y
    keep = bank(x, y) > 0.12
    green = p.plain("grass", (0.06, 0.105, 0.03), rough=0.6, vary=0.4, scale=0.6, through=0.35)
    grass(p, "grass", green, bank, (x[keep], y[keep]), 0.42)
    y = p.rand.uniform(12, 24, 7000)
    x = p.rand.uniform(-0.75, 0.75, 7000) * y
    keep = (bank(x, y) > 0.1) & (p.rand.uniform(0, 1, 7000) < 0.08 + 0.5 * smooth(0.25, -0.6, x / y))
    fallen = p.mesh("fallen", [[-0.5, 0, 0.1], [0, -0.35, 0], [0.5, 0, 0.12], [0, 0.35, 0.02]], [[0, 1, 2, 3]], p.plain("petals", (0.8, 0.45, 0.52), scale=1), link=False)
    p.scatter([fallen], list(zip(x[keep], y[keep], bank(x[keep], y[keep]) + p.rand.uniform(0.05, 0.3, keep.sum()))), np.full(keep.sum(), 0.05), 0.4)
    bark = p.plain("bark", (0.05, 0.03, 0.028), scale=14, vary=0.45, bump=0.02)
    left, limbs = p.tree([
        (-0.045, 1.05, 1.5, 0.66, 0.15, 0), (-0.03, 0.42, 0.9, 0.15, 0.075, 2), (-0.03, 0.5, 0.42, 0.16, 0.06, 2),
        (-0.05, 0.14, 0.02, 0.25, 0.06, 3), (-0.04, 0.3, -0.1, 0.12, 0.045, 2)], 7.5, bark, seed=5)
    right, twigs = p.tree([
        (1.06, -0.06, 3.5, 0.27, 0.075, 3), (1.05, 0.1, 3.42, 0.17, 0.05, 2), (1.05, -0.05, 3.25, 0.4, 0.055, 2)], 7.5, bark, seed=9)
    flowers = blossom(p)
    p.near = {"left": [limbs] + bloom(p, flowers, left), "right": [twigs] + bloom(p, flowers, right)}
    return p


def crown(p, mat, seed):
    """A round tree from far away, one meter high: a cloud of small leaves."""
    r = np.random.default_rng(seed)
    n = 2600
    lumps = r.normal(0, 0.3, (9, 3)) * (1, 1, 0.55) + (0, 0, 0.62)
    c = lumps[r.integers(9, size=n)]
    d = r.normal(0, 1, (n, 3))
    c = c + d / np.linalg.norm(d, axis=1)[:, None] * r.uniform(0.14, 0.27, n)[:, None]
    v = (c[:, None] + r.normal(0, 0.035, (n, 3, 3))).reshape(-1, 3)
    return p.mesh("crown", v, np.arange(3 * n).reshape(-1, 3), mat, soft=False, link=False)


def blossom(p):
    """Sprays of open flowers and buds, each about 14 cm across."""
    def petal(n):
        chance = n.add("ShaderNodeObjectInfo", 5)
        where = n.add("ShaderNodeAttribute", 2, _attribute_name="paint")
        pale = n.blend(chance, (0.95, 0.72, 0.78), (0.98, 0.9, 0.915))
        paint = n.blend(where, (0.72, 0.16, 0.28), pale)
        body = n.add("ShaderNodeBsdfDiffuse", Color=paint)
        lit = n.add("ShaderNodeBsdfTranslucent", Color=paint)
        return n.add("ShaderNodeMixShader", i0=0.6, i1=body, i2=lit)

    mat = p.material("petal", petal, air=False)
    shapes = []
    for seed in range(6):
        r = np.random.default_rng(seed)
        verts, faces, paint = [], [], []
        for _ in range(15):
            middle = r.normal(0, 1, 3)
            middle *= 0.075 * r.uniform(0.6, 1.1) / np.linalg.norm(middle)
            face = middle / np.linalg.norm(middle) + r.normal(0, 0.35, 3)
            face /= np.linalg.norm(face)
            a = np.cross(face, r.normal(0, 1, 3))
            a /= np.linalg.norm(a)
            b = np.cross(face, a)
            size, cup = r.uniform(0.02, 0.027), r.uniform(0.15, 0.7)
            for k in range(5):
                t = k * 1.2566 + r.normal(0, 0.06)
                out, side = a * math.cos(t) + b * math.sin(t), b * math.cos(t) - a * math.sin(t)
                start = len(verts)
                for u, w in [(0, 0), (0.45, 0.4), (0.85, 0.43), (1.02, 0.16), (0.92, 0), (1.02, -0.16), (0.85, -0.43), (0.45, -0.4)]:
                    verts.append(middle + size * (out * u + side * w + face * cup * u * u))
                    paint.append(min(1, 0.12 + u * 1.5))
                faces += [[start, start + i, start + i + 1] for i in range(1, 7)]
        shapes.append(p.mesh("spray", verts, faces, mat, link=False, colors=paint))
    return shapes


def bloom(p, shapes, tips):
    points = []
    for at, _ in tips:
        for _ in range(p.rand.integers(1, 4)):
            points.append(at + p.rand.normal(0, 0.06, 3))
    return p.scatter(shapes, points, p.rand.uniform(0.75, 1.35, len(points)), 1.5)


def torii(p, red, black):
    x, y, h = 0.138 * 1.2 * 78, 78, 6.4
    for k in (-1, 1):
        p.tube([(x + k * 2.45, y, -1), (x + k * 2.1, y, h * 0.9)], [0.33, 0.27], red, 20)
        p.tube([(x + k * 2.48, y, -0.4), (x + k * 2.44, y, 0.7)], [0.42, 0.41], black, 20)
        for dy in (-1.5, 1.5):
            p.tube([(x + k * 2.45, y + dy, -1), (x + k * 2.4, y + dy, 2.2)], [0.17, 0.15], red, 14)
    p.box(x, y, h * 0.66, 5.9, 0.3, 0.42, red)
    p.box(x, y, h * 0.7, 0.42, 0.24, h * 0.17, red)
    for z, wide, thick, mat, half in ((0.86, 0.36, 0.42, red, 3.45), (0.93, 0.5, 0.3, black, 3.8)):
        u = np.linspace(-1, 1, 25)
        verts, faces = [], []
        for a in u:
            lift = h * z + 0.42 * abs(a) ** 2.6
            verts += [(x + a * half, y + s * wide, lift + t * thick) for s in (-1, 1) for t in (0, 1)]
        for i in range(24):
            o = 4 * i
            faces += [[o + a, o + b, o + b + 4, o + a + 4] for a, b in ((0, 1), (1, 3), (3, 2), (2, 0))]
        faces += [[0, 1, 3, 2], [96, 98, 99, 97]]
        p.mesh("beam", verts, faces, mat, soft=False)


def coast():
    p = Place("coast", seed=21, air=11000, height=1500, mist=0.5, mist_top=45, mist_from=(900, 4000))
    p.camera.location.z = 4.2

    def isles(x, y):
        z = np.full_like(x, -40.0)
        for cx, cy, wide, high, s in [(-3300, 6800, 1500, 560, 1), (-1500, 10500, 1500, 520, 2), (3900, 9000, 1900, 640, 3), (6300, 7200, 1300, 760, 4), (900, 15000, 1700, 420, 5)]:
            d = np.hypot((x - cx) / wide, (y - cy) / 900)
            z = np.maximum(z, high * (1 - d**1.25) * (0.8 + 0.3 * fbm(x / 700, y / 700, 7, s, 0.5, 0.3)))
        return z

    woods = p.material("woods", lambda n: forest_paint(n, (0.014, 0.035, 0.025), (0.06, 0.085, 0.045)))
    p.land("isles", isles, 5200, 16500, woods, 1000, 500)

    # The headland that shelters the harbor, on the left, and a low one at right.
    def head(x, y):
        a = 105 * smooth(-150, -560, x + 0.12 * (y - 700)) * smooth(330, 640, y) * smooth(1700, 900, y)
        b = 46 * smooth(470, 690, x - 0.1 * (y - 1000)) * smooth(760, 940, y) * smooth(1500, 1150, y)
        z = (a + b) * (0.82 + 0.4 * fbm(x / 170, y / 170, 7, 31, 0.5, 0.2))
        flat = 3.2 * np.maximum(smooth(-120, -180, x + 0.12 * (y - 700)) * smooth(380, 450, y), smooth(400, 440, x - 0.1 * (y - 1000)) * smooth(700, 760, y))
        return np.where(np.maximum(z, flat) > 0.2, np.maximum(z, flat), -3)

    def ground(n):
        up = n.add("ShaderNodeSeparateXYZ", 2, i0=n.add("ShaderNodeNewGeometry", 1))
        geo = n.add("ShaderNodeNewGeometry", 0)
        spots = n.add("ShaderNodeTexNoise", 0, Vector=geo, Scale=0.09, Detail=8.0)
        green = n.ramp(spots, (0.35, (0.02, 0.045, 0.018)), (0.7, (0.09, 0.11, 0.05)))
        stone = n.ramp(spots, (0.3, (0.07, 0.065, 0.06)), (0.7, (0.24, 0.22, 0.19)))
        steep = n.ramp(n.math("ADD", up, n.math("MULTIPLY", n.math("SUBTRACT", spots, 0.5), 0.3)), (0.72, (0, 0, 0)), (0.86, (1, 1, 1)))
        bump = n.add("ShaderNodeBump", Height=spots, Strength=0.8, Distance=3.0)
        return n.add("ShaderNodeBsdfPrincipled", Base_Color=n.blend(steep, stone, green), Roughness=0.9, Normal=bump)

    p.land("head", head, 330, 1800, p.material("ground", ground), 1000, 560)
    leaf = p.plain("crown", (0.03, 0.055, 0.022), scale=0.5, vary=0.45, through=0.15)
    crowns = [crown(p, leaf, i) for i in range(4)]
    y = p.rand.uniform(420, 1400, 14000)
    x = p.rand.uniform(-0.75, 0.75, 14000) * y
    z = head(x, y)
    keep = (z > 9) & (fbm(x / 90, y / 90, 3, 50) > p.rand.uniform(-0.5, 0.3, 14000))
    p.scatter(crowns, list(zip(x[keep], y[keep], z[keep] - 1)), p.rand.uniform(6, 13, keep.sum()))
    # Houses up the hill, with lit windows.
    walls = [p.plain(f"wall{i}", c, scale=0.6, vary=0.15) for i, c in enumerate([(0.55, 0.5, 0.43), (0.6, 0.57, 0.52), (0.33, 0.22, 0.16), (0.42, 0.44, 0.45)])]
    tiles = [p.plain("slate", (0.06, 0.07, 0.09), scale=0.8), p.plain("tile", (0.16, 0.06, 0.04), scale=0.8)]
    lamp = p.lamp("window", (1, 0.6, 0.27), 6)
    placed = []
    while len(placed) < 62:
        y = p.rand.uniform(440, 980)
        x = -p.rand.uniform(0.17, 0.66) * y
        z = float(head(np.array(x), np.array(y)))
        if 1 < z < 62 and all(math.hypot((x - a) * 1.0, (y - b) * 0.45) > 13 for a, b in placed):
            placed.append((x, y))
            w = p.rand.uniform(8, 13)
            cabin(p, x, y, z - 1.5, w, 8, p.rand.uniform(5.5, 8.5), walls[p.rand.integers(4)], tiles[p.rand.integers(2)], lamp)
    # The mole: a stone wall into the sea, with lanterns on it.
    stone = p.plain("stone", (0.2, 0.19, 0.18), scale=0.4, bump=0.3)
    flame = p.lamp("lantern", (1, 0.5, 0.16), 60)
    p.box(-62, 455, -2, 150, 9, 5.2, stone)
    dark = p.plain("iron", (0.03, 0.03, 0.035))
    ball = lambda x, y, z, r: p.tube([(x, y, z - r), (x, y, z - 0.6 * r), (x, y, z), (x, y, z + 0.6 * r), (x, y, z + r)], [0.05 * r, 0.8 * r, r, 0.8 * r, 0.05 * r], flame, 12)
    for x in np.linspace(-128, 10, 8):
        p.box(x, 452, 3, 0.35, 0.35, 5, dark)
        ball(x, 451.4, 8.2, 0.85)
    for x in np.linspace(-300, -150, 9):
        y = 470 + 0.02 * x
        ball(x, y - 6, 7.5 + 0.8 * math.sin(x), 0.7)
    # A lighthouse on the right.
    x, y = 640, 960
    z = float(head(np.array(float(x)), np.array(float(y))))
    p.tube([(x, y, z - 4), (x, y, z + 22)], [4.2, 2.7], p.plain("white", (0.75, 0.74, 0.7), scale=0.5, vary=0.08), 24)
    p.tube([(x, y, z + 22), (x, y, z + 23)], [3.6, 3.6], dark, 24)
    p.tube([(x, y, z + 23), (x, y, z + 26)], [1.8, 1.8], p.lamp("light", (1, 0.75, 0.42), 45), 16)
    p.tube([(x, y, z + 26), (x, y, z + 28.5)], [2.5, 0.1], tiles[1], 24)
    # Boats at their moorings.
    hull = [p.plain("hull", (0.5, 0.49, 0.46), rough=0.4, vary=0.1), p.plain("blue", (0.03, 0.09, 0.16), rough=0.4, vary=0.1)]
    for i, (x, y, long, turn) in enumerate([(-58, 150, 9, 0.3), (-92, 215, 10, -0.4), (-30, 260, 9, 0.8), (62, 235, 11, 2.7), (118, 330, 12, 0.2), (-150, 340, 11, 1.1), (24, 390, 10, 0.4)]):
        boat(p, x, y, long, turn, hull[i % 2], dark, ball if i % 3 == 0 else None)
    p.water(4, 40000, wave=0.075, size=1.9, tint=(0.006, 0.04, 0.052), stretch=2.6, rough=0.04)

    # Wet sand, foam and dune grass in front.
    def beach(x, y):
        edge = 23 + 0.28 * x + 2.6 * noise(x / 11, x * 0 + 4, 3)[0] + 0.7 * noise(x / 2.6, x * 0 + 8, 4)[0]
        lie = edge - y
        return 0.047 * lie + 0.02 * fbm(x / 2, y / 1.2, 5, 5) + 0.5 * smooth(7, 15, lie) * (0.7 + 0.5 * noise(x / 3, y / 3, 12)[0])

    def sand(n):
        geo = n.add("ShaderNodeNewGeometry", 0)
        z = n.add("ShaderNodeSeparateXYZ", 2, i0=geo)
        grain = n.add("ShaderNodeTexNoise", 0, Vector=geo, Scale=9.0, Detail=9.0)
        web = n.add("ShaderNodeTexNoise", 0, Vector=n.add("ShaderNodeMapping", Vector=geo, Scale=(1.0, 2.6, 1.0)), Scale=1.5, Detail=8.0, Distortion=1.2)
        wet = n.ramp(z, (0.1, (0, 0, 0)), (0.34, (1, 1, 1)))
        tone = n.blend(wet, (0.13, 0.1, 0.075), (0.43, 0.35, 0.26))
        tone = n.blend(n.math("MULTIPLY", grain, 0.5), tone, (0.2, 0.16, 0.12))
        # The last wave leaves a line of foam.
        near = n.math("ABSOLUTE", n.math("SUBTRACT", n.math("ADD", z, n.math("MULTIPLY", n.math("SUBTRACT", web, 0.5), 0.16)), 0.035))
        foam = n.ramp(near, (0.006, (1, 1, 1)), (0.03, (0, 0, 0)))
        bump = n.add("ShaderNodeBump", Height=grain, Strength=0.25, Distance=0.03)
        rough = n.math("ADD", 0.12, n.math("MULTIPLY", wet, 0.75))
        return n.add("ShaderNodeBsdfPrincipled", Base_Color=n.blend(foam, tone, (0.86, 0.88, 0.88)), Roughness=rough, Normal=bump)

    p.land("beach", beach, 7, 60, p.material("sand", sand), 900, 560, spread=1.2)
    straw = p.plain("straw", (0.2, 0.19, 0.09), rough=0.7, vary=0.4, scale=0.8, through=0.35)
    y = p.rand.uniform(11, 20, 5000)
    x = p.rand.uniform(0.18, 0.8, 5000) * y
    keep = (beach(x, y) > 0.75) & (fbm(x / 2, y / 2, 3, 70) > -0.1)
    grass(p, "dune", straw, beach, (x[keep], y[keep]), 0.95, 30, 0.007)
    # A pine above, whose needles stand in tufts.
    bark = p.plain("bark", (0.06, 0.038, 0.028), scale=12, vary=0.45, bump=0.02)
    left, limbs = p.tree([(-0.05, 0.11, 0.0, 0.25, 0.07, 2), (-0.05, -0.03, -0.1, 0.34, 0.06, 2)], 7.5, bark, seed=3)
    tufts = needles(p)
    points = [(at + p.rand.normal(0, 0.03, 3), way) for at, way in left if p.rand.uniform() < 0.42]
    crown_ = p.scatter(tufts, [a for a, _ in points], p.rand.uniform(0.8, 1.3, len(points)), 0.45)
    y = p.rand.uniform(6.4, 7.6, 60)
    x = p.rand.uniform(3.05, 4.7, 60) / 7 * y
    p.near = {"left": [limbs] + crown_, "right": grass(p, "reed", straw, lambda a, b: a * 0 + 2.15 + 0.25 * (a - 3.6), (x, y), 1.25, 26, 0.006)}
    return p


def needles(p):
    mat = p.plain("pine", (0.06, 0.13, 0.045), rough=0.55, vary=0.45, scale=4, through=0.2)
    shapes = []
    for seed in range(5):
        r = np.random.default_rng(seed)
        n = 130
        way = r.normal(0, 1, (n, 3)) * (1, 1, 0.55) + (0, 0, 0.65)
        way /= np.linalg.norm(way, axis=1)[:, None]
        root = r.normal(0, 0.022, (n, 3))
        side = np.cross(way, r.normal(0, 1, (n, 3)))
        side *= 0.0022 / np.linalg.norm(side, axis=1)[:, None]
        tip = root + way * r.uniform(0.1, 0.17, n)[:, None]
        shapes.append(p.mesh("tuft", np.stack([root - side, tip, root + side], 1).reshape(-1, 3), np.arange(3 * n).reshape(-1, 3), mat, soft=False, link=False))
    return shapes


def boat(p, x, y, long, turn, paint, dark, light):
    """A small fishing boat with a cabin and a mast."""
    c, s = math.cos(turn), math.sin(turn)
    to = lambda a, b, z: (x + c * a - s * b, y + s * a + c * b, z)
    verts, faces = [], []
    n = 14
    for i in range(n + 1):
        t = i / n * 2 - 1
        wide = 0.17 * long * (1 - max(0, t) ** 2.6) * (1 - 0.25 * max(0, -t) ** 3)
        top = 0.105 * long + 0.07 * long * max(0, t) ** 2
        for b, z in ((-wide, top), (-wide * 0.72, -0.05), (0, -0.4), (wide * 0.72, -0.05), (wide, top), (wide * 0.9, top - 0.12), (-wide * 0.9, top - 0.12)):
            verts.append(to(t * long / 2, b, z))
    for i in range(n):
        for k in range(7):
            a, b = 7 * i + k, 7 * i + (k + 1) % 7
            faces.append([a, b, b + 7, a + 7])
    p.mesh("hull", verts, faces, paint)
    p.box(*to(-0.12 * long, 0, 0.08 * long), 0.24 * long, 0.19 * long, 0.16 * long, paint, turn)
    p.box(*to(-0.12 * long, 0, 0.24 * long), 0.28 * long, 0.23 * long, 0.015 * long, dark, turn)
    mast = to(0.06 * long, 0, 0.08 * long)
    p.tube([mast, (mast[0], mast[1], 0.68 * long)], [0.07, 0.04], dark, 8)
    if light:
        light(mast[0], mast[1], 0.6 * long, 0.24)


def bamboo():
    p = Place("bamboo", seed=31, warm=0.12, air=34, height=30, mist=0.55, mist_top=1.3, mist_from=(5, 40))
    p.camera.location.z = 1.55
    p.side = {"dawn": 40, "day": 58, "golden": 34, "dusk": 40, "night": 30}
    r = p.rand

    def culm(n):
        geo = n.add("ShaderNodeTexCoord", 3)
        z = n.add("ShaderNodeSeparateXYZ", 2, i0=geo)
        chance = n.add("ShaderNodeObjectInfo", 5)
        ring = n.math("FRACT", n.math("DIVIDE", z, 0.36))
        band = n.ramp(ring, (0.0, (0.5, 0.5, 0.4)), (0.035, (0.1, 0.1, 0.06)), (0.06, (1, 1, 1)), (0.9, (0.86, 0.86, 0.86)), (1.0, (0.7, 0.72, 0.6)))
        streak = n.add("ShaderNodeTexNoise", 0, Vector=n.add("ShaderNodeMapping", Vector=geo, Scale=(40, 40, 1.2)), Scale=1.0, Detail=4.0)
        green = n.blend(chance, (0.07, 0.15, 0.035), (0.19, 0.23, 0.06))
        green = n.blend(n.math("MULTIPLY", streak, 0.6), green, (0.05, 0.085, 0.03))
        paint = n.add("ShaderNodeVectorMath", 0, _operation="MULTIPLY", i0=green, i1=band)
        return n.add("ShaderNodeBsdfPrincipled", Base_Color=paint, Roughness=0.38)

    def blade(n):
        chance = n.add("ShaderNodeObjectInfo", 5)
        green = n.blend(chance, (0.06, 0.13, 0.025), (0.17, 0.22, 0.05))
        body = n.add("ShaderNodeBsdfPrincipled", Base_Color=green, Roughness=0.5)
        lit = n.add("ShaderNodeBsdfTranslucent", Color=n.blend(chance, (0.18, 0.34, 0.05), (0.4, 0.46, 0.1)))
        return n.add("ShaderNodeMixShader", i0=0.5, i1=body, i2=lit)

    mats = [p.material("culm", culm), p.material("blade", blade)]
    shapes = [stalk(p, mats, i) for i in range(7)]
    path = lambda y: 0.5 * np.sin(y / 11) + 0.018 * y
    spots = []
    for _ in range(9000):
        y = r.uniform(3.2, 78)
        x = r.uniform(-0.85, 0.85) * y + path(y) * 0.5
        gap = 1.75 + 0.012 * y
        if abs(x - path(y)) < gap or r.uniform() > 0.42 + 0.3 * noise(np.array(x / 5), np.array(y / 5), 6)[0]:
            continue
        if all((x - a) ** 2 + (y - b) ** 2 > 0.2 for a, b, _ in spots[-900:]):
            spots.append((x, y, -0.1))
        if len(spots) > 2100:
            break
    p.scatter(shapes, spots, r.uniform(0.85, 1.2, len(spots)), 0.028)

    def floor(x, y):
        off = np.abs(x - path(y))
        return 0.16 * smooth(1.25, 1.9, off) + 0.03 * fbm(x * 1.5, y * 1.5, 5, 4) + 0.12 * smooth(2, 6, off) * noise(x / 2, y / 2, 3)[0]

    def litter(n):
        geo = n.add("ShaderNodeNewGeometry", 0)
        spots = n.add("ShaderNodeTexNoise", 0, Vector=geo, Scale=5.0, Detail=10.0)
        worn = n.add("ShaderNodeAttribute", 2, _attribute_name="paint")
        earth = n.ramp(spots, (0.3, (0.09, 0.075, 0.055)), (0.7, (0.24, 0.205, 0.15)))
        leafy = n.ramp(spots, (0.3, (0.03, 0.035, 0.014)), (0.7, (0.13, 0.11, 0.045)))
        bump = n.add("ShaderNodeBump", Height=spots, Strength=0.6, Distance=0.04)
        return n.add("ShaderNodeBsdfPrincipled", Base_Color=n.blend(worn, leafy, earth), Roughness=0.85, Normal=bump)

    p.land("floor", floor, 2, 90, p.material("litter", litter), 800, 700, spread=1.0, paint=lambda x, y, z: smooth(1.5, 1.05, np.abs(x - path(y)) + 0.25 * noise(x * 2, y * 2, 9)[0]))
    # Fallen leaves, more of them beside the path.
    y = np.exp(r.uniform(math.log(3.5), math.log(30), 16000))
    x = path(y) + r.normal(0, 1.9, 16000)
    keep = (np.abs(x - path(y)) > 1.0) | (r.uniform(0, 1, 16000) < 0.16)
    dry = p.plain("dry", (0.3, 0.24, 0.1), scale=2, vary=0.45)
    leaf = p.mesh("leaf", [[-0.5, 0, 0.02], [0, -0.07, 0], [0.5, 0, 0.05], [0, 0.07, 0.01]], [[0, 1, 2, 3]], dry, link=False)
    p.scatter([leaf], list(zip(x[keep], y[keep], floor(x[keep], y[keep]) + 0.012)), np.full(keep.sum(), 0.13), 0.25)
    # Low fences of brushwood, as in Arashiyama.
    twig = p.plain("brush", (0.13, 0.085, 0.05), scale=6, vary=0.5)
    rail = p.plain("rail", (0.2, 0.17, 0.09), scale=5, vary=0.3)
    for k in (-1, 1):
        y = np.arange(3.0, 62, 0.055)
        x = path(y) + k * (1.62 + 0.006 * y)
        verts, faces = [], []
        for a, b in zip(x, y):
            for _ in range(2):
                u, v, h = a + r.normal(0, 0.035), b + r.uniform(-0.03, 0.03), r.uniform(0.72, 0.98)
                o = len(verts)
                verts += [(u - 0.012, v, 0), (u + 0.012, v, 0), (u + r.normal(0, 0.03), v + r.normal(0, 0.05), h), (u, v - 0.02, 0), (u, v + 0.02, 0)]
                faces += [[o, o + 1, o + 2], [o + 3, o + 4, o + 2]]
        p.mesh("fence", verts, faces, twig, soft=False)
        for h in (0.34, 0.7):
            y2 = np.linspace(3, 62, 90)
            p.tube(np.stack([path(y2) + k * (1.57 + 0.006 * y2), y2, y2 * 0 + h], 1), np.full(90, 0.026), rail, 8)
    # Stone lanterns along the way.
    stone = p.plain("stone", (0.22, 0.22, 0.2), scale=7, vary=0.35, bump=0.02)
    flame = p.lamp("lantern", (1, 0.52, 0.18), 40)
    for i, y in enumerate((8.4, 13.5, 21, 32, 46)):
        x = path(y) + (1.26 + 0.004 * y) * (1 if i % 2 == 0 else -1)
        lantern(p, float(x), y, stone, flame)
    near = [stalk(p, mats, 20 + i) for i in range(4)]
    p.near = {
        "left": p.scatter(near, [(-1.62, 2.75, -0.2), (-1.4, 3.3, -0.2), (-2.3, 3.5, -0.2), (-1.95, 3.9, -0.2)], [1.05, 0.95, 1.1, 1], 0.03),
        "right": p.scatter(near, [(1.66, 2.8, -0.2), (1.86, 3.35, -0.2), (2.35, 3.8, -0.2)], [1, 1.1, 0.95], 0.03),
    }
    return p


def stalk(p, mats, seed):
    """One bamboo, 13 meters high, that bends under its own leaves."""
    r = np.random.default_rng(seed)
    tall, wide = r.uniform(12, 14.5), r.uniform(0.042, 0.06)
    t = np.linspace(0, 1, 40)
    a = r.uniform(0, 6.283)
    bend = r.uniform(0.6, 1.9) * t**2.6
    spine = np.stack([bend * math.cos(a), bend * math.sin(a), t * tall], 1)
    verts, faces = p.tube(spine, wide * (1 - 0.82 * t**1.5), sides=14, link=False)
    verts, slots = [verts], [np.zeros(len(faces))]
    faces, count = [faces], len(verts[0])
    leaves = []
    for z in np.arange(0.3, 0.99, 0.036):
        at = np.array([np.interp(z, t, spine[:, i]) for i in range(3)])
        for side in range(3):
            b = r.uniform(0, 6.283)
            long = r.uniform(0.6, 1.5) * (1 - 0.55 * z)
            twig = [at + long * u * np.array([math.cos(b), math.sin(b), 0.75 - 0.75 * u]) for u in np.linspace(0, 1, 6)]
            v, f = p.tube(twig, np.linspace(0.008, 0.002, 6), sides=4, link=False)
            verts.append(v)
            faces.append(f + count)
            slots.append(np.zeros(len(f)))
            count += len(v)
            for _ in range(int(26 * long)):
                u = r.uniform(0.25, 1)
                root = at + long * u * np.array([math.cos(b), math.sin(b), 0.75 - 0.75 * u]) + r.normal(0, 0.09, 3)
                c = b + r.normal(0, 0.9)
                way = np.array([math.cos(c), math.sin(c), r.uniform(-0.95, -0.1)])
                way *= r.uniform(0.11, 0.2) / np.linalg.norm(way)
                flat = np.cross(way, r.normal(0, 0.35, 3) + (0, 0, 1))
                flat *= 0.0125 / np.linalg.norm(flat)
                leaves.append([root, root + way * 0.35 + flat, root + way - (0, 0, 0.02), root + way * 0.35 - flat])
    leaves = np.array(leaves)
    verts.append(leaves.reshape(-1, 3))
    faces.append(np.arange(4 * len(leaves)).reshape(-1, 4) + count)
    slots.append(np.ones(len(leaves)))
    return p.mesh("stalk", np.concatenate(verts), np.concatenate(faces), mats, link=False, slots=np.concatenate(slots))


def lantern(p, x, y, stone, flame):
    parts = [(0, 0.1, 0.19, 0.19), (0.1, 0.72, 0.075, 0.07), (0.72, 0.8, 0.17, 0.17), (0.98, 1.05, 0.23, 0.2), (1.05, 1.17, 0.2, 0.03)]
    for a, b, lower, upper in parts:
        p.tube([(x, y, a), (x, y, a + 0.001), (x, y, b - 0.001), (x, y, b)], [0.001, lower, upper, 0.001], stone, 6)
    p.box(x, y, 0.8, 0.15, 0.15, 0.17, flame)
    for i in (-1, 1):
        for j in (-1, 1):
            p.box(x + i * 0.085, y + j * 0.085, 0.79, 0.035, 0.035, 0.2, stone)


PLACES = {"sakura": sakura, "bamboo": bamboo, "alpine": alpine, "coast": coast}
