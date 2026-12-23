"""Find a body in a static mesh: a solid voxel model, joints and archetype.

Everything is measured from the filled volume, so the analysis survives open
seams, overlapping shells and the uneven triangles of generated models.
"""
from dataclasses import dataclass, field

import numpy as np

LAYERS = 112


@dataclass
class Voxels:
    solid: np.ndarray          # bool [x, y, z]
    origin: np.ndarray         # world position of cell (0, 0, 0)'s centre
    cell: float

    def index(self, points):
        i = np.rint((np.asarray(points) - self.origin) / self.cell).astype(int)
        return np.clip(i, 0, np.array(self.solid.shape) - 1)

    def world(self, index):
        return self.origin + np.asarray(index) * self.cell


@dataclass
class Anatomy:
    kind: str                                  # "biped" or "toy"
    joints: dict = field(default_factory=dict)  # name -> [x, y, z]
    neck: float = 0.6
    crotch: float = 0.0
    trunk: float = 0.0                         # torso half width, arms excluded
    notes: list = field(default_factory=list)


def voxelise(points, tris, layers=LAYERS):
    cell = 1.0 / layers
    lo = points.min(0) - 3 * cell
    shape = np.ceil((points.max(0) + 3 * cell - lo) / cell).astype(int) + 1
    shell = np.zeros(shape, bool)
    a, b, c = (points[tris[:, k]] for k in range(3))
    longest = np.maximum.reduce([np.linalg.norm(a - b, axis=1), np.linalg.norm(b - c, axis=1),
                                 np.linalg.norm(c - a, axis=1)])
    steps = np.maximum(1, np.ceil(longest / (cell * 0.6)).astype(int))
    for n in np.unique(steps):
        pick = steps == n
        for i in range(n + 1):
            for j in range(n + 1 - i):
                u, v = i / n, j / n
                q = a[pick] * (1 - u - v) + b[pick] * u + c[pick] * v
                k = np.rint((q - lo) / cell).astype(int)
                shell[k[:, 0], k[:, 1], k[:, 2]] = True
    outside = np.zeros(shape, bool)
    outside[0], outside[-1] = True, True
    outside[:, 0], outside[:, -1] = True, True
    outside[:, :, 0], outside[:, :, -1] = True, True
    outside &= ~shell
    while True:
        grown = outside.copy()
        for ax in range(3):
            f = [slice(None)] * 3
            g = [slice(None)] * 3
            f[ax], g[ax] = slice(1, None), slice(None, -1)
            grown[tuple(f)] |= outside[tuple(g)]
            grown[tuple(g)] |= outside[tuple(f)]
        grown &= ~shell
        if (grown == outside).all():
            break
        outside = grown
    return Voxels(~outside, lo, cell)


def blobs(mask):
    """4-connected components of one slice, largest first: list of (n, 2) cells."""
    left = {tuple(c) for c in np.argwhere(mask)}
    found = []
    while left:
        todo = [left.pop()]
        part = []
        while todo:
            x, y = todo.pop()
            part.append((x, y))
            for c in ((x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)):
                if c in left:
                    left.remove(c)
                    todo.append(c)
        found.append(np.array(part))
    return sorted(found, key=len, reverse=True)


