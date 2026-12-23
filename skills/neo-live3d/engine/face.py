"""Give a static face real, reversible expression shapes.

The lips are cut open along their painted seam and backed by a mouth with
teeth and a tongue; eyelids are skin-textured surfaces that close over the
eyes; gaze, brows, cheeks and lips slide along the original surface. Every
shape is a true POSITION morph target with an ARKit name, zero at rest.
"""
import bmesh
import bpy
import numpy as np
from mathutils import Vector
from mathutils.bvhtree import BVHTree

import common
import seam as seams
from common import smooth

ATLAS = 256
# Atlas cells (x0, y0, x1, y1) in 0..1, v up.
CELL = {"lid.L": (0.0, 0.5, 0.5, 1.0), "lid.R": (0.5, 0.5, 1.0, 1.0),
        "cavity": (0.0, 0.0, 0.25, 0.5), "teeth": (0.25, 0.0, 0.5, 0.5),
        "tongue": (0.5, 0.0, 0.75, 0.5)}
LID_ROWS, LID_COLS = 9, 16


def gauss(d, w):
    return np.exp(-(d / w) ** 2)


class Surface:
    """Front-most surface lookup for the neutral head."""

    def __init__(self, mesh):
        self.mesh = mesh
        self.points = common.coords(mesh)
        self.tris = common.triangles(mesh)
        self.tree = BVHTree.FromPolygons(self.points.tolist(), self.tris.tolist())
        self.loops = np.empty(len(mesh.loop_triangles) * 3, np.int32)
        mesh.loop_triangles.foreach_get("loops", self.loops)
        self.loops = self.loops.reshape(-1, 3)
        self.poly = np.array([t.polygon_index for t in mesh.loop_triangles])
        self.cache = {}

    def y(self, x, z, default=None):
        hit = self.tree.ray_cast(Vector((float(x), -3, float(z))), Vector((0, 1, 0)))
        return hit[0].y if hit[0] is not None else default

    def ys(self, xz, default):
        return np.array([self.y(x, z, d) for (x, z), d in zip(xz, default)])

    def colour(self, x, z):
        hit = self.tree.ray_cast(Vector((float(x), -3, float(z))), Vector((0, 1, 0)))
        if hit[0] is None or not self.mesh.uv_layers.active:
            return None
        tri = hit[2]
        a, b, c = self.points[self.tris[tri]]
        p = np.array(hit[0])
        v0, v1, v2 = b - a, c - a, p - a
        d00, d01, d11, d20, d21 = v0 @ v0, v0 @ v1, v1 @ v1, v2 @ v0, v2 @ v1
        den = d00 * d11 - d01 * d01 or 1e-12
        v = (d11 * d20 - d01 * d21) / den
        w = (d00 * d21 - d01 * d20) / den
        uv = self.mesh.uv_layers.active.uv
        t = sum(np.array(uv[int(l)].vector) * k for l, k in zip(self.loops[tri], (1 - v - w, v, w)))
        mat = self.mesh.materials[self.mesh.polygons[int(self.poly[tri])].material_index]
        image = common.base_image(mat)
        if not image:
            return None
        if image.name not in self.cache:
            px = np.empty(image.size[0] * image.size[1] * image.channels, np.float32)
            image.pixels.foreach_get(px)
            self.cache[image.name] = px.reshape(image.size[1], image.size[0], image.channels)
        px = self.cache[image.name]
        q = px[int((t[1] % 1) * (px.shape[0] - 1)), int((t[0] % 1) * (px.shape[1] - 1))]
        return q[:3]


def refine(body, spots, edge):
    """Subdivide long edges near features so cuts and slides stay smooth."""
    bm = bmesh.new()
    bm.from_mesh(body.data)
    surface = Surface(body.data)
    for _ in range(4):
        pick = []
        for e in bm.edges:
            m = (e.verts[0].co + e.verts[1].co) / 2
            if e.calc_length() < edge:
                continue
            for cx, cz, rx, rz in spots:
                if ((m.x - cx) / rx) ** 2 + ((m.z - cz) / rz) ** 2 < 1:
                    front = surface.y(m.x, m.z)
                    if front is not None and m.y - front < 0.03:
                        pick.append(e)
                    break
        if not pick:
            break
        # Fixed triangle templates: a general re-triangulation of the split
        # polygons leaves zero-area faces and hairline cracks.
        faces = {f: list(f.verts) for e in pick for f in e.link_faces}
        middle = {}
        for e in pick:
            ends = frozenset(e.verts)
            middle[ends] = bmesh.utils.edge_split(e, e.verts[0], 0.5)[1]
        for f, v in faces.items():
            mids = [middle.get(frozenset((v[i], v[(i + 1) % 3]))) for i in range(3)]
            have = [i for i in range(3) if mids[i]]
            if len(have) == 1:
                i = have[0]
                bmesh.utils.face_split(f, mids[i], v[(i + 2) % 3])
                continue
            for i in range(3):              # cut off each corner between two mids
                if mids[i] and mids[i - 1]:
                    f = next(q for q in mids[i].link_faces if mids[i - 1] in q.verts and v[i] in q.verts)
                    bmesh.utils.face_split(f, mids[i], mids[i - 1])
            if len(have) == 2:              # one quad is left: shorter diagonal
                i = next(k for k in range(3) if not mids[k])
                p, q = mids[(i + 1) % 3], mids[(i + 2) % 3]
                one, two = (p, v[i]), (q, v[(i + 1) % 3])
                pair = min((one, two), key=lambda d: (d[0].co - d[1].co).length)
                f = next(k for k in pair[0].link_faces if pair[1] in k.verts)
                bmesh.utils.face_split(f, *pair)
    bm.to_mesh(body.data)
    bm.free()


