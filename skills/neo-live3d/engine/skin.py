"""Build the skeleton and bind skin with distances measured inside the body.

Distances run through solid voxels, so a hand resting on a thigh is far from
the leg bone and hair hanging beside the neck still belongs to the head.
"""
import bpy
import numpy as np

from common import coords, smooth

BIPED = [  # bone, parent, joint, tip joint
    ("root", None, "root", None), ("hips", "root", "hips", "spine"), ("spine", "hips", "spine", "chest"),
    ("chest", "spine", "chest", "neck"), ("neck", "chest", "neck", "head"), ("head", "neck", "head", "head_end"),
    *[(f"{b}.{t}", p if p in ("chest", "hips") else f"{p}.{t}", f"{b}.{t}", f"{e}.{t}") for t in "LR" for b, p, e in (
        ("upper_arm", "chest", "forearm"), ("forearm", "upper_arm", "hand"), ("hand", "forearm", "hand_end"),
        ("thigh", "hips", "shin"), ("shin", "thigh", "foot"), ("foot", "shin", "toe"))]]
TOY = [("root", None, "root", None), ("hips", "root", "hips", "spine"), ("spine", "hips", "spine", "chest"),
       ("chest", "spine", "chest", "head"), ("head", "chest", "head", "head_end")]


def plan(kind):
    return BIPED if kind == "biped" else TOY


def skeleton(kind, joints):
    data = bpy.data.armatures.new("Rig")
    rig = bpy.data.objects.new("Rig", data)
    bpy.context.scene.collection.objects.link(rig)
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode="EDIT")
    for name, parent, joint, tip in plan(kind):
        b = data.edit_bones.new(name)
        b.head = joints[joint]
        b.tail = joints[tip] if tip else np.array(joints[joint]) + [0, 0, 0.06]
        if b.length < 1e-3:
            b.tail = b.head + type(b.head)((0, 0, 0.03))
        b.roll = 0
        if parent:
            b.parent = data.edit_bones[parent]
    bpy.ops.object.mode_set(mode="OBJECT")
    return rig


def neighbours(solid):
    index = -np.ones(solid.shape, int)
    cells = np.argwhere(solid)
    index[tuple(cells.T)] = np.arange(len(cells))
    links, length = [], []
    for dx in (-1, 0, 1):
        for dy in (-1, 0, 1):
            for dz in (-1, 0, 1):
                if dx or dy or dz:
                    q = cells + [dx, dy, dz]
                    ok = ((q >= 0) & (q < solid.shape)).all(1)
                    n = np.full(len(cells), -1)
                    n[ok] = index[tuple(q[ok].T)]
                    links.append(np.where(n < 0, np.arange(len(cells)), n))
                    length.append((dx * dx + dy * dy + dz * dz) ** 0.5)
    return index, cells, links, length


def inside_distance(vox, segments, reach=0.34):
    index, cells, links, length = neighbours(vox.solid)
    centre = vox.world(cells)
    d = np.full((len(cells), len(segments)), np.inf, np.float32)
    for i, (a, b, wide_a, wide_b) in enumerate(segments):
        axis = b - a
        t = np.clip((centre - a) @ axis / max(axis @ axis, 1e-12), 0, 1)
        off = centre - (a + t[:, None] * axis)
        # Torso bones are slabs as wide as the torso, limbs are lines.
        wide = wide_a + (wide_b - wide_a) * t
        off[:, 0] = np.sign(off[:, 0]) * np.maximum(0, np.abs(off[:, 0]) - wide)
        gap = np.linalg.norm(off, axis=1)
        seed = gap < 0.9 * vox.cell
        if not seed.any():
            seed = gap <= gap.min() + 1e-9
        d[seed, i] = gap[seed]
    for _ in range(int(reach / vox.cell)):
        before = d
        d = d.copy()
        for n, step in zip(links, length):
            np.minimum(d, before[n] + step * vox.cell, out=d)
        if np.array_equal(d, before):
            break
    return index, d


def column(z, joints, names, soft):
    """Partition of unity along a vertical chain of bones."""
    out = np.zeros((len(z), len(names)))
    level = np.ones(len(z))
    for i in range(len(names) - 1, 0, -1):
        s = smooth(joints[i] - soft[i], joints[i] + soft[i], z)
        out[:, i] = level * s
        level = level * (1 - s)
    out[:, 0] = level
    return out