def analyse(vox):
    solid, cell = vox.solid, vox.cell
    area = solid.sum((0, 1)).astype(float)
    zs = vox.origin[2] + np.arange(solid.shape[2]) * cell
    used = np.where(area > 0)[0]
    layers = {k: blobs(solid[:, :, k]) for k in used}
    centre = lambda part, k: np.array([vox.origin[0] + part[:, 0].mean() * cell,
                                       vox.origin[1] + part[:, 1].mean() * cell, zs[k]])

    # Neck: the pinch that separates a wide head from the body.
    band = [k for k in used if 0.36 < zs[k] < 0.86]
    main = {k: len(layers[k][0]) for k in used}
    neck_k = min(band, key=lambda k: main[k]) if band else used[len(used) // 2]
    head_area = max([main[k] for k in used if k > neck_k], default=0)
    body_area = max([main[k] for k in used if k < neck_k and zs[k] > 0.15], default=0)
    pinched = main[neck_k] < 0.62 * head_area and main[neck_k] < 0.80 * body_area

    # Crotch: from the ground up, two leg columns side by side until they merge.
    middle = vox.origin[0] + np.average(np.arange(solid.shape[0]), weights=solid.sum((1, 2))) * cell
    legs, crotch_k = {-1: [], 1: []}, None
    for k in used:
        if zs[k] > 0.45 or k >= neck_k:
            break
        parts = [p for p in layers[k] if len(p) >= 6]
        centres = [centre(p, k) for p in parts]
        left = [c for c in centres if c[0] > middle]
        right = [c for c in centres if c[0] <= middle]
        spans = any(vox.origin[0] + p[:, 0].min() * cell < middle - 2 * cell
                    and vox.origin[0] + p[:, 0].max() * cell > middle + 2 * cell for p in parts)
        if spans or not left or not right:
            if legs[1] and zs[k] > 0.05:
                crotch_k = k
                break
            continue
        # The innermost blob on each side is the leg; hanging hands are outside.
        legs[1].append(min(left, key=lambda c: c[0]))
        legs[-1].append(max(right, key=lambda c: c[0]))
    tall = crotch_k is not None and len(legs[1]) * cell > 0.05
    result = Anatomy("biped" if pinched and tall else "toy", neck=float(zs[neck_k]))
    if result.kind == "toy":
        toy(result, vox, zs, layers, main, neck_k if pinched else None)
        return result
    result.crotch = float(zs[crotch_k])
    biped(result, vox, zs, layers, legs, neck_k, crotch_k, middle)
    return result


def core(vox, zs, layers, k):
    p = layers[k][0]
    return np.array([vox.origin[0] + (p[:, 0].min() + p[:, 0].max()) / 2 * vox.cell,
                     vox.origin[1] + p[:, 1].mean() * vox.cell, zs[k]])


def toy(result, vox, zs, layers, main, neck_k):
    used = sorted(layers)
    near = lambda z: min(used, key=lambda k: abs(zs[k] - z))
    neck = zs[neck_k] if neck_k is not None else 0.58
    result.neck = float(neck)
    if neck_k is None:
        result.notes.append("没有明显的脖子，头部以柔和过渡带动")
    j = result.joints
    j["root"] = core(vox, zs, layers, used[0]) * [1, 1, 0]
    for name, z in (("hips", 0.10), ("spine", 0.10 + (neck - 0.10) * 0.42),
                    ("chest", 0.10 + (neck - 0.10) * 0.74), ("head", neck), ("head_end", 0.98)):
        j[name] = core(vox, zs, layers, near(z))
        j[name][2] = z
    # A straight, gently leaning column bends better than slice-by-slice noise.
    base, tip = j["hips"].copy(), j["head"].copy()
    for name in ("spine", "chest"):
        t = (j[name][2] - base[2]) / (tip[2] - base[2])
        j[name][:2] = 0.5 * j[name][:2] + 0.5 * (base[:2] + t * (tip[:2] - base[:2]))


def settle_toy(joints, neck):
    """Move a neckless toy's head joint to just under its known chin."""
    old = joints["head"][2]
    for name, t in (("spine", 0.42), ("chest", 0.74), ("head", 1.0)):
        joints[name][2] = 0.10 + (neck - 0.10) * t
    return old


def biped(result, vox, zs, layers, legs, neck_k, crotch_k, middle):
    cell, j = vox.cell, result.joints
    crotch, neck = zs[crotch_k], zs[neck_k]
    j["root"] = np.array([middle, 0.0, 0.0])
    trunk = [k for k in sorted(layers) if crotch_k <= k <= neck_k]
    axis = np.array([core(vox, zs, layers, k) for k in trunk])
    axis_y = lambda z: float(np.interp(z, axis[:, 2], np.convolve(np.pad(axis[:, 1], 3, "edge"), np.ones(7) / 7, "valid")))
    span = neck - crotch
    for name, t in (("hips", 0.10), ("spine", 0.34), ("chest", 0.62), ("neck", 0.95)):
        z = crotch + t * span
        j[name] = np.array([middle, axis_y(z), z])
    j["head"] = np.array([middle, axis_y(neck), neck + 0.02])
    j["head_end"] = np.array([middle, axis_y(neck), 0.99])

    halves = []
    for k in trunk:
        if zs[k] > crotch + 0.70 * span or len(layers[k]) < 3:
            continue
        p = layers[k][0]
        halves.append((p[:, 0].max() - p[:, 0].min() + 1) * cell / 2)
    stance = max(abs(legs[1][-1][0] - middle), abs(legs[-1][-1][0] - middle)) * 1.75
    result.trunk = float(np.median(halves)) if len(halves) >= 3 else float(stance)

    for side, tag in ((1, "L"), (-1, "R")):
        line = np.array(legs[side])
        x = lambda z: float(np.interp(z, line[:, 2], line[:, 0]))
        y = lambda z: float(np.interp(z, line[:, 2], line[:, 1]))
        ankle = max(0.035, 0.17 * crotch)
        shin = line[(line[:, 2] > ankle) & (line[:, 2] < crotch)]
        ay = float(np.median(shin[:, 1])) if len(shin) else y(ankle)
        j[f"thigh.{tag}"] = np.array([x(crotch), axis_y(crotch), crotch + 0.06 * span])
        knee = 0.5 * (j[f"thigh.{tag}"][2] + ankle)
        # A hair of forward bend tells IK which way the knee goes.
        j[f"shin.{tag}"] = np.array([x(knee), y(knee) - 0.012, knee])
        j[f"foot.{tag}"] = np.array([x(ankle), ay, ankle])
        foot = [p for k in layers if zs[k] < ankle for p in layers[k]
                if (vox.origin[0] + p[:, 0].mean() * cell - middle) * side > 0]
        front = min((vox.origin[1] + p[:, 1].min() * cell for p in foot), default=ay - 0.06)
        j[f"toe.{tag}"] = np.array([x(ankle), min(front + 0.01, ay - 0.03), 0.012])
        arm(result, vox, zs, layers, side, tag, neck_k, crotch_k, middle, axis_y)


def arm(result, vox, zs, layers, side, tag, neck_k, crotch_k, middle, axis_y):
    cell, j = vox.cell, result.joints
    neck, crotch = zs[neck_k], zs[crotch_k]
    span = neck - crotch
    rows = []
    low = crotch - 0.45 * span
    for k in sorted(layers):
        if not low < zs[k] < neck:
            continue
        # Free-hanging arm slices: blobs fully outside the trunk on this side.
        trunk = max((p for p in layers[k]), key=lambda p: -abs(vox.origin[0] + p[:, 0].mean() * cell - middle)) \
            if zs[k] >= crotch else None
        for p in layers[k]:
            if p is trunk or len(p) < 3:
                continue
            inner = vox.origin[0] + (p[:, 0].min() if side > 0 else p[:, 0].max()) * cell
            if (inner - middle) * side <= 0.02:
                continue
            if zs[k] < crotch:
                own = [q for q in layers[k] if (vox.origin[0] + q[:, 0].mean() * cell - middle) * side > 0]
                if len(own) < 2 or p is min(own, key=lambda q: abs(q[:, 0].mean() * cell + vox.origin[0] - middle)):
                    continue
            rows.append([vox.origin[0] + p[:, 0].mean() * cell, vox.origin[1] + p[:, 1].mean() * cell, zs[k], len(p)])
    shoulder_z = neck - 0.17 * span
    widths = [max(abs(vox.origin[0] + layers[k][0][:, 0].min() * cell - middle),
                  abs(vox.origin[0] + layers[k][0][:, 0].max() * cell - middle))
              for k in layers if neck - 0.24 * span < zs[k] < neck - 0.10 * span]
    shoulder_x = 0.72 * float(np.median(widths)) if widths else 0.12
    j[f"upper_arm.{tag}"] = np.array([middle + side * shoulder_x, axis_y(shoulder_z), shoulder_z])
    if len(rows) >= 4:
        rows = np.array(rows)
        tip = rows[np.argmax(np.linalg.norm(rows[:, :3] - j[f"upper_arm.{tag}"], axis=1)), :3]
    else:
        # Arms fused to the body still get a believable, short-swinging limb.
        z = crotch + 0.02
        k = min(layers, key=lambda q: abs(zs[q] - z))
        out = max(((vox.origin[0] + p[:, 0] * cell - middle) * side).max() for p in layers[k])
        tip = np.array([middle + side * (out - 0.03), axis_y(z), z])
        rows = np.empty((0, 4))
    start = j[f"upper_arm.{tag}"]
    axis = tip - start
    length = np.linalg.norm(axis)
    for name, t in (("forearm", 0.44), ("hand", 0.76), ("hand_end", 1.0)):
        q = start + t * axis
        if len(rows):
            along = (rows[:, :3] - start) @ axis / length ** 2
            near = np.abs(along - t) < 0.08
            if near.any():
                q = 0.25 * q + 0.75 * np.average(rows[near, :3], axis=0, weights=rows[near, 3])
        j[f"{name}.{tag}"] = q