class Shapes:
    """Displacement fields evaluated at rest positions."""

    def __init__(self, feat, surface, neck):
        self.feat, self.surface, self.neck = feat, surface, neck
        self.eyes = feat["eyes"]
        self.unit = feat["width"]
        self.line = feat.get("mouth")
        self.relief()
        if self.line is not None:
            self.mx = (self.line[0, 0] + self.line[-1, 0]) / 2
            self.mw = self.line[-1, 0] - self.line[0, 0]
            self.mz = float(np.interp(self.mx, self.line[:, 0], self.line[:, 1]))
            chin = feat["chin"][1] if feat.get("chin") is not None else self.mz - 0.35 * self.unit
            self.chin = min(float(chin), self.mz - 0.12 * self.unit)
            self.open = min(0.42 * self.mw, 0.62 * (self.mz - self.chin), 0.20 * self.unit)

    def seam(self, x):
        return np.interp(x, self.line[:, 0], self.line[:, 1])

    def relief(self):
        """A low-passed height field: the face's form without lip creases,
        nostrils or eyelashes, so slid skin follows curvature but never
        inherits a neighbour's wrinkle."""
        eyes = [np.r_[e["upper"], e["lower"]] for e in self.eyes.values()]
        ring = np.concatenate(eyes + ([self.line] if self.line is not None else []))
        lo, hi = ring.min(0) - 0.75 * self.unit, ring.max(0) + 0.75 * self.unit
        n = 120
        self.gx, self.gz = np.linspace(lo[0], hi[0], n), np.linspace(lo[1], hi[1], n)
        h = np.array([[self.surface.y(x, z, np.nan) for z in self.gz] for x in self.gx])
        ok = np.isfinite(h).astype(float)
        h = np.nan_to_num(h)
        step = max(self.gx[1] - self.gx[0], self.gz[1] - self.gz[0])
        s = 0.055 * self.unit / step
        r = int(3 * s) + 1
        k = np.exp(-0.5 * (np.arange(-r, r + 1) / s) ** 2)
        blur = lambda a: np.apply_along_axis(lambda m: np.convolve(m, k, "same"), 0,
                                             np.apply_along_axis(lambda m: np.convolve(m, k, "same"), 1, a))
        self.height = blur(h) / np.maximum(blur(ok), 1e-6)

    def form(self, x, z):
        n = len(self.gx) - 1
        i = np.clip((x - self.gx[0]) / (self.gx[1] - self.gx[0]), 0, n - 1e-6)
        j = np.clip((z - self.gz[0]) / (self.gz[1] - self.gz[0]), 0, n - 1e-6)
        a, b = i.astype(int), j.astype(int)
        u, v, h = i - a, j - b, self.height
        return (h[a, b] * (1 - u) * (1 - v) + h[a + 1, b] * u * (1 - v)
                + h[a, b + 1] * (1 - u) * v + h[a + 1, b + 1] * u * v)

    def slide(self, p, front, dx, dz):
        """Move along the face's form, keeping each vertex's own relief."""
        d = np.zeros_like(p)
        d[:, 0], d[:, 2] = dx, dz
        reach = np.hypot(dx, dz)
        d[:, 1] = np.clip(self.form(p[:, 0] + dx, p[:, 2] + dz) - self.form(p[:, 0], p[:, 2]), -1.2 * reach, 1.2 * reach)
        return d

    def build(self, p, side):
        """side: +1 above the seam, -1 below, 0 not at the mouth.
        Returns {ARKit name: displacement}."""
        x, z = p[:, 0], p[:, 2]
        front = self.surface.ys(p[:, [0, 2]], p[:, 1])
        depth = p[:, 1] - front
        near = 1 - smooth(0.02, 0.07, depth)
        above = smooth(self.neck - 0.005, self.neck + 0.02, z)
        near = near * above
        out = {}
        if self.line is not None:
            self.mouth(out, p, x, z, front, depth, near, above, side)
        for k, sgn, long in (("L", 1, "Left"), ("R", -1, "Right")):
            if k in self.eyes:
                self.eye(out, p, x, z, front, near, self.eyes[k], sgn, long)
        if len(self.eyes) == 2:
            self.brows(out, p, x, z, front, near)
        return out

    def mouth(self, out, p, x, z, front, depth, near, above, side):
        mx, mw, mz, D = self.mx, self.mw, self.mz, self.open
        half = mw / 2
        seam = self.seam(x)
        u = (x - mx) / half
        below = np.where(side != 0, side < 0, z < seam)
        drop = np.maximum(0, seam - z)
        reach = max(mz - self.chin, 1e-4)
        # Wider and softer towards the chin; the seam itself opens as a lens.
        spread = 1 + 0.95 * smooth(0, 0.7, drop / reach)
        lens = np.clip(1 - np.abs(u / spread) ** 2.3, 0, 1) ** 0.75
        under = 1 - smooth(0.85, 1.0, (self.chin - z) / max(self.chin - self.neck, 1e-3) * 0.55 + 0.45)
        keep = np.where(z < self.chin, 1 - smooth(0, 1, (self.chin - z) / max(self.chin - self.neck, 1e-3)), 1)
        jaw_depth = (1 - smooth(0.05, 0.16, depth)) * above
        del under
        w = np.where(below, lens * keep * jaw_depth, 0)
        d = np.zeros_like(p)
        d[:, 2] = -D * w * (1 - 0.16 * smooth(0, 1, drop / reach))
        d[:, 1] = 0.20 * D * w * smooth(0, 1, drop / reach)
        lift = np.where(below, 0, np.clip(1 - np.abs(u) ** 2.3, 0, 1) * gauss(z - seam, 0.22 * mw) * near)
        d[:, 2] += 0.10 * D * lift
        # Corners soften into the cheeks instead of pinning.
        corner = gauss(np.abs(np.abs(u) - 1) * half, 0.22 * mw) * gauss(z - seam, 0.30 * mw) * near
        d[:, 2] -= 0.10 * D * corner
        d[:, 0] -= np.sign(u) * 0.05 * D * corner
        out["jawOpen"] = d

        for sgn, long in ((1, "Left"), (-1, "Right")):
            cx = mx + sgn * half
            cz = self.seam(cx)
            r = np.hypot((x - cx) * 0.9, z - cz)
            pull = gauss(r, 0.40 * mw) * near
            cheek = gauss(np.hypot(x - (cx + sgn * 0.14 * mw), z - (cz + 0.32 * self.unit)), 0.17 * self.unit) * near
            s = self.slide(p, front, sgn * 0.085 * mw * pull, 0.12 * mw * pull + 0.022 * self.unit * cheek)
            s[:, 1] -= 0.022 * self.unit * cheek
            out[f"mouthSmile{long}"] = s
            out[f"mouthFrown{long}"] = self.slide(p, front, -sgn * 0.02 * mw * pull, -0.11 * mw * pull)
            c2 = near * gauss(np.hypot(x - (cx + sgn * 0.12 * mw), z - (cz + 0.30 * self.unit)), 0.15 * self.unit)
            s = self.slide(p, front, 0 * c2, 0.028 * self.unit * c2)
            s[:, 1] -= 0.018 * self.unit * c2
            out[f"cheekSquint{long}"] = s
        zone = gauss(z - seam, 0.34 * mw) * near
        squeeze = np.where(np.abs(u) < 1, np.abs(u), np.exp(-(np.abs(u) - 1) * 1.6)) * zone
        centre = gauss(np.hypot(x - mx, z - mz), 0.32 * mw) * near
        s = self.slide(p, front, -np.sign(u) * 0.24 * half * squeeze, 0 * squeeze)
        s[:, 1] -= 0.075 * mw * centre
        out["mouthPucker"] = s
        s = 0.55 * s + 0.30 * d
        s[:, 1] -= 0.03 * mw * centre
        out["mouthFunnel"] = s
        puff = sum(gauss(np.hypot(x - (mx + q * 0.85 * mw), z - (mz + 0.02 * self.unit)), 0.17 * self.unit)
                   for q in (1, -1)) * near
        s = np.zeros_like(p)
        s[:, 1] = -0.045 * self.unit * puff
        s[:, 0] = np.sign(x - mx) * 0.03 * self.unit * puff
        out["cheekPuff"] = s

    def eye(self, out, p, x, z, front, near, eye, sgn, long):
        ring = np.concatenate([eye["upper"], eye["lower"]])
        lo, hi = ring.min(0), ring.max(0)
        c, r = (lo + hi) / 2, np.maximum((hi - lo) / 2, 1e-4)
        rad = np.hypot((x - c[0]) / (r[0] * 1.02), (z - c[1]) / (r[1] * 1.02))
        w = (1 - smooth(0.42, 1.0, rad)) * near
        gx, gz = 0.27 * r[0], 0.24 * r[1]
        out[f"eyeLookOut{long}"] = self.slide(p, front, sgn * gx * w, 0 * w)
        out[f"eyeLookIn{long}"] = self.slide(p, front, -sgn * gx * w, 0 * w)
        out[f"eyeLookUp{long}"] = self.slide(p, front, 0 * w, gz * w)
        out[f"eyeLookDown{long}"] = self.slide(p, front, 0 * w, -gz * w)
        grow = np.where(rad < 1, rad, np.clip(1.9 - 0.9 * rad, 0, 1)) * near
        ux, uz = (x - c[0]) / np.maximum(rad, 1e-3), (z - c[1]) / np.maximum(rad, 1e-3)
        out[f"eyeWide{long}"] = self.slide(p, front, 0.05 * ux * grow, 0.13 * uz * grow)

    def fringe(self, eye):
        """Height where hair starts for good above an eye, or None."""
        top, xs = eye["upper"][:, 1].max(), eye["upper"][:, 0]
        under = eye["lower"][:, 1].min() - 0.05 * self.unit
        skin = [self.surface.colour(x, under) for x in np.linspace(xs.min(), xs.max(), 5)]
        skin = [c for c in skin if c is not None]
        if not skin:
            return None
        skin = np.median(skin, axis=0)
        zs = np.linspace(top, top + 0.62 * self.unit, 44)
        starts = []
        for x in np.linspace(xs.min(), xs.max(), 5):
            row = [self.surface.colour(x, z) for z in zs]
            hair = np.array([c is None or np.linalg.norm(c - skin) > 0.16 for c in row])
            run = 0
            for i, h in enumerate(hair):
                run = run + 1 if h else 0
                if run >= 15:       # taller than any eyebrow
                    starts.append(zs[i - run + 1])
                    break
        return float(np.median(starts)) if len(starts) >= 3 else None

    def brows(self, out, p, x, z, front, near):
        lid = {k: self.eyes[k]["upper"][:, 1].max() for k in "LR"}
        inner = np.zeros(len(p))
        for k, sgn, long in (("L", 1, "Left"), ("R", -1, "Right")):
            b = self.eyes[k]["brow"]
            if b is None:
                e = self.eyes[k]
                b = e["upper"] + [0, 0.10 * self.unit]
            order = np.argsort(b[:, 0] * sgn)
            bi, bo = b[order[:3]].mean(0), b[order[-3:]].mean(0)
            floor = smooth(lid[k] - 0.004, lid[k] + 0.04 * self.unit, z)
            hair = self.fringe(self.eyes[k])
            if hair is not None:    # skin may lift under a fringe; hair may not
                floor = floor * (1 - smooth(hair - 0.07 * self.unit, hair - 0.012 * self.unit, z))
            size = 0.11 * self.unit
            fi = gauss(np.hypot(x - bi[0], z - bi[1]), size) * floor * near
            fo = gauss(np.hypot((x - bo[0]) * 0.8, z - bo[1]), size) * floor * near
            fm = gauss(np.hypot((x - b[:, 0].mean()) * 0.6, z - b[:, 1].mean()), size) * floor * near
            inner = np.maximum(inner, fi)
            out[f"browOuterUp{long}"] = self.slide(p, front, 0 * fo, 0.038 * self.unit * fo)
            out[f"browDown{long}"] = self.slide(p, front, -sgn * 0.012 * self.unit * fi, -0.030 * self.unit * np.maximum(fi, 0.7 * fm))
        out["browInnerUp"] = self.slide(p, front, 0 * inner, 0.040 * self.unit * inner)


