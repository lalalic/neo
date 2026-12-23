"""Optional likeness: photo-measured face paint, kept surface detail, real fur.

Everything here is driven by a small `look.json` in the engine's own space
(height 1, feet on 0, front is -Y, the toy's left is +X), so one description
works for any re-generation of the same toy.

    {"fur": {"length": 0.045, "strands": 100000},
     "zones": [{"at": [x, y, z], "r": [rx, ry, rz], "fur": 0.0, "light": true}],
     "colour_is_bare": 0.35,
     "swell": [{"at": [x, y, z], "r": 0.2, "scale": 1.25}],
     "smooth": [{"at": [x, y, z], "r": [rx, ry, rz]}],
     "clear": {"at": [x, y, z], "r": [rx, ry, rz], "colour": [r, g, b]},
     "paint": [{"line": [[x, z], ...], "width": [w0, w1], "colour": [r, g, b], "mirror": true},
               {"area": [[x, z], ...], "round": 0.01, "colour": [r, g, b]}],
     "metal": {"at": [x, y, z], "r": [rx, ry, rz]},
     "beads": {"at": [x, z], "r": 0.015}}
"""
import bmesh
import bpy
import numpy as np
from mathutils import Vector, kdtree
from mathutils.bvhtree import BVHTree

import common

PELT = 0.95          # roughness that marks fur; the app turns mirror light off for it


def inside(zone, p):
    """<1 inside the zone's ellipsoid (or box), growing outwards."""
    q = np.abs(p - np.array(zone["at"])) / np.maximum(np.broadcast_to(np.array(zone["r"], float), 3), 1e-6)
    return q.max(1) if zone.get("box") else np.linalg.norm(q, axis=1)


def saturation(rgb):
    top = rgb.max(1)
    return (top - rgb.min(1)) / np.maximum(top, 0.03)


_maps = {}


def mapped(look, p):
    """(distance to the nearest bare part, glossy?) from the pictures in which
    these points are really seen. See observe.py."""
    path = look["map"]
    if path not in _maps:
        with np.load(path) as z:
            _maps[path] = {k: z[k] for k in z.files}
    m = _maps[path]
    scale, grid = float(m["scale"]), m["points"].shape[1]
    best, room, gloss = np.full(len(p), np.inf), np.full(len(p), 9.0), np.zeros(len(p), bool)
    for v, across in enumerate((p[:, 0], p[:, 1], -p[:, 0], -p[:, 1])):
        x = np.clip((across / scale + 0.5) * grid, 0, grid - 1).astype(int)
        y = np.clip((0.5 - (p[:, 2] - 0.5) / scale) * grid, 0, grid - 1).astype(int)
        off = np.linalg.norm(np.nan_to_num(m["points"][v][y, x], nan=9.0) - p, axis=1)
        k = off < best
        best[k], room[k], gloss[k] = off[k], m["room"][v][y, x][k], m["gloss"][v][y, x][k] & (off[k] < 0.03)
    return room, gloss


def fur_length(look, p, rgb):
    """Strand length at each point; 0 is bare."""
    fur = look.get("fur")
    if not fur:
        return np.zeros(len(p))
    out = np.full(len(p), float(fur["length"]))
    lum = rgb @ [0.2126, 0.7152, 0.0722]
    out[lum < 0.22] *= fur.get("dark", 0.8)
    for z in look.get("zones", []):
        d = inside(z, p)
        hit = d < 1
        if z.get("light"):
            hit &= lum > 0.22
        edge = common.smooth(1.0, 1.0 + z.get("soft", 0.12), d)
        near = (d >= 1) & (d < 1.3) & ((lum > 0.22) | (not z.get("light")))
        out[hit] = np.minimum(out[hit], z["fur"])
        out[near] = np.minimum(out[near], z["fur"] + (out[near] - z["fur"]) * edge[near])
    if look.get("map"):
        room = mapped(look, p)[0]
        # Hair near an eye or a bow is cut short enough not to cover it.
        out = np.where(room < 0.003, 0, np.minimum(out, 0.3 * out + 0.75 * room))
    if look.get("colour_is_bare"):
        out[(saturation(rgb) > look["colour_is_bare"]) & (lum > 0.08)] = 0
    for shape in strokes(look):
        d = shape_distance(shape, p[:, [0, 2]])
        out = np.where(p[:, 1] < 0, out * common.smooth(0.000, 0.007, d), out)
    out[p[:, 2] < 0.02] = 0
    return out


