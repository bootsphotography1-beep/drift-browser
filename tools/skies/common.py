"""What every place shares: camera, light, air, water, land and trees.

The camera is level. The horizon lies at 0.7 of the picture, where scene.js has it.
Lengths are meters. Sky and sun stay out of the pictures: floe draws those live.
"""

import math
import os
import re
from pathlib import Path

import bpy
import numpy as np
from mathutils import Vector

ROOT = Path(__file__).parent.parent.parent
WIDE, HIGH = 1600, 1001
TAN = 0.6  # half the width of the view, one meter ahead
RISE = 0.7 * 2 * TAN * HIGH / WIDE  # from the horizon to the top of the picture
THREADS = int(os.environ.get("FLOE_THREADS", 22))
LIGHTS = {"dawn": "Dawn", "day": "Afternoon", "golden": "Golden", "dusk": "Dusk", "night": "Night"}
# Elevation, strength and color of the key light. It comes from the right, where
# the sun stands in the evening.
KEYS = {
    "dawn": (13, 1.7, (1, 0.72, 0.56)),
    "day": (42, 2.5, (1, 0.96, 0.88)),
    "golden": (11, 2.5, (1, 0.58, 0.28)),
    "dusk": (5, 0.35, (1, 0.45, 0.42)),
    "night": (38, 0.42, (0.62, 0.75, 1)),
}


# ---------- colors, straight from src/daylight.rs ----------
def rgb(code):
    c = [int(code[i : i + 2], 16) / 255 for i in (0, 2, 4)]
    return tuple(v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4 for v in c)


def mix(a, b, t):
    return tuple(x + (y - x) * t for x, y in zip(a, b))


def codes(place, light):
    """The colors of a phase: five for the sky, then the haze and the shadows."""
    source = (ROOT / "src/daylight.rs").read_text(encoding="utf8")
    phase = LIGHTS[light]
    if place == "sakura":
        part = source.split(f"Phase::{phase} => Look {{")[1].split("disc:")[0]
    else:
        part = source.split(f"(Scene::{place.capitalize()}, Phase::{phase}) =>")[1].split("),\n        (")[0]
    return re.findall(r"0x([0-9a-f]{6})", part)


def palette(place, light):
    found = [rgb(c) for c in codes(place, light)]
    return {"sky": found[:5], "haze": found[5], "deep": found[6]}


# ---------- noise ----------
def _hash(ix, iy, seed):
    n = (ix.astype(np.int64) * 374761393 + iy.astype(np.int64) * 668265263 + seed * 982451653) & 0xFFFFFFFF
    n = ((n ^ (n >> 13)) * 1274126177) & 0xFFFFFFFF
    return ((n ^ (n >> 16)) & 0xFFFFFF) / 0xFFFFFF * 2 - 1


def noise(x, y, seed=0):
    """Smooth value noise from -1 to 1, with its slope."""
    ix, iy = np.floor(x), np.floor(y)
    fx, fy = x - ix, y - iy
    u, v = (f * f * f * (f * (f * 6 - 15) + 10) for f in (fx, fy))
    du, dv = (30 * f * f * (f * (f - 2) + 1) for f in (fx, fy))
    a, b = _hash(ix, iy, seed), _hash(ix + 1, iy, seed)
    c, d = _hash(ix, iy + 1, seed), _hash(ix + 1, iy + 1, seed)
    k = a - b - c + d
    return a + (b - a) * u + (c - a) * v + k * u * v, du * (b - a + k * v), dv * (c - a + k * u)


def fbm(x, y, octaves=8, seed=0, gain=0.5, eroded=0.0):
    """Sum of finer and finer noise. `eroded` leaves steep slopes smooth, as
    water does, so that ridges stay sharp and valleys fill up."""
    total, amp = np.zeros_like(x, dtype=float), 1.0
    sx, sy = np.zeros_like(total), np.zeros_like(total)
    for i in range(octaves):
        n, dx, dy = noise(x, y, seed + i * 17)
        sx, sy = sx + dx * amp, sy + dy * amp
        total += amp * n / (1 + eroded * (sx * sx + sy * sy))
        amp *= gain
        x, y = 1.6 * x - 1.2 * y, 1.2 * x + 1.6 * y
    return total