def lid_grid(eye, margin, crease):
    """Eyelid rows from the upper crease to just below the lower lash line."""
    up, low = eye["upper"].copy(), eye["lower"].copy()
    c = (up.mean(0) + low.mean(0)) / 2
    half = np.ptp(np.r_[up, low], axis=0) / 2
    grow = 1 + margin
    up, low = c + (up - c) * grow, c + (low - c) * grow
    up[:, 1] += crease * half[1] * np.sin(np.linspace(0, np.pi, len(up))) ** 0.5
    t = np.linspace(0, 1, LID_COLS + 1)
    s = np.linspace(0, 1, len(up))
    up = np.stack([np.interp(t, s, up[:, k]) for k in (0, 1)], 1)
    low = np.stack([np.interp(t, s, low[:, k]) for k in (0, 1)], 1)
    rows = np.linspace(0, 1, LID_ROWS + 1)[:, None, None]
    return up[None] * (1 - rows) + low[None] * rows, c, half


class Parts:
    """Extra geometry (lids, mouth, teeth, tongue) with its own morphs."""

    def __init__(self):
        self.points, self.faces, self.uvs, self.normals, self.morphs = [], [], [], [], {}
        self.count = 0

    def grid(self, rest, uv, cell, moves, seen, towards):
        """seen: the pose in which this part is visible. Players light a morph
        with its rest normals, so normals and winding come from that pose."""
        rows, cols = rest.shape[:2]
        n = np.cross(np.gradient(seen, axis=1), np.gradient(seen, axis=0))
        n /= np.maximum(np.linalg.norm(n, axis=2, keepdims=True), 1e-12)
        towards = np.asarray(towards, float) / np.linalg.norm(towards)
        flip = (n @ towards).mean() < 0
        n = np.where((n @ towards)[..., None] < 0, -n, n)
        n = 0.6 * n + 0.4 * towards
        self.normals.append((n / np.linalg.norm(n, axis=2, keepdims=True)).reshape(-1, 3))
        base = self.count
        self.points.append(rest.reshape(-1, 3))
        x0, y0, x1, y1 = CELL[cell]
        pad = 0.012
        uv = np.clip(uv.reshape(-1, 2), 0, 1)
        self.uvs.append(np.stack([x0 + pad + uv[:, 0] * (x1 - x0 - 2 * pad),
                                  y0 + pad + uv[:, 1] * (y1 - y0 - 2 * pad)], 1))
        for i in range(rows - 1):
            for j in range(cols - 1):
                a = base + i * cols + j
                quad = (a, a + 1, a + cols + 1, a + cols)
                self.faces.append(quad[::-1] if flip else quad)
        for name, d in moves.items():
            self.morphs.setdefault(name, []).append((base, d.reshape(-1, 3)))
        self.count += rows * cols

    def field(self, name):
        out = np.zeros((self.count, 3))
        for base, d in self.morphs.get(name, []):
            out[base:base + len(d)] += d
        return out