def strokes(look):
    for s in look.get("paint", []):
        yield s
        if s.get("mirror"):
            key = "line" if "line" in s else "area"
            yield {**s, key: [[-x, z] for x, z in s[key]]}


def shape_distance(shape, q):
    """Signed distance on the front plane; negative is painted."""
    if "line" in shape:
        line = np.array(shape["line"], float)
        w = np.interp(np.linspace(0, 1, len(line)), np.linspace(0, 1, len(np.atleast_1d(shape["width"]))),
                      np.atleast_1d(shape["width"]))
        best = np.full(len(q), np.inf)
        for a, b, wa, wb in zip(line, line[1:], w, w[1:]):
            t = np.clip((q - a) @ (b - a) / max((b - a) @ (b - a), 1e-12), 0, 1)
            best = np.minimum(best, np.linalg.norm(q - a - t[:, None] * (b - a), axis=1) - (wa + (wb - wa) * t) / 2)
        return best
    poly = np.array(shape["area"], float)
    nxt = np.roll(poly, -1, 0)
    best, odd = np.full(len(q), np.inf), np.zeros(len(q), bool)
    for a, b in zip(poly, nxt):
        t = np.clip((q - a) @ (b - a) / max((b - a) @ (b - a), 1e-12), 0, 1)
        best = np.minimum(best, np.linalg.norm(q - a - t[:, None] * (b - a), axis=1))
        cross = (a[1] > q[:, 1]) != (b[1] > q[:, 1])
        with np.errstate(divide="ignore", invalid="ignore"):
            odd ^= cross & (q[:, 0] < (b[0] - a[0]) * (q[:, 1] - a[1]) / (b[1] - a[1]) + a[0])
    return np.where(odd, -best, best) - shape.get("round", 0.0)


def pixels(image):
    px = np.empty(image.size[0] * image.size[1] * 4, np.float32)
    image.pixels.foreach_get(px)
    return px.reshape(image.size[1], image.size[0], 4)


def sample(px, uv):
    h, w = px.shape[:2]
    return px[np.clip((uv[:, 1] % 1.0 * h).astype(int), 0, h - 1), np.clip((uv[:, 0] % 1.0 * w).astype(int), 0, w - 1), :3]


def corner_uv(mesh):
    layer = mesh.uv_layers.active
    out = np.empty(len(mesh.loops) * 2, np.float32)
    layer.uv.foreach_get("vector", out)
    return out.reshape(-1, 2)


def vertex_colour(mesh, px):
    loops = np.empty(len(mesh.loops), np.int32)
    mesh.loops.foreach_get("vertex_index", loops)
    c = sample(px, corner_uv(mesh))
    n = np.maximum(np.bincount(loops, minlength=len(mesh.vertices)), 1)
    return np.stack([np.bincount(loops, c[:, k], len(mesh.vertices)) / n for k in range(3)], 1)


def relax(points, tris, amount, rounds):
    e = np.unique(np.sort(np.concatenate([tris[:, [0, 1]], tris[:, [1, 2]], tris[:, [2, 0]]]), 1), axis=0)
    a, b = np.r_[e[:, 0], e[:, 1]], np.r_[e[:, 1], e[:, 0]]
    n = np.maximum(np.bincount(a, minlength=len(points)), 1)[:, None]
    p = points.copy()
    for i in range(rounds):
        for k in (0.60, -0.62):       # Taubin: smooth without shrinking
            mean = np.stack([np.bincount(a, p[b, x], len(p)) for x in range(3)], 1) / n
            p = p + k * amount[:, None] * (mean - p)
    return p


def bake(body, kind, size, high=None, reach=0.02):
    """One Cycles bake into a fresh float image."""
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = 1 if high is None else 4
    image = bpy.data.images.new("bake", size, size, float_buffer=True)
    image.colorspace_settings.name = "Non-Color"
    tree = body.material_slots[0].material.node_tree
    node = tree.nodes.new("ShaderNodeTexImage")
    node.image = image
    for n in tree.nodes:
        n.select = False
    node.select = True
    tree.nodes.active = node
    bpy.ops.object.select_all(action="DESELECT")
    if high:
        high.hide_render = False
        high.select_set(True)
    body.select_set(True)
    bpy.context.view_layer.objects.active = body
    extra = dict(normal_space="TANGENT") if kind == "NORMAL" and high else dict(normal_space="OBJECT") if kind == "NORMAL" else {}
    bpy.ops.object.bake(type=kind, use_selected_to_active=bool(high), cage_extrusion=reach if high else 0,
                        max_ray_distance=2 * reach if high else 0, margin=8, **extra)
    out = pixels(image).copy()
    tree.nodes.remove(node)
    bpy.data.images.remove(image)
    return out[..., :3]