def weights(kind, joints, neck, trunk, points, tris, vox):
    names = [b[0] for b in plan(kind)]
    J = {k: np.array(v, float) for k, v in joints.items()}
    w = np.zeros((len(points), len(names)))
    if kind == "toy":
        chain = ["hips", "spine", "chest", "head"]
        zs = [J[c][2] for c in chain]
        gap = (zs[3] - zs[0]) / 3
        part = column(points[:, 2], zs, chain, [0, 0.55 * gap, 0.55 * gap, 0.62 * gap])
        # The base stays put: a sitting toy bends, it never slides.
        base = 1 - smooth(0.0, 0.16, points[:, 2])
        for i, c in enumerate(chain):
            w[:, names.index(c)] = part[:, i] * (1 - base)
        w[:, 0] = base
        return names, w
    bones = [b for b in plan(kind) if b[0] not in ("root", "head")]
    segments = []
    shoulder = abs(J["upper_arm.L"][0] - J["chest"][0])
    slab = max(0.0, trunk - 0.022)
    for name, _, joint, tip in bones:
        a, b = J[joint], J[tip]
        if name == "hips":       # reach down between the legs
            a = a - [0, 0, 0.03]
        if name == "chest":      # shoulders belong to the chest, not the arms
            top = J["neck"] - [0, 0, 0.02]
            top[2] = min(top[2], J["upper_arm.L"][2] + 0.01)
            segments.append((a, top, slab, min(slab, 0.80 * shoulder)))
            continue
        wide = slab if name in ("hips", "spine") else 0.0
        segments.append((a, b, wide, wide))
    index, d = inside_distance(vox, segments)
    cell = vox.index(points)
    at = index[tuple(cell.T)]
    lost = at < 0
    if lost.any():
        centres = vox.world(np.argwhere(vox.solid))
        for i in np.where(lost)[0]:
            at[i] = np.argmin(((centres - points[i]) ** 2).sum(1))
    dist = d[at].astype(float)
    dist = np.where(np.isfinite(dist), dist, 9.0)
    nearest = dist.min(1, keepdims=True)
    # Joints blend over a width set by the limb's own thickness.
    soft = np.clip(0.42 * nearest, 0.012, 0.042)
    part = np.exp(-((dist - nearest) / soft) ** 2)
    part /= part.sum(1, keepdims=True)
    head = smooth(neck - 0.010, neck + 0.030, points[:, 2])
    # Below the neck slice but only reachable through the head: long hair.
    hair = overhang(vox, neck)[tuple(cell.T)]
    head = np.where(hair, 1.0, head)
    for i, b in enumerate(bones):
        w[:, names.index(b[0])] = part[:, i] * (1 - head)
    w[:, names.index("head")] += head
    return names, w


def overhang(vox, neck):
    """Solid cells below the neck slice that hang from the head."""
    k = int(round((neck - vox.origin[2]) / vox.cell))
    from anatomy import blobs
    slices = blobs(vox.solid[:, :, k])
    solid = vox.solid.copy()
    if slices:
        p = slices[0]
        for q in (k - 1, k, k + 1):
            solid[p[:, 0], p[:, 1], q] = False
    grown = np.zeros_like(solid)
    grown[:, :, k + 6:] = solid[:, :, k + 6:]
    limit = max(0, k - int(0.22 / vox.cell))
    for _ in range(80):
        n = grown.copy()
        for ax in range(3):
            f, g = [slice(None)] * 3, [slice(None)] * 3
            f[ax], g[ax] = slice(1, None), slice(None, -1)
            n[tuple(f)] |= grown[tuple(g)]
            n[tuple(g)] |= grown[tuple(f)]
        n &= solid
        n[:, :, :limit] = False
        if (n == grown).all():
            break
        grown = n
    below = grown.copy()
    below[:, :, k + 1:] = False
    # If it reached the shoulders the two were fused; then trust the plane.
    if below[:, :, max(0, limit):limit + 3].any() or below.sum() > 0.25 * vox.solid[:, :, :k].sum():
        below[:] = False
    return below


def settle(w, tris, rounds, locked):
    """Smooth weights across the surface so no edge shears at a boundary."""
    n = len(w)
    e = np.concatenate([tris[:, [0, 1]], tris[:, [1, 2]], tris[:, [2, 0]]])
    e = np.unique(np.sort(e, 1), axis=0)
    a, b = np.r_[e[:, 0], e[:, 1]], np.r_[e[:, 1], e[:, 0]]
    degree = np.maximum(np.bincount(a, minlength=n), 1)[:, None]
    for _ in range(rounds):
        total = np.stack([np.bincount(a, w[b, k], n) for k in range(w.shape[1])], 1)
        new = 0.45 * w + 0.55 * total / degree
        w = np.where(locked[:, None], w, new)
    return w


def four(w):
    keep = np.argsort(-w, 1)[:, :4]
    out = np.zeros_like(w)
    np.put_along_axis(out, keep, np.take_along_axis(w, keep, 1), 1)
    out[out < 0.004] = 0
    return out / out.sum(1, keepdims=True)


def bind(body, rig, kind, joints, neck, trunk, vox, first_part):
    from common import triangles
    points, tris = coords(body.data), triangles(body.data)
    names, w = weights(kind, joints, neck, trunk, points, tris, vox)
    parts = np.arange(len(points)) >= first_part
    head = names.index("head")
    w[parts] = 0
    w[parts, head] = 1
    # The face is rigid: lids and teeth must never drift from the skin.
    solid_head = points[:, 2] > neck + (0.045 if kind == "biped" else 0.16)
    w = four(settle(w, tris, 8, parts | (solid_head & (w[:, head] > 0.98))))
    for i, name in enumerate(names):
        group = body.vertex_groups.new(name=name)
        ids = np.where(w[:, i] > 0)[0]
        for value in np.unique(np.round(w[ids, i], 3)):
            group.add(ids[np.round(w[ids, i], 3) == value].tolist(), float(value), "REPLACE")
    body.parent = rig
    mod = body.modifiers.new("Rig", "ARMATURE")
    mod.object = rig
    return names, w