def unit_uv(rows, cols):
    v, u = np.mgrid[0:rows, 0:cols]
    return np.stack([u / (cols - 1), 1 - v / (rows - 1)], -1)


def add_lids(parts, atlas, shapes, surface):
    for k, long in (("L", "Left"), ("R", "Right")):
        eye = shapes.eyes[k]
        flat, c, half = lid_grid(eye, 0.07 if eye["painted"] else 0.12, 0.0 if eye["painted"] else 0.45)
        rows, cols = flat.shape[:2]
        y = np.array([surface.y(a, b, np.nan) for a, b in flat.reshape(-1, 2)]).reshape(rows, cols)
        y = np.where(np.isfinite(y), y, np.nanmedian(y))
        # Cover the eyeball's bulge everywhere, with a soft lid thickness.
        v = np.linspace(0, 1, rows)[:, None]
        u = np.linspace(-1, 1, cols)[None]
        dome = np.clip(1 - u ** 2, 0, 1) ** 0.5 * np.sin(np.pi * np.clip(v, 0.0, 1)) ** 0.6
        smooth_y = y.copy()
        for _ in range(3):
            q = np.pad(smooth_y, 1, "edge")
            smooth_y = np.minimum(y, (q[:-2, 1:-1] + q[2:, 1:-1] + q[1:-1, :-2] + q[1:-1, 2:]) / 4)
        edge = np.maximum(np.abs(u), np.abs(2 * v - 1))
        rim = 1 - smooth(0.82, 1.0, edge)
        shut_y = smooth_y - 0.0012 * rim - 0.055 * half[1] * dome + 0.0010 * (1 - rim)
        shut = np.stack([flat[..., 0], shut_y, flat[..., 1]], -1)
        # Folded away under the crease, never quite flat: zero-area faces have
        # no usable normals.
        rest = shut[:1] + 0.025 * (shut - shut[:1])
        rest[..., 1] = y[:1] + 0.0016
        move = shut - rest
        parts.grid(rest, unit_uv(rows, cols), f"lid.{k}",
                   {f"eyeBlink{long}": move, f"eyeSquint{long}": 0.36 * move}, shut, (0, -1, 0.12))
        paint_lid(atlas, k, surface, shapes.eyes, eye, flat, half)