def soften(px, used, r):
    """Average colour of the used neighbourhood; removes painted strand noise."""
    out, weight = px * used[..., None], used.astype(np.float64)
    for axis in (0, 1):
        for name in ("out", "weight"):
            v = out if name == "out" else weight
            c = np.cumsum(np.pad(v.astype(np.float64), [(r + 1, r) if a == axis else (0, 0) for a in range(v.ndim)]), axis=axis)
            n = v.shape[axis]
            v = np.take(c, np.arange(2 * r + 1, n + 2 * r + 1), axis) - np.take(c, np.arange(n), axis)
            if name == "out":
                out = v
            else:
                weight = v
    return out / np.maximum(weight, 1e-6)[..., None]


def even(rgb, p, coat, look):
    """A generator guesses the sides no photo showed, mostly too dull. When a toy
    has one coat colour, bring those sides to the colour the photo did show."""
    lum = rgb @ [0.2126, 0.7152, 0.0722]
    m = _maps[look["map"]]
    scale, grid = float(m["scale"]), m["points"].shape[1]
    x = np.clip((p[:, 0] / scale + 0.5) * grid, 0, grid - 1).astype(int)
    y = np.clip((0.5 - (p[:, 2] - 0.5) / scale) * grid, 0, grid - 1).astype(int)
    front = np.linalg.norm(np.nan_to_num(m["points"][0][y, x], nan=9.0) - p, axis=1) < 0.012
    hair = coat > 0.8
    good = front & hair
    if good.sum() < 500:
        return rgb
    aim = np.median(rgb[good & (lum > np.percentile(lum[good], 40))], axis=0)
    # Local tone on a coarse 3D grid, so the shift is gentle and seamless.
    cell = np.clip((p + [1, 1, 0]) * 14, 0, 31).astype(int)
    key = cell[:, 0] * 1024 + cell[:, 1] * 32 + cell[:, 2]
    n = np.bincount(key[hair], minlength=32768).reshape(32, 32, 32).astype(float)
    tone = np.stack([np.bincount(key[hair], rgb[hair, c], 32768).reshape(32, 32, 32) for c in range(3)], -1)
    for axis in range(3):
        for _ in range(3):
            n = n + np.roll(n, 1, axis) + np.roll(n, -1, axis)
            tone = tone + np.roll(tone, 1, axis) + np.roll(tone, -1, axis)
    local = tone.reshape(-1, 3)[key] / np.maximum(n.reshape(-1)[key], 1e-9)[:, None]
    gain = np.clip(aim / np.maximum(local, 0.05), 0.7, 1.7)
    return rgb * (1 + (gain - 1) * (0.9 * coat)[:, None])