def ridged(x, y, octaves=8, seed=0, gain=0.5):
    total, amp, last = np.zeros_like(x, dtype=float), 1.0, 1.0
    for i in range(octaves):
        n = (1 - np.abs(noise(x, y, seed + i * 17)[0])) ** 2
        total += amp * n * last
        last, amp = np.clip(n * 1.6, 0, 1), amp * gain
        x, y = 1.6 * x - 1.2 * y, 1.2 * x + 1.6 * y
    return total


def smooth(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


# ---------- nodes ----------
class Nodes:
    """A short way to write down a shader."""

    def __init__(self, tree):
        self.tree = tree
        tree.nodes.clear()

    def add(self, kind, out=0, **sockets):
        node = self.tree.nodes.new(kind)
        for key, value in sockets.items():
            if key.startswith("_"):
                setattr(node, key[1:], value)
                continue
            socket = node.inputs[int(key[1:])] if key[1:].isdigit() else node.inputs[key.replace("_", " ")]
            if isinstance(value, bpy.types.NodeSocket):
                self.tree.links.new(value, socket)
            else:
                if hasattr(socket.default_value, "__len__") and len(socket.default_value) == 4 and len(value) == 3:
                    value = (*value, 1)
                socket.default_value = value
        return node.outputs[out]

    def math(self, op, a, b=0.0, clamp=False):
        return self.add("ShaderNodeMath", _operation=op, _use_clamp=clamp, i0=a, i1=b)

    def ramp(self, fac, *stops):
        node = self.tree.nodes.new("ShaderNodeValToRGB")
        self.tree.links.new(fac, node.inputs[0])
        items = node.color_ramp.elements
        while len(items) < len(stops):
            items.new(0.5)
        for item, (at, color) in zip(items, stops):
            item.position = at
            item.color = (*color, 1) if len(color) == 3 else color
        return node.outputs[0]

    def blend(self, fac, a, b):
        node = self.tree.nodes.new("ShaderNodeMix")
        node.data_type = "RGBA"
        for i, value in ((0, fac), (6, a), (7, b)):
            if isinstance(value, bpy.types.NodeSocket):
                self.tree.links.new(value, node.inputs[i])
            else:
                node.inputs[i].default_value = (*value, 1) if i else value
        return node.outputs[2]


class Place:
    """One landscape. Everything is built once and lit five times."""

    def __init__(self, name, seed=1, air=9000, height=900, mist=0.0, mist_top=25, mist_from=(200, 1500), warm=0.45):
        bpy.ops.wm.read_factory_settings(use_empty=True)
        self.warm = warm  # how much of the horizon is in the haze
        self.name, self.rand = name, np.random.default_rng(seed)
        self.scene = bpy.context.scene
        self.lamps = []  # emission nodes that burn from dusk to dawn
        self._camera()
        self._world()
        self._air(air, height, mist, mist_top, mist_from)
        light = bpy.data.lights.new("key", "SUN")
        light.angle = math.radians(1.2)
        self.key = self.link(bpy.data.objects.new("key", light))

    def link(self, obj):
        self.scene.collection.objects.link(obj)
        return obj

    def _camera(self, high=5.0):
        data = bpy.data.cameras.new("camera")
        data.sensor_width, data.lens = 36, 18 / TAN
        data.shift_y = 0.2 * HIGH / WIDE
        data.clip_start, data.clip_end = 0.05, 80000
        self.camera = self.link(bpy.data.objects.new("camera", data))
        self.camera.location = (0, 0, high)
        self.camera.rotation_euler = (math.pi / 2, 0, 0)
        self.scene.camera = self.camera

    def _world(self):
        world = bpy.data.worlds.new("sky")
        self.scene.world = world
        world.use_nodes = True
        n = Nodes(world.node_tree)
        way = n.add("ShaderNodeTexCoord", 0)
        z = n.add("ShaderNodeSeparateXYZ", 2, i0=way)
        flat = n.math("SQRT", n.math("SUBTRACT", 1.0, n.math("MULTIPLY", z, z)))
        up = n.math("DIVIDE", n.math("DIVIDE", z, n.math("MAXIMUM", flat, 1e-3)), RISE)
        at = n.math("SUBTRACT", 1.0, up, clamp=True)
        self.sky = n.ramp(at, *[(s, (0, 0, 0)) for s in (0, 0.34, 0.62, 0.86, 1)]).node
        self.glow = n.add("ShaderNodeBackground", Color=self.sky.outputs[0], Strength=1.0).node
        out = world.node_tree.nodes.new("ShaderNodeOutputWorld")
        world.node_tree.links.new(self.glow.outputs[0], out.inputs[0])

    def _air(self, reach, height, mist, top, begin):
        """Haze in front of everything, thicker with distance and thin above."""
        tree = bpy.data.node_groups.new("air", "ShaderNodeTree")
        tree.interface.new_socket("Shader", in_out="INPUT", socket_type="NodeSocketShader")
        tree.interface.new_socket("Shader", in_out="OUTPUT", socket_type="NodeSocketShader")
        n = Nodes(tree)
        inside = tree.nodes.new("NodeGroupInput").outputs[0]
        far = n.add("ShaderNodeCameraData", 2)
        place = n.add("ShaderNodeNewGeometry", 0)
        z = n.math("MAXIMUM", n.add("ShaderNodeSeparateXYZ", 2, i0=place), 0.0)
        thin = n.math("EXPONENT", n.math("DIVIDE", z, -float(height)))
        fac = n.math("SUBTRACT", 1.0, n.math("EXPONENT", n.math("DIVIDE", far, -float(reach))))
        fac = n.math("MULTIPLY", fac, n.math("ADD", 0.42, n.math("MULTIPLY", thin, 0.58)))
        if mist:
            wisp = n.add("ShaderNodeTexNoise", 0, Vector=n.add("ShaderNodeMapping", Vector=place, Scale=(0.0016, 0.0009, 0.02)), Scale=1.0, Detail=5.0)
            low = n.math("EXPONENT", n.math("DIVIDE", z, -float(top)))
            low = n.math("MULTIPLY", low, n.ramp(wisp, (0.3, (0.25,) * 3), (0.65, (1,) * 3)))
            span = n.math("DIVIDE", n.math("SUBTRACT", far, float(begin[0])), float(begin[1] - begin[0]), clamp=True)
            low = n.math("MULTIPLY", n.math("MULTIPLY", low, span), mist)
            fac = n.math("SUBTRACT", 1.0, n.math("MULTIPLY", n.math("SUBTRACT", 1.0, fac), n.math("SUBTRACT", 1.0, low)))
        self.haze = n.add("ShaderNodeEmission", Color=(0, 0, 0), Strength=1.0).node
        both = n.add("ShaderNodeMixShader", i0=fac, i1=inside, i2=self.haze.outputs[0])
        out = tree.nodes.new("NodeGroupOutput")
        tree.links.new(both, out.inputs[0])
        self.air = tree

    def material(self, name, build, air=True):
        mat = bpy.data.materials.new(name)
        mat.use_nodes = True
        n = Nodes(mat.node_tree)
        shader = build(n)
        if air:
            group = mat.node_tree.nodes.new("ShaderNodeGroup")
            group.node_tree = self.air
            mat.node_tree.links.new(shader, group.inputs[0])
            shader = group.outputs[0]
        out = mat.node_tree.nodes.new("ShaderNodeOutputMaterial")
        mat.node_tree.links.new(shader, out.inputs[0])
        return mat

    def plain(self, name, color, rough=0.8, vary=0.25, scale=3.0, through=0.0, bump=0.0):
        """A dull surface that is not the same everywhere."""

        def build(n):
            where = n.add("ShaderNodeNewGeometry", 0)
            spots = n.add("ShaderNodeTexNoise", 0, Vector=where, Scale=scale, Detail=6.0)
            chance = n.add("ShaderNodeObjectInfo", 5)
            tone = n.math("ADD", n.math("MULTIPLY", spots, vary * 2), n.math("MULTIPLY", chance, vary))
            tone = n.math("ADD", tone, 1 - vary * 1.5)
            paint = n.add("ShaderNodeVectorMath", 0, _operation="SCALE", i0=color, Scale=tone)
            extra = {}
            if bump:
                extra["Normal"] = n.add("ShaderNodeBump", Height=spots, Strength=0.6, Distance=bump)
            body = n.add("ShaderNodeBsdfPrincipled", Base_Color=paint, Roughness=rough, **extra)
            if not through:
                return body
            lit = n.add("ShaderNodeBsdfTranslucent", Color=paint)
            return n.add("ShaderNodeMixShader", i0=through, i1=body, i2=lit)

        return self.material(name, build)

    def lamp(self, name, color, power, air=True):
        def build(n):
            node = n.add("ShaderNodeEmission", Color=color, Strength=0.0).node
            self.lamps.append((node, power))
            return node.outputs[0]

        return self.material(name, build, air)

    # ---------- shapes ----------
    def mesh(self, name, verts, faces, mat=None, soft=True, link=True, colors=None, slots=None):
        """`faces` is an array of triangles or of quads. With `slots`, `mat` is a
        list and every face says which one it has."""
        verts, faces = np.asarray(verts, np.float32), np.asarray(faces, np.int32)
        mesh = bpy.data.meshes.new(name)
        n, k = faces.shape
        mesh.vertices.add(len(verts))
        mesh.vertices.foreach_set("co", verts.ravel())
        mesh.loops.add(n * k)
        mesh.loops.foreach_set("vertex_index", faces.ravel())
        mesh.polygons.add(n)
        mesh.polygons.foreach_set("loop_start", np.arange(0, n * k, k, dtype=np.int32))
        if soft:
            mesh.polygons.foreach_set("use_smooth", np.ones(n, bool))
        if colors is not None:
            layer = mesh.attributes.new("paint", "FLOAT", "POINT")
            layer.data.foreach_set("value", np.asarray(colors, np.float32))
        mesh.update()
        for one in mat if isinstance(mat, list) else [mat] if mat else []:
            mesh.materials.append(one)
        if slots is not None:
            mesh.polygons.foreach_set("material_index", np.asarray(slots, np.int32))
        obj = bpy.data.objects.new(name, mesh)
        return self.link(obj) if link else obj

    def land(self, name, height, near, far, mat, across=1500, deep=1100, paint=None, spread=0.78):
        """Ground that is as fine as the picture needs it at every distance."""
        y = np.geomspace(near, far, deep)[:, None] * np.ones((1, across))
        x = np.linspace(-spread, spread, across)[None, :] * y
        z = height(x, y)
        index = np.arange(deep * across).reshape(deep, across)
        quads = np.stack([index[:-1, :-1], index[:-1, 1:], index[1:, 1:], index[1:, :-1]], -1).reshape(-1, 4)
        colors = paint(x, y, z).ravel() if paint else None
        return self.mesh(name, np.stack([x, y, z], -1).reshape(-1, 3), quads, mat, colors=colors)

    def scatter(self, shapes, points, sizes, lean=0.04):
        """Many copies of a few shapes. One small square per copy says where it
        stands, how large it is and which way it leans, so even a meadow is only
        a handful of objects."""
        points, sizes = np.asarray(points, float).reshape(-1, 3), np.asarray(sizes, float)
        which = self.rand.integers(len(shapes), size=len(points))
        made = []
        for i, shape in enumerate(shapes):
            at, size = points[which == i], sizes[which == i]
            n = len(at)
            if not n:
                continue
            up = np.stack([*self.rand.normal(0, lean, (2, n)), np.ones(n)], 1)
            up /= np.linalg.norm(up, axis=1)[:, None]
            turn = self.rand.uniform(0, 2 * np.pi, n)
            a = np.stack([np.cos(turn), np.sin(turn), np.zeros(n)], 1)
            a -= up * (a * up).sum(1)[:, None]
            a /= np.linalg.norm(a, axis=1)[:, None]
            b = np.cross(up, a)
            half = size[:, None] / 2
            corners = [at + half * (s * a + t * b) for s, t in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
            stand = self.mesh("stand", np.stack(corners, 1).reshape(-1, 3), np.arange(4 * n).reshape(-1, 4), soft=False)
            stand.instance_type, stand.use_instance_faces_scale = "FACES", True
            stand.show_instancer_for_render = False
            copy = self.link(bpy.data.objects.new(shape.name, shape.data))
            copy.parent = stand
            made += [stand, copy]
        return made

    def box(self, x, y, z, w, d, h, mat, turn=0.0):
        v = np.array([[i, j, k] for k in (0, 1) for j in (-0.5, 0.5) for i in (-0.5, 0.5)]) * (w, d, h)
        c, s = math.cos(turn), math.sin(turn)
        v = v @ np.array([[c, s, 0], [-s, c, 0], [0, 0, 1]]) + (x, y, z)
        f = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]]
        return self.mesh("box", v, f, mat, soft=False)

    def tube(self, points, radii, mat=None, sides=10, link=True, name="tube"):
        """A round limb along a line of points."""
        points, radii = np.asarray(points, float), np.asarray(radii, float)
        along = np.gradient(points, axis=0)
        along /= np.linalg.norm(along, axis=1)[:, None] + 1e-9
        ref = np.array([0.31, 0.9, 0.2])
        a = np.cross(along, ref)
        a /= np.linalg.norm(a, axis=1)[:, None] + 1e-9
        b = np.cross(along, a)
        turn = np.linspace(0, 2 * np.pi, sides, endpoint=False)
        ring = np.cos(turn)[None, :, None] * a[:, None] + np.sin(turn)[None, :, None] * b[:, None]
        verts = (points[:, None] + ring * radii[:, None, None]).reshape(-1, 3)
        i = np.arange((len(points) - 1) * sides).reshape(-1, sides)
        j = np.roll(i, -1, axis=1)
        faces = np.stack([i, j, j + sides, i + sides], -1).reshape(-1, 4)
        return verts, faces if not link else self.mesh(name, verts, faces, mat)

    def fir(self, name, mats, layers=34, seed=0, droop=0.35, wide=0.2, needles=0):
        """A conifer one meter high: whorls of drooping, ragged boughs."""
        r = np.random.default_rng(seed)
        verts, faces = [], []

        def tri(*p):
            faces.append([len(verts), len(verts) + 1, len(verts) + 2])
            verts.extend(p)

        for i in range(layers):
            t = i / (layers - 1)
            z = 0.1 + 0.88 * t**0.92
            reach = wide * (1 - t) ** 0.95 * r.uniform(0.8, 1.15) + 0.003
            for k in range(int(6 + 7 * (1 - t))):
                a = r.uniform(0, 6.283)
                d = np.array([math.cos(a), math.sin(a), 0])
                s = np.array([-d[1], d[0], 0])
                long = reach * r.uniform(0.65, 1.12)
                fall = droop * long * r.uniform(0.7, 1.3)
                for u in np.linspace(0.12, 1, 7):
                    # Twigs to both sides, shorter towards the tip.
                    at = d * long * u + np.array([0, 0, z - fall * u**1.6 + 0.012 * (1 - u)])
                    twig = 0.34 * long * (1.12 - u) + 0.002 + 0.004 * (1 - t)
                    for side in (-1, 1):
                        tip = at + s * side * twig + d * twig * 0.75 - np.array([0, 0, twig * r.uniform(0.15, 0.5)])
                        for w in r.uniform(0, 1, needles):
                            root = at + (tip - at) * w
                            way = (tip - at) / twig * 0.7 + r.normal(0, 0.45, 3)
                            wide_by = np.cross(way, d + 0.1) * 0.0005
                            tri(root - wide_by, root + way * 0.0075 * (1.1 - 0.7 * t), root + wide_by)
                        if needles:
                            thin = d * 0.0012
                            tri(at - thin, tip, at + thin)
                            continue
                        tri(at - d * long * 0.09, tip, at + d * long * 0.09)
        tri([-0.0025, 0, 0.9], [0, 0, 1.03], [0.0025, 0, 0.9])
        return self.mesh(name, verts, faces, mats[0], soft=False, link=False)

    def at(self, u, v, depth):
        """The point that lies at (u, v) of the picture, this far away."""
        return np.array([(u - 0.5) * 2 * TAN * depth, depth, self.camera.location.z + (0.7 - v) * RISE / 0.7 * depth])

    def tree(self, limbs, depth, bark, rough=0.34, deep=3, seed=0):
        """Limbs that bend, taper and split, given as (u, v, angle, length, width,
        generations) in the picture. Returns where twigs end and which way."""
        r = np.random.default_rng(seed)
        tips, verts, faces, count = [], [], [], 0
        span = 2 * TAN * depth

        def limb(at, way, long, wide, deep):
            nonlocal count
            n = 9
            points, radii = [at], [wide]
            for i in range(n):
                way = way + r.normal(0, rough * 0.45, 3) * (1, 1.3, 1)
                way /= np.linalg.norm(way)
                at = at + way * long / n
                points.append(at)
                radii.append(wide * (1 - (0.45 if deep else 0.75) * (i + 1) / n))
                if deep < 2 or i > n - 4:
                    tips.append((at, way))
                if deep and i > 0:
                    for _ in range(r.integers(1, 3)):
                        side = way + r.normal(0, 0.75, 3)
                        limb(at, side / np.linalg.norm(side), long * r.uniform(0.32, 0.6), radii[-1] * r.uniform(0.35, 0.6), deep - 1)
            v, f = self.tube(points, radii, sides=12 if deep > 1 else 6, link=False)
            verts.append(v)
            faces.append(f + count)
            count += len(v)

        for u, v, angle, long, wide, deep in limbs:
            limb(self.at(u, v, depth), np.array([math.cos(angle), r.uniform(-0.15, 0.15), -math.sin(angle)]), long * span, wide, deep)
        return tips, self.mesh("limbs", np.concatenate(verts), np.concatenate(faces), bark)

    def only(self, objects):
        """Render nothing but these: a layer that stands close enough to move."""
        keep = {o.name for o in objects}
        for o in self.scene.collection.objects:
            o.hide_render = o.name not in keep and o.type == "MESH"

    def water(self, near, far, wave=0.06, size=1.0, tint=(0.01, 0.03, 0.04), rough=0.03, stretch=3.0, half=60000):
        def build(n):
            where = n.add("ShaderNodeNewGeometry", 0)
            long = n.add("ShaderNodeMapping", Vector=where, Scale=(1 / stretch, 1, 1))
            fine = n.add("ShaderNodeTexNoise", 0, Vector=long, Scale=1.1 / size, Detail=4.0)
            broad = n.add("ShaderNodeTexNoise", 0, Vector=long, Scale=0.16 / size, Detail=3.0)
            # Ripples nobody can tell apart far away only make noise there.
            calm = n.math("EXPONENT", n.math("DIVIDE", n.add("ShaderNodeCameraData", 2), -260.0 * size))
            first = n.add("ShaderNodeBump", Height=broad, Strength=0.5, Distance=wave * 5)
            bump = n.add("ShaderNodeBump", Height=fine, Strength=n.math("ADD", 0.12, n.math("MULTIPLY", calm, 0.88)), Distance=wave, Normal=first)
            return n.add("ShaderNodeBsdfPrincipled", Base_Color=tint, Roughness=rough, IOR=1.33, Normal=bump)

        mat = self.material("water", build)
        rows = np.geomspace(near, far, 40)
        verts = np.array([[x * half, y, 0] for y in rows for x in (-1, 1)])
        faces = [[2 * i, 2 * i + 1, 2 * i + 3, 2 * i + 2] for i in range(39)]
        return self.mesh("water", verts, faces, mat)

    # ---------- the picture ----------
    side = 74  # degrees to the right of the view, or a dictionary by light

    def light(self, light):
        p = palette(self.name, light)
        for item, color in zip(self.sky.color_ramp.elements, p["sky"]):
            item.color = (*color, 1)
        self.haze.inputs[0].default_value = (*mix(p["haze"], p["sky"][4], self.warm), 1)
        up, power, color = KEYS[light]
        side = self.side[light] if isinstance(self.side, dict) else self.side
        a, e = math.radians(side), math.radians(up)
        to = (math.sin(a) * math.cos(e), math.cos(a) * math.cos(e), math.sin(e))
        self.key.rotation_euler = Vector(to).to_track_quat("Z", "Y").to_euler()
        self.key.data.energy, self.key.data.color = power, color
        burn = {"dawn": 0.25, "day": 0.0, "golden": 0.35, "dusk": 1.0, "night": 1.0}[light]
        for node, strength in self.lamps:
            node.inputs[1].default_value = strength * burn
        return p

    def render(self, path, wide=800, samples=32, region=None):
        s = self.scene
        s.render.engine = "CYCLES"
        s.cycles.device = "CPU"
        s.render.threads_mode, s.render.threads = "FIXED", THREADS
        s.cycles.samples = samples
        s.cycles.use_adaptive_sampling = True
        s.cycles.adaptive_threshold = 0.02
        s.cycles.use_denoising = True
        s.cycles.max_bounces, s.cycles.diffuse_bounces, s.cycles.glossy_bounces = 6, 3, 3
        s.cycles.transparent_max_bounces = 12
        s.cycles.sample_clamp_indirect = 4
        s.render.film_transparent = True
        s.render.use_persistent_data = True
        s.render.resolution_x, s.render.resolution_y = wide, round(wide * HIGH / WIDE)
        s.render.resolution_percentage = 100
        s.view_settings.view_transform = "Khronos PBR Neutral"
        s.render.image_settings.file_format = "PNG"
        s.render.image_settings.color_mode = "RGBA"
        if region:
            s.render.use_border = s.render.use_crop_to_border = True
            x, y, r, b = region
            s.render.border_min_x, s.render.border_max_x = x, r
            s.render.border_min_y, s.render.border_max_y = 1 - b, 1 - y
        s.render.filepath = str(path)
        bpy.ops.render.render(write_still=True)