def lid_colour(surface, eyes, fallback):
    """What a closed lid shows: skin on a person, dark fur on a panda.
    Both eyes vote together, so the two lids always match."""
    ring = []
    for eye in eyes.values():
        points = np.r_[eye["upper"], eye["lower"]]
        c, half = (points.min(0) + points.max(0)) / 2, np.ptp(points, axis=0) / 2
        for grow in (1.22, 1.38, 1.55):
            for a in np.linspace(0, 2 * np.pi, 24, endpoint=False):
                q = surface.colour(c[0] + grow * half[0] * np.cos(a), c[1] + grow * half[1] * np.sin(a))
                if q is not None:
                    ring.append(q)
    ring = np.array(ring) if ring else fallback
    light = common_lum(ring)
    middle = (np.percentile(light, 8) + np.percentile(light, 92)) / 2
    dark = light < middle
    # Two distinct tones with plenty of the dark one: an eye patch, not lashes.
    patch = np.ptp(np.percentile(light, [8, 92])) > 0.35 and dark.mean() > 0.35
    return np.median(ring[dark if patch else light >= np.median(light) - 0.02], axis=0)


def paint_lid(atlas, k, surface, eyes, eye, flat, half):
    x0, y0, x1, y1 = (int(round(c * ATLAS)) for c in CELL[f"lid.{k}"])
    h, w = y1 - y0, x1 - x0
    top = flat[0]
    tall = 2.4 * half[1] if not eye["painted"] else 0.9 * half[1]
    samples = np.full((9, LID_COLS + 1, 3), np.nan)
    for i, up in enumerate(np.linspace(0.02, 1.0, 9)):
        for j in range(LID_COLS + 1):
            q = surface.colour(top[j, 0], top[j, 1] + up * tall)
            if q is not None:
                samples[i, j] = q
    flat_samples = samples.reshape(-1, 3)
    good = flat_samples[np.isfinite(flat_samples[:, 0])]
    if not len(good):
        good = np.array([[0.8, 0.6, 0.5]])
    skin = lid_colour(surface, eyes, good)
    bad = ~np.isfinite(samples[..., 0]) | (np.linalg.norm(np.nan_to_num(samples) - skin, axis=2) > 0.17)
    samples[bad] = skin
    for _ in range(3):
        q = np.pad(samples, ((1, 1), (1, 1), (0, 0)), "edge")
        samples = (q[:-2, 1:-1] + q[2:, 1:-1] + q[1:-1, :-2] + q[1:-1, 2:] + 2 * samples) / 6
    yy = np.linspace(0, 8, h)[:, None]
    xx = np.linspace(0, LID_COLS, w)[None]
    iy, ix = np.minimum(yy.astype(int), 7), np.minimum(xx.astype(int), LID_COLS - 1)
    fy, fx = (yy - iy)[..., None], (xx - ix)[..., None]
    tile = (samples[iy, ix] * (1 - fy) * (1 - fx) + samples[iy + 1, ix] * fy * (1 - fx)
            + samples[iy, ix + 1] * (1 - fy) * fx + samples[iy + 1, ix + 1] * fy * fx)
    v = np.linspace(0, 1, h)[:, None]           # 0 = crease, 1 = lash line
    u = np.linspace(-1, 1, w)[None]
    shade = 1 - 0.10 * smooth(0.45, 0.95, v) - 0.05 * u ** 4
    a, b = (0.74, 0.86) if eye["painted"] else (0.875, 0.965)
    lash = smooth(a, a + 0.04, v) * (1 - smooth(b, b + 0.035, v)) * (1 - smooth(0.78, 0.92, np.abs(u)))
    tile = tile * shade[..., None]
    dark = skin * 0.22 if common_lum(skin) > 0.2 else skin + 0.24
    tile = tile * (1 - 0.88 * lash[..., None]) + dark * 0.88 * lash[..., None]
    atlas[y0:y1, x0:x1, :3] = tile[::-1]