def dress(body, high, look, size):
    """Reshape and repaint the light mesh; keep detail where the toy is bare."""
    mesh = body.data
    tris = common.triangles(mesh)
    p = common.coords(mesh)
    picture = next(n.image for n in body.material_slots[0].material.node_tree.nodes if n.type == "TEX_IMAGE")
    px = pixels(picture).copy()
    rgb = vertex_colour(mesh, px)
    length = fur_length(look, p, rgb)
    top = max((look.get("fur") or {}).get("length", 0), 1e-6)
    amount = np.clip(length / (0.35 * top), 0, 1)
    face = np.zeros(len(p))
    for z in look.get("smooth", []):
        face = np.maximum(face, 1 - common.smooth(0.85, 1.1, inside(z, p)))
    normal = np.empty(len(p) * 3, np.float32)
    # Carved clumps become a soft body; the strands bring the volume back.
    p = relax(p, tris, np.maximum(amount, face), 14)
    p = relax(p, tris, face, 40)
    mesh.vertices.foreach_set("co", p.ravel())
    mesh.update()
    mesh.vertex_normals.foreach_get("vector", normal)
    p = p - normal.reshape(-1, 3) * (look["fur"].get("inset", 0.25) * length)[:, None] if look.get("fur") else p
    for s in look.get("swell", []):
        c = np.array(s["at"], float)
        d = np.linalg.norm(p - c, axis=1) / s["r"]
        k = 1 + (np.broadcast_to(np.array(s["scale"], float), 3) - 1) * (1 - common.smooth(0.45, 1.0, d))[:, None]
        p = c + (p - c) * k
    mesh.vertices.foreach_set("co", p.ravel())
    mesh.update()

    where = bake(body, "POSITION", size)
    h, w = px.shape[:2]
    if (h, w) != (size, size):
        yy = (np.arange(size) * h // size)[:, None]
        px = px[yy, np.arange(size) * w // size]
    flat = where.reshape(-1, 3).astype(np.float64)
    used = np.abs(flat).sum(1) > 1e-6
    colour = px[..., :3].reshape(-1, 3).copy()
    area = flat[used]
    fresh = colour[used].astype(np.float64)
    grown = fur_length(look, area, fresh)
    coat = np.clip(grown / (0.3 * top), 0, 1)[:, None]
    # Black averages with black and white with white; coloured neighbours in
    # the picture (leaves beside an arm) never bleed in.
    lum, grey = fresh @ [0.2126, 0.7152, 0.0722], saturation(fresh) < look.get("colour_is_bare", 0.4)
    # Stray light pixels in a dark coat would each grow a white hair, and the
    # other way round: a few percent of one tone inside the other is dirt.
    flag = np.zeros((size * size, 3), np.float32)
    flag[used] = (lum < 0.3)[:, None]
    around = soften(flag.reshape(size, size, 3), used.reshape(size, size), size // 45).reshape(-1, 3)[used][:, 0]
    is_dark = np.where(around > 0.72, True, np.where(around < 0.28, False, lum < 0.3))
    stray = (is_dark != (lum < 0.3)) & (coat[:, 0] > 0.3)
    calm = fresh.copy()
    for tone in (is_dark, ~is_dark):
        same = np.zeros(size * size, bool)
        same[used] = tone & (grey | (lum < 0.08)) & ~stray
        mean = soften(px[..., :3], same.reshape(size, size), size // 100).reshape(-1, 3)[used]
        calm[tone] = np.where(mean[tone].sum(1, keepdims=True) > 0, mean[tone], fresh[tone])
    fresh = fresh * (1 - coat) + calm * coat
    if look.get("even"):
        fresh = even(fresh, area, coat[:, 0], look)
    if look.get("white"):
        # Indoor photos make white plush grey. The owner sees white.
        lum = fresh @ [0.2126, 0.7152, 0.0722]
        pale = (lum > 0.42) & (saturation(fresh) < 0.28) & (coat[:, 0] > 0.8)
        if pale.sum() > 500:
            rise = np.clip(0.90 / np.median(lum[pale]), 1, 1.45)
            fresh *= (1 + (rise - 1) * common.smooth(0.36, 0.55, lum) * coat[:, 0] * (saturation(fresh) < 0.34))[:, None]
    for t in look.get("tint", []):
        k = inside(t, area) < 1
        if t.get("near"):
            k = k & (np.linalg.norm(fresh - np.array(t["near"]), axis=1) < t.get("within", 0.3))
        if t.get("pale"):
            k = k & (fresh @ [0.2126, 0.7152, 0.0722] > t["pale"]) & (saturation(fresh) < 0.28)
        if t.get("darker"):
            k = k & (fresh @ [0.2126, 0.7152, 0.0722] < t["darker"])
        fresh[k] = np.array(t["set"]) if "set" in t else fresh[k] * np.array(t["times"])
    clear = look.get("clear")
    if clear:
        k = (1 - common.smooth(0.80, 1.05, inside(clear, area))) * (area[:, 1] < 0)
        grain = np.random.default_rng(3).normal(0, 0.010, len(area))
        fresh = fresh * (1 - k[:, None]) + (np.array(clear["colour"]) + grain[:, None]) * k[:, None]
    edge = 1.1 / size * 1.5
    for s in strokes(look):
        d = shape_distance(s, area[:, [0, 2]])
        k = (1 - common.smooth(-edge, edge, d)) * (area[:, 1] < 0)
        # Satin stitch: fine threads that catch a little light.
        thread = 1 + 0.35 * np.sin(area[:, 0] * 2100 + 3 * np.sin(area[:, 2] * 260)) * np.clip(-d / 0.004, 0, 1)
        fresh = fresh * (1 - k[:, None]) + np.array(s["colour"]) * thread[:, None] * k[:, None]
    if look.get("fur"):
        # Plush reads as soft clumps of light and shade. They are many pixels
        # wide, so they stay calm in motion; single hairs are only hinted at.
        rng = np.random.default_rng(7)
        wave = lambda f, m: sum(np.sin(area @ rng.normal(0, f, 3) + rng.uniform(0, 6.3)) for _ in range(m)) / np.sqrt(m / 2)
        clump = np.clip(0.75 * wave(1.5 / top, 9) + 0.5 * wave(3.0 / top, 9), -1.8, 1.8)
        fine = rng.normal(0, 1, len(area))
        k = np.clip(grown / top, 0, 1)
        fresh *= (1 + k * (look["fur"].get("clumps", 0.045) * clump + look["fur"].get("grain", 0.012) * fine) - 0.03 * k)[:, None]
    colour[used] = fresh
    px[..., :3] = np.clip(colour, 0, 1).reshape(size, size, 3)
    done = bpy.data.images.new("Surface_0", size, size)
    done.pixels.foreach_set(px.astype(np.float32).ravel())
    done.pack()

    detail = np.full((size, size, 3), (0.5, 0.5, 1.0), np.float32)
    baked = bake(body, "NORMAL", size, high) if high else None
    if baked is not None:
        bare = np.zeros(size * size)
        bare[used] = 1 - np.clip(grown / (0.25 * top), 0, 1)
        for z in look.get("smooth", []):
            bare[used] *= common.smooth(0.95, 1.1, inside(z, area))
        good = np.abs(np.linalg.norm(baked * 2 - 1, axis=2) - 1) < 0.25
        k = (bare.reshape(size, size) * good)[..., None]
        detail = detail * (1 - k) + baked * k
    bump = bpy.data.images.new("Detail", size, size)
    bump.colorspace_settings.name = "Non-Color"
    full = np.ones((size, size, 4), np.float32)
    full[..., :3] = detail
    bump.pixels.foreach_set(full.ravel())
    bump.pack()

    tree = body.material_slots[0].material.node_tree
    shader = next(n for n in tree.nodes if n.type == "BSDF_PRINCIPLED")
    for n in tree.nodes:
        if n.type == "TEX_IMAGE":
            n.image = done
    tex = tree.nodes.new("ShaderNodeTexImage")
    tex.image = bump
    turn = tree.nodes.new("ShaderNodeNormalMap")
    turn.uv_map = mesh.uv_layers.active.name
    tree.links.new(tex.outputs["Color"], turn.inputs["Color"])
    tree.links.new(turn.outputs["Normal"], shader.inputs["Normal"])
    glow = look["fur"].get("glow", 0.25) if look.get("fur") else 0
    if glow:
        # The skin shines through exactly like the hair on it. Bright hair over
        # dull skin is a field of thin lines, and thin lines sparkle in motion.
        k = np.zeros((size * size, 3))
        pale = common.smooth(0.35, 0.8, fresh @ [0.2126, 0.7152, 0.0722]) * coat[:, 0]
        k[used] = np.clip(fresh, 0, 1) * np.power(glow * pale, 1 / 2.2)[:, None]
        full = np.ones((size, size, 4), np.float32)
        full[..., :3] = k.reshape(size, size, 3)
        shine = bpy.data.images.new("SkinGlow", size, size)
        shine.pixels.foreach_set(full.ravel())
        shine.scale(size // 2, size // 2)
        shine.pack()
        tex = tree.nodes.new("ShaderNodeTexImage")
        tex.image = shine
        tree.links.new(tex.outputs["Color"], shader.inputs["Emission Color"])
        shader.inputs["Emission Strength"].default_value = 1
    base = look.get("rough", 0.9)
    shader.inputs["Roughness"].default_value = base
    metal = look.get("metal")
    gloss = mapped(look, area)[1] if look.get("map") else np.zeros(len(area), bool)
    if metal or gloss.any():
        k = np.zeros(size * size)
        k[used] = gloss if not metal else (inside(metal, area) < 1) & (inside(metal, area) > metal.get("hollow", 0)) & (saturation(fresh) > metal.get("colourful", 0.3)) & (fresh.max(1) > 0.35)
        k = k.reshape(size, size)
        for name, low, top_value in ((("Metallic", 0.0, 1.0), ("Roughness", base, 0.24)) if metal else (("Roughness", base, 0.10),)):
            full = np.ones((size, size, 4), np.float32)
            full[..., :3] = (low + (top_value - low) * k)[..., None]
            half = bpy.data.images.new(name, size, size)
            half.colorspace_settings.name = "Non-Color"
            half.pixels.foreach_set(full.ravel())
            half.scale(size // 2, size // 2)
            half.pack()
            tex = tree.nodes.new("ShaderNodeTexImage")
            tex.image = half
            tree.links.new(tex.outputs["Color"], shader.inputs[name])
    if look.get("fur"):
        pelt(body, look, length_at=lambda: fur_length(look, common.coords(mesh), vertex_colour(mesh, px)))
    if picture.users == 0:
        bpy.data.images.remove(picture)


def pelt(body, look, length_at):
    """One plain material for furry skin and for the hair on it. Hair that is
    lit and coloured exactly like its skin cannot sparkle when the toy moves."""
    skin = body.material_slots[0].material
    mat = material("Pelt", None, (0.8, 0.8, 0.8, 1), PELT)
    shader = next(n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    for n in skin.node_tree.nodes:
        if n.type == "TEX_IMAGE" and n.image.name.startswith(("Surface", "SkinGlow")):
            tex = mat.node_tree.nodes.new("ShaderNodeTexImage")
            tex.image = n.image
            mat.node_tree.links.new(tex.outputs["Color"], shader.inputs["Base Color" if n.image.name.startswith("Surface") else "Emission Color"])
    shader.inputs["Emission Strength"].default_value = 1
    body.data.materials.append(mat)
    furry = length_at() > 0.0012
    for poly in body.data.polygons:
        if furry[list(poly.vertices)].all():
            poly.material_index = len(body.data.materials) - 1


def material(name, image=None, colour=(0.02, 0.02, 0.02, 1), rough=0.95, metal=0):
    mat = bpy.data.materials.new(name)
    if mat.node_tree is None:
        mat.use_nodes = True
    tree = mat.node_tree
    shader = next(n for n in tree.nodes if n.type == "BSDF_PRINCIPLED")
    shader.inputs["Base Color"].default_value = colour
    shader.inputs["Roughness"].default_value = rough
    shader.inputs["Metallic"].default_value = metal
    if image:
        tex = tree.nodes.new("ShaderNodeTexImage")
        tex.image = image
        tree.links.new(tex.outputs["Color"], shader.inputs["Base Color"])
    return mat


def strands(body, look, first_part, seed=11):
    """Roots, directions and colours of the coat, spread evenly by area."""
    rng = np.random.default_rng(seed)
    mesh = body.data
    p, tris = common.coords(mesh), common.triangles(mesh)
    loops = np.empty(len(mesh.loop_triangles) * 3, np.int32)
    mesh.loop_triangles.foreach_get("loops", loops)
    loops = loops.reshape(-1, 3)
    keep = (tris < first_part).all(1)
    tris, loops = tris[keep], loops[keep]
    uv = corner_uv(mesh)
    picture = next(n.image for n in body.material_slots[0].material.node_tree.nodes
                   if n.type == "TEX_IMAGE" and n.image.name.startswith("Surface"))
    px = pixels(picture)
    area = np.linalg.norm(np.cross(p[tris[:, 1]] - p[tris[:, 0]], p[tris[:, 2]] - p[tris[:, 0]]), axis=1) / 2
    normal = np.empty(len(p) * 3, np.float32)
    mesh.vertex_normals.foreach_get("vector", normal)
    normal = normal.reshape(-1, 3)

    def pick(count, weight):
        t = rng.choice(len(tris), count, p=weight / weight.sum())
        b = rng.dirichlet((1, 1, 1), count)
        at = (p[tris[t]] * b[..., None]).sum(1)
        n = (normal[tris[t]] * b[..., None]).sum(1)
        c = sample(px, (uv[loops[t]] * b[..., None]).sum(1)).astype(np.float64)
        return t, b, at, n / np.maximum(np.linalg.norm(n, axis=1, keepdims=True), 1e-9), c

    # Clean colour: the median of many neighbours, without generated speckles.
    _, _, spots, _, tone = pick(40000, area)
    tree = kdtree.KDTree(len(spots))
    for i, s in enumerate(spots):
        tree.insert(s, i)
    tree.balance()
    middle = np.array([np.median(tone[[k for _, k, _ in tree.find_n(s, 21)]], axis=0) for s in spots])
    nearest = lambda q: middle[[tree.find(s)[1] for s in q]]

    centre = p[tris].mean(1)
    grown = fur_length(look, centre, sample(px, uv[loops].mean(1)).astype(np.float64))
    want = area * (grown > 0.001)
    # Velvet needs more, shorter hairs than a long coat; faces get looked at most.
    want = want * np.where(grown < 0.012, 2.2, 1.0) * np.where(centre[:, 1] < -0.05, 1.25, 1.0)
    t, b, at, n, _ = pick(int(look["fur"].get("strands", 100000)), want)
    colour = nearest(at)
    length = fur_length(look, at, colour) * rng.uniform(0.62, 1.12, len(at))
    ok = length > 0.0012
    t, b, at, n, colour, length = (v[ok] for v in (t, b, at, n, colour, length))
    # Neighbouring hairs lean together in small tufts, and all sag a little.
    tuft = np.stack([np.sin(at @ rng.normal(0, 46, 3) + k) + 0.6 * np.sin(at @ rng.normal(0, 90, 3) + 2 * k) for k in range(3)], 1)
    lean = 0.34 * tuft + rng.normal(0, 0.30, (len(at), 3)) + [0, 0, -0.42]
    lean -= (lean * n).sum(1, keepdims=True) * n
    way = n + lean * look["fur"].get("loose", 1.0)
    way /= np.linalg.norm(way, axis=1, keepdims=True)
    return t, b, at, n, way, length, colour, tris, rng


def moving(mesh):
    """How far any expression moves each vertex."""
    far = np.zeros(len(mesh.vertices))
    keys = mesh.shape_keys
    if keys:
        base = common.coords(mesh)
        co = np.empty(len(far) * 3)
        for key in keys.key_blocks[1:]:
            if key.name.startswith(("brow", "cheek")):    # hair slides a little there; bald patches would be worse
                continue
            key.data.foreach_get("co", co)
            far = np.maximum(far, np.linalg.norm(co.reshape(-1, 3) - base, axis=1))
    return far


def grow(body, rig, look, first_part, names, w):
    """A second skinned mesh of strands. It has no expression shapes, so skin
    that moves far with the lips or lids stays bare velvet."""
    t, b, at, n, way, length, colour, tris, rng = strands(body, look, first_part)
    # Long hair hides a small slide of its roots; velvet does not.
    still = (moving(body.data)[tris[t]] * b).sum(1) < np.maximum(0.0025, 0.45 * length)
    t, b, at, n, way, length, colour = (v[still] for v in (t, b, at, n, way, length, colour))
    count = len(at)
    # Each hair is one flat blade whose face looks outward. RealityKit turns the
    # light around on a face that disagrees with its normal, so a second, inner
    # face would be lit from behind: bright and dark hairs mixed, sparkling.
    across = np.cross(n, way)
    across /= np.maximum(np.linalg.norm(across, axis=1, keepdims=True), 1e-9)
    across += 0.45 * rng.normal(size=(count, 3))
    across -= (across * way).sum(1, keepdims=True) * way
    across /= np.maximum(np.linalg.norm(across, axis=1, keepdims=True), 1e-9)
    outward = (np.cross(across, way) * n).sum(1) < 0
    across[outward] *= -1
    width = look["fur"].get("width", 0.0022) * rng.uniform(0.7, 1.25, count) * np.clip(length / 0.02, 0.55, 1.0)
    root = at - 0.05 * length[:, None] * n
    points = np.stack([root - across * width[:, None] / 2, root + across * width[:, None] / 2,
                       at + way * length[:, None]], 1).reshape(-1, 3)
    layer = corner_uv(body.data)
    loops = np.empty(len(body.data.loop_triangles) * 3, np.int32)
    body.data.loop_triangles.foreach_get("loops", loops)
    loops = loops.reshape(-1, 3)[(common.triangles(body.data) < first_part).all(1)]
    uv = np.repeat((layer[loops[t]] * b[..., None]).sum(1), 3, 0)      # every hair wears its root's colour
    held = np.empty(len(body.data.vertices) * 3, np.float32)
    body.data.attributes["custom_normal"].data.foreach_get("vector", held)
    shade = (held.reshape(-1, 3)[tris[t]] * b[..., None]).sum(1)
    shade /= np.maximum(np.linalg.norm(shade, axis=1, keepdims=True), 1e-9)
    front = np.arange(3 * count).reshape(-1, 3)
    hair = next(m for m in body.data.materials if m.name.startswith("Pelt"))
    hair.use_backface_culling = True
    coat = piece("Coat", points, front, uv, np.repeat(shade, 3, 0),
                 hair, body.data.uv_layers.active.name)
    follow = np.repeat((w[tris[t]] * b[..., None]).sum(1), 3, 0)
    for i, name in enumerate(names):
        group = coat.vertex_groups.new(name=name)
        values = np.round(follow[:, i], 2)
        for value in np.unique(values[values > 0]):
            group.add(np.flatnonzero(values == value).tolist(), float(value), "REPLACE")
    coat.parent = rig
    coat.modifiers.new("Rig", "ARMATURE").object = rig
    return coat


def piece(name, points, faces, uv, normal, mat, layer_name):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(points.tolist(), [], faces.tolist())
    layer = mesh.uv_layers.new(name=layer_name)
    layer.uv.foreach_set("vector", uv[faces.ravel()].astype(np.float32).ravel())
    mesh.materials.append(mat)
    mesh.polygons.foreach_set("use_smooth", np.ones(len(faces), bool))
    free = mesh.attributes.new("custom_normal", "FLOAT_VECTOR", "POINT")
    free.data.foreach_set("vector", normal.astype(np.float32).ravel())
    ob = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(ob)
    return ob


def calm_normals(body, look, first_part):
    """Even light over smooth faces, so large triangles never show as facets."""
    mesh = body.data
    p, tris = common.coords(mesh), common.triangles(mesh)
    face = np.zeros(len(p))
    for z in look.get("smooth", []):
        face = np.maximum(face, 1 - common.smooth(1.0, 1.35, inside(z, p)))
    face[first_part:] = 0
    free = mesh.attributes["custom_normal"].data
    n = np.empty(len(p) * 3, np.float32)
    free.foreach_get("vector", n)
    n = relax(n.reshape(-1, 3).astype(np.float64), tris, face, 60)
    n /= np.maximum(np.linalg.norm(n, axis=1, keepdims=True), 1e-9)
    free.foreach_set("vector", n.astype(np.float32).ravel())


def beads(body, look, first_part, names):
    """Small shiny eyes that sink in when the toy blinks. Added to the body."""
    spec = look["beads"]
    p, tris = common.coords(body.data), common.triangles(body.data)
    skin = BVHTree.FromPolygons(p.tolist(), tris[(tris < first_part).all(1)].tolist())
    # Part metal: a plain dielectric mirrors the bright room and turns grey.
    glossy = material("Bead", None, (0.006, 0.005, 0.005, 1), 0.08, 0.75)
    keys = body.data.shape_keys
    for side, tag in ((1, "Left"), (-1, "Right")):
        hit, normal, _, _ = skin.ray_cast(Vector((side * spec["at"][0], -2, spec["at"][1])), Vector((0, 1, 0)))
        if hit is None:
            continue
        bm = bmesh.new()
        bmesh.ops.create_uvsphere(bm, u_segments=24, v_segments=16, radius=1)
        bmesh.ops.triangulate(bm, faces=bm.faces)
        ball = np.array([v.co[:] for v in bm.verts])
        faces = np.array([[v.index for v in f.verts] for f in bm.faces])
        bm.free()
        normal = np.array(normal)
        centre = np.array(hit) + spec.get("out", 0.25) * spec["r"] * normal
        ob = piece("Bead", centre + ball * spec["r"], faces, np.full((len(ball), 2), 0.5), ball, glossy,
                   body.data.uv_layers.active.name)
        old = len(body.data.vertices)
        had = np.empty(old * 3, np.float32)
        body.data.attributes["custom_normal"].data.foreach_get("vector", had)
        bpy.ops.object.select_all(action="DESELECT")
        ob.select_set(True)
        body.select_set(True)
        bpy.context.view_layer.objects.active = body
        bpy.ops.object.join()
        body.data.attributes["custom_normal"].data.foreach_set("vector", np.r_[had, ball.astype(np.float32).ravel()])
        body.vertex_groups["head"].add(list(range(old, old + len(ball))), 1.0, "REPLACE")
        rest = common.coords(body.data)
        for key in keys.key_blocks if keys else []:
            co = np.empty(len(rest) * 3)
            key.data.foreach_get("co", co)
            co = co.reshape(-1, 3)
            co[old:] = rest[old:] - (1.4 * spec["r"] * normal if key.name == f"eyeBlink{tag}" else 0)
            key.data.foreach_set("co", co.ravel())