def common_lum(rgb):
    return rgb @ np.array([0.299, 0.587, 0.114])


def add_mouth(parts, atlas, shapes, rim, rim_morphs):
    """rim: seam points (n, 3); rim_morphs: name -> (upper, lower) moves."""
    mw, D = shapes.mw, shapes.open
    n = len(rim)
    u = np.maximum.accumulate((rim[:, 0] - rim[0, 0]) / (rim[-1, 0] - rim[0, 0]) * 2 - 1 + np.arange(n) * 1e-7)
    # Everything behind the lips follows a calm arch, not the lip's creases.
    even = np.linspace(-1, 1, 81)
    calm = np.stack([np.interp(even, u, rim[:, k]) for k in range(3)], 1)
    k = np.exp(-0.5 * (np.arange(-24, 25) / 9.0) ** 2)
    k /= k.sum()
    line = np.pad(calm, ((24, 24), (0, 0)), "reflect", reflect_type="odd")
    calm = np.stack([np.convolve(line[:, i], k, "valid") for i in range(3)], 1)
    calm[:, 1] += max(0.0, float(np.percentile(np.interp(even, u, rim[:, 1]) - calm[:, 1], 90)))
    arch = np.stack([np.interp(u, even, calm[:, i]) for i in range(3)], 1)
    depth = np.array([0, 0.035, 0.10, 0.20, 0.30, 0.36]) * mw
    follow = np.array([1, 0.97, 0.86, 0.66, 0.42, 0.22])
    ends = []
    for which, sgn in ((0, 1), (1, -1)):
        rest = np.stack([rim + (arch - rim) * min(1, d / (0.09 * mw)) + np.array([0, d, 0]) for d in depth])
        rest[..., 0] = shapes.mx + (rest[..., 0] - shapes.mx) * (1 - 0.30 * (depth / depth[-1])[:, None] ** 2)
        rest[1:, :, 1] += 0.0006
        moves = {name: follow[:, None, None] * pair[which][None] for name, pair in rim_morphs.items()}
        # The throat stays roomy when open: roof up, floor down.
        room = (depth / depth[-1])[:, None] * np.clip(1 - np.abs(u) ** 2, 0, 1)[None]
        moves["jawOpen"] = moves["jawOpen"].copy()
        moves["jawOpen"][..., 2] += sgn * 0.20 * D * np.sin(np.pi * np.clip(depth / depth[-1], 0, 1))[:, None] * room
        uv = unit_uv(len(depth), n)
        parts.grid(rest, uv, "cavity", moves, rest + moves["jawOpen"], (0, -0.7, -sgn))
        ends.append((rest[-1], {name: d[-1] for name, d in moves.items()}))
    # Close the throat, or an open mouth shows what is behind the toy.
    (top, up), (low, down) = ends
    wall = np.stack([top, low])
    wall[..., 1] += 0.0004
    moves = {name: np.stack([up[name], down[name]]) for name in up}
    parts.grid(wall, np.stack([np.tile(np.linspace(0, 1, n), (2, 1)), np.zeros((2, n))], -1), "cavity", moves,
               wall + moves["jawOpen"], (0, -1, 0))
    # Teeth: a gently curved band tucked behind the upper lip.
    m = 33
    t = np.linspace(-0.74, 0.74, m)
    pos = np.stack([np.interp(t, even, calm[:, i]) for i in range(3)], 1)
    inset = 0.055 * mw + 0.16 * mw * np.abs(t) ** 3
    tall = np.array([0.10, 0.03, -0.055, -0.062]) * mw
    back = np.array([0.012, 0.0, 0.002, 0.018]) * mw
    round_off = np.sqrt(np.clip(1 - np.abs(t / 0.74) ** 5, 0, 1)) * (1 - 0.25 * np.abs(t / 0.74))
    rest = np.stack([np.stack([pos[:, 0], pos[:, 1] + inset + b, pos[:, 2] + h * (round_off if h < 0 else 1)], 1)
                     for h, b in zip(tall, back)])
    lift = np.zeros_like(rest)
    lift[..., 2] = 0.06 * D
    ride = {}
    for name, (above, low) in rim_morphs.items():
        inward = np.maximum(above[:, 1], low[:, 1])
        d = np.zeros_like(rest)
        d[..., 1] = np.interp(t, u, inward)[None]
        ride[name] = d
    ride["jawOpen"] = lift
    if shapes.teeth:
        parts.grid(rest, unit_uv(4, m), "teeth", ride, rest, (0, -1, 0))
    # Tongue: a low dome riding on the jaw.
    a, b = 9, 13
    v = np.linspace(0, 1, a)[:, None]
    q = np.linspace(-1, 1, b)[None]
    centre = np.array([shapes.mx, *calm[40, 1:]])
    span = 0.24 * mw * np.sin(np.pi * np.clip(0.30 + 0.62 * v, 0, 1)) ** 0.6
    rest = np.stack([centre[0] + q * span,
                     centre[1] + (0.075 + 0.25 * v) * mw + 0 * q,
                     centre[2] - 0.006 * mw - 0.05 * mw * q ** 2 - 0.02 * mw * (1 - np.minimum(1, v * 3)) ** 2], -1)
    ride = np.zeros_like(rest)
    ride[..., 2] = -0.80 * D * (1 - 0.45 * v)
    parts.grid(rest, unit_uv(a, b), "tongue", {"jawOpen": ride, "mouthFunnel": 0.24 * ride}, rest + ride, (0, -0.5, 1))

    def cell(name):
        x0, y0, x1, y1 = (int(round(c * ATLAS)) for c in CELL[name])
        v = np.linspace(0, 1, y1 - y0)[:, None, None]
        uu = np.linspace(-1, 1, x1 - x0)[None, :, None]
        return (slice(y0, y1), slice(x0, x1), slice(0, 3)), v, uu
    at, v, uu = cell("cavity")
    front, deep = np.array([0.50, 0.18, 0.18]), np.array([0.085, 0.020, 0.030])
    k = smooth(0.45, 1.0, v)
    atlas[at] = deep * (1 - k) + front * k + 0 * uu
    at, v, uu = cell("teeth")
    gum, tooth = np.array([0.72, 0.36, 0.36]), np.array([0.955, 0.935, 0.90])
    k = 1 - smooth(0.80, 0.86, v)
    gaps = 1 - 0.07 * np.exp(-((np.abs(((uu * 4) % 1) - 0.5) - 0.5) / 0.05) ** 2)
    atlas[at] = (gum * (1 - k) + tooth * k * gaps) * (1 - 0.10 * uu ** 2)
    at, v, uu = cell("tongue")
    atlas[at] = np.array([0.80, 0.36, 0.38]) * (0.70 + 0.30 * v) * (1 - 0.18 * np.exp(-(uu / 0.10) ** 2))


def attach(body, parts, atlas, moves, rims):
    """Append parts to the body mesh and write all shape keys."""
    image = bpy.data.images.new("FaceParts", ATLAS, ATLAS)
    image.pixels.foreach_set(np.clip(atlas, 0, 1).astype(np.float32).ravel())
    image.pack()
    mat = bpy.data.materials.new("FaceParts")
    if mat.node_tree is None:
        mat.use_nodes = True
    tree = mat.node_tree
    shader = next(n for n in tree.nodes if n.type == "BSDF_PRINCIPLED")
    shader.inputs["Roughness"].default_value = 0.62
    shader.inputs["Metallic"].default_value = 0
    tex = tree.nodes.new("ShaderNodeTexImage")
    tex.image = image
    tree.links.new(tex.outputs["Color"], shader.inputs["Base Color"])
    # A plain surface mirrors a few percent of a bright room, which turns the
    # dark inside of a mouth grey. Tinted metal reflects only its own dark red.
    wet = bpy.data.images.new("FaceWet", 64, 64)
    wet.colorspace_settings.name = "Non-Color"
    full = np.zeros((64, 64, 4), np.float32)
    full[..., 3] = 1
    x0, y0, x1, y1 = (int(round(c * 64)) for c in CELL["cavity"])
    full[y0:y1, x0:x1, :3] = 1
    wet.pixels.foreach_set(full.ravel())
    wet.pack()
    mask = tree.nodes.new("ShaderNodeTexImage")
    mask.image = wet
    tree.links.new(mask.outputs["Color"], shader.inputs["Metallic"])
    mat.use_backface_culling = False

    mesh = body.data
    first = len(mesh.vertices)
    if parts.count:
        extra = bpy.data.meshes.new("Parts")
        extra.from_pydata(np.concatenate(parts.points).tolist(), [], parts.faces)
        layer = extra.uv_layers.new(name=mesh.uv_layers.active.name if mesh.uv_layers.active else "UVMap")
        uv = np.concatenate(parts.uvs)
        for loop in extra.loops:
            layer.uv[loop.index].vector = uv[loop.vertex_index]
        extra.materials.append(mat)
        for poly in extra.polygons:
            poly.use_smooth = True
        ob = bpy.data.objects.new("Parts", extra)
        bpy.context.scene.collection.objects.link(ob)
        bpy.ops.object.select_all(action="DESELECT")
        ob.select_set(True)
        body.select_set(True)
        bpy.context.view_layer.objects.active = body
        bpy.ops.object.join()
        mesh = body.data
    rest = common.coords(mesh)
    normal = np.empty(len(mesh.vertices) * 3, np.float32)
    mesh.vertex_normals.foreach_get("vector", normal)
    normal = normal.reshape(-1, 3).copy()
    if rims:                         # closed lips must not show the cut
        pair = normal[rims[0]] + normal[rims[1]]
        normal[rims[0]] = normal[rims[1]] = pair / np.maximum(np.linalg.norm(pair, axis=1, keepdims=True), 1e-9)
    if parts.count:
        normal[first:] = np.concatenate(parts.normals)
    old = mesh.attributes.get("custom_normal")
    if old:
        mesh.attributes.remove(old)
    free = mesh.attributes.new("custom_normal", "FLOAT_VECTOR", "POINT")
    free.data.foreach_set("vector", normal.astype(np.float32).ravel())
    body.shape_key_add(name="Basis", from_mix=False)
    names = list(dict.fromkeys([*moves, *parts.morphs]))
    for name in names:
        d = np.zeros_like(rest)
        if name in moves:
            d[:first] = moves[name]
        if parts.count:
            d[first:] = parts.field(name)
        d[np.linalg.norm(d, axis=1) < 2e-5] = 0
        key = body.shape_key_add(name=name, from_mix=False)
        key.data.foreach_set("co", (rest + d).ravel())
        key.value = 0
    return names, first


def disc(eye):
    ring = np.r_[eye["upper"], eye["lower"]]
    return (ring.min(0) + ring.max(0)) / 2, np.ptp(ring, axis=0) / 2


def bulge(surface, eye):
    """How far an eye stands out of the face, in eye radii."""
    c, r = disc(eye)
    t = np.linspace(0, 2 * np.pi, 24, endpoint=False)
    ring = [surface.y(c[0] + 1.25 * r[0] * np.cos(a), c[1] + 1.25 * r[1] * np.sin(a)) for a in t]
    ring = [y for y in ring if y is not None]
    top = surface.y(*c)
    return (np.median(ring) - top) / r.min() if ring and top is not None else 0


def squash(moves, p, eyes, surface):
    """Blink for bead eyes: the bead itself flattens to a soft line."""
    for key, eye in eyes.items():
        c, r = disc(eye)
        name = "eyeBlinkLeft" if key == "L" else "eyeBlinkRight"
        d = np.linalg.norm((p[:, [0, 2]] - c) / r, axis=1)
        w = 1 - smooth(1.05, 1.45, d)
        w[p[:, 1] > surface.y(*c) + 2.5 * r.max()] = 0
        out = np.zeros_like(p)
        out[:, 2] = w * ((c[1] - 0.20 * r[1] + 0.12 * (p[:, 2] - c[1])) - p[:, 2])
        moves[name] = out


def animate_face(body, feat, neck):
    """Returns (shape names, notes, first part vertex)."""
    notes = []
    eyes, line = feat["eyes"], feat.get("mouth")
    unit = feat["width"]
    spots = []
    for e in eyes.values():
        ring = np.r_[e["upper"], e["lower"]]
        c, r = (ring.min(0) + ring.max(0)) / 2, np.ptp(ring, axis=0) / 2
        spots.append((c[0], c[1], r[0] * 1.35, r[1] * 1.45))
    if line is not None:
        c, w = (line[0] + line[-1]) / 2, line[-1, 0] - line[0, 0]
        spots.append((c[0], line[:, 1].mean(), 0.72 * w, 0.34 * w))
    refine(body, spots, 0.013 * unit)
    neutral = body.data.copy()
    surface = Surface(neutral)
    rims = None
    if line is not None:
        rims = seams.cut(body, line, surface)
        if rims is None:
            notes.append("嘴唇边缘不够清楚，未切开嘴部")
            feat = {**feat, "mouth": None}
    else:
        notes.append("没有看清嘴的位置，嘴不会张开；可以在 face.png 上标出嘴线后重做")
    shapes = Shapes(feat, surface, neck)
    shapes.teeth = feat.get("teeth", True)      # soft toys have none
    p = common.coords(body.data)
    side = np.zeros(len(p), int)
    if rims:
        upper, lower, side = rims
    moves = shapes.build(p, side)
    if rims:
        # Shared corner vertices must not tear.
        for name in moves:
            for i in (0, -1):
                if upper[i] != lower[i]:
                    m = (moves[name][upper[i]] + moves[name][lower[i]]) / 2
                    moves[name][upper[i]] = moves[name][lower[i]] = m
    parts = Parts()
    atlas = np.ones((ATLAS, ATLAS, 4))
    atlas[..., :3] = 0.5
    if len(eyes) == 2 and all(bulge(surface, e) > 0.45 for e in eyes.values()):
        squash(moves, p, eyes, surface)       # sewn-on beads: a lid would cut through them
    elif len(eyes) == 2:
        add_lids(parts, atlas, shapes, surface)
    if rims:
        rim = p[upper]
        add_mouth(parts, atlas, shapes, rim,
                  {name: (moves[name][upper], moves[name][lower]) for name in moves
                   if name.startswith("mouth") or name == "jawOpen"})
    names, first = attach(body, parts, atlas, moves, rims)
    bpy.data.meshes.remove(neutral)
    return names, notes, first
