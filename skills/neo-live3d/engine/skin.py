"""Build the skeleton and bind skin with distances measured inside the body.

Distances run through solid voxels, so a hand resting on a thigh is far from
the leg bone and hair hanging beside the neck still belongs to the head.
"""
import bmesh
import bpy
import numpy as np
from mathutils import Vector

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


def bone_distance(J, neck, trunk, points, vox):
    """Distance through the solid body from every vertex to every bone."""
    bones = [b for b in plan("biped") if b[0] not in ("root", "head")]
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
    return bones, dist, cell


def weights(kind, joints, neck, trunk, points, tris, vox, apart=False):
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
    bones, dist, cell = bone_distance(J, neck, trunk, points, vox)
    for arm, rest, mine, along in arms(bones, dist, J, points, tris, trunk) if apart else ():
        # The shoulder itself keeps its soft blend.
        dist[np.ix_((along > 0.34) & ~mine & (dist[:, rest].min(1) < 1), arm)] = 9.0
        dist[np.ix_((along > CONTACT) & mine & (dist[:, arm].min(1) < 1), rest)] = 9.0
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


def whole(label, a, b, first, flip=False):
    """Arm and body are each one piece: give stray islands to what surrounds them."""
    label = ~label if flip else label
    group = np.where(label, np.arange(len(label)), -1)
    same = label[a] & label[b]
    for _ in range(600):
        n = group.copy()
        n[a[first]] = np.maximum(n[a[first]], np.maximum.reduceat(np.where(same, group[b], -1), first))
        if np.array_equal(n, group):
            break
        group = n
    names, count = np.unique(group[label], return_counts=True)
    if len(names):
        # Loose accessories touch nothing and keep their label.
        touching = np.unique(group[a[label[a] & ~label[b]]])
        stray = np.setdiff1d(np.intersect1d(names, touching), names[np.argmax(count)])
        label = label & ~np.isin(group, stray)
    return ~label if flip else label


def on_arm(points, tris, J, tag, dist, arm, rest, trunk):
    """Which skin is this arm's own, when hand and clothes touch?

    Voxels merge a hand with the hem it rests on. The surface does not: from
    skin that surely wraps the arm bone and skin that surely does not, labels
    spread along the surface and meet in the crease between the two.
    Returns (is arm, position along the arm 0..1)."""
    line = [J[f"{n}.{tag}"] for n in ("upper_arm", "forearm", "hand", "hand_end")]
    size = [np.linalg.norm(b - a) for a, b in zip(line, line[1:])]
    best, along, closest = np.full(len(points), np.inf), np.zeros(len(points)), points.copy()
    for i, (a, b) in enumerate(zip(line, line[1:])):
        t = np.clip((points - a) @ (b - a) / max(size[i] ** 2, 1e-12), 0, 1)
        c = a + t[:, None] * (b - a)
        r = np.linalg.norm(points - c, axis=1)
        m = r < best
        best[m], closest[m] = r[m], c[m]
        along[m] = ((sum(size[:i]) + t * size[i]) / sum(size))[m]
    e1, e2 = points[tris[:, 1]] - points[tris[:, 0]], points[tris[:, 2]] - points[tris[:, 0]]
    face, normal = np.cross(e1, e2), np.zeros_like(points)
    for k in range(3):
        for ax in range(3):
            normal[:, ax] += np.bincount(tris[:, k], face[:, ax], len(points))
    normal /= np.maximum(np.linalg.norm(normal, axis=1, keepdims=True), 1e-12)
    facing = ((points - closest) * normal).sum(1) / np.maximum(best, 1e-9)
    near = dist[:, arm].min(1) < dist[:, rest].min(1)
    wraps = near & (facing > 0.45)
    thick = np.zeros(len(points))
    for lo in np.arange(0, 1, 0.1):
        here = (along >= lo) & (along <= lo + 0.1)
        ring = best[here & wraps]
        thick[here] = np.percentile(ring, 40) if len(ring) > 8 else 0.0
    sure = wraps & (best < 1.15 * thick)
    # Within the torso's own width, skin that looks sideways is clothes.
    wide = np.maximum(thick, 0.01)
    side = np.sign(line[3][0] - J["root"][0])
    out = (points[:, 0] - J["root"][0]) * side
    torso = (out < trunk + 0.012) & (along > 0.2)
    other = torso & ((normal[:, 0] * side > 0.3) | (best > 1.6 * wide))
    # Well outside the torso and turned away from the bone: a sleeve, an elbow.
    sure |= (out > trunk + 0.022) & (along > 0.25) & (facing > 0.2) & (best < 4 * wide)
    sure &= ~other
    e = np.unique(np.sort(np.concatenate([tris[:, [0, 1]], tris[:, [1, 2]], tris[:, [2, 0]]]), 1), axis=0)
    step, turn = points[e[:, 1]] - points[e[:, 0]], normal[e[:, 1]] - normal[e[:, 0]]
    # Crossing a concave crease is expensive, so the border settles there.
    cost = np.linalg.norm(step, axis=1) * (1 + 10 * np.clip(-(step * turn).sum(1) / np.maximum(
        np.linalg.norm(step, axis=1), 1e-9), 0, 1.5)) + 1e-6
    a, b, cost = np.r_[e[:, 0], e[:, 1]], np.r_[e[:, 1], e[:, 0]], np.r_[cost, cost]
    order = np.argsort(a, kind="stable")
    a, b, cost = a[order], b[order], cost[order]
    first = np.flatnonzero(np.r_[True, a[1:] != a[:-1]])
    far = []
    for seed in (sure, other):
        d = np.where(seed, 0.0, np.inf)
        for _ in range(400):
            n = d.copy()
            n[a[first]] = np.minimum(n[a[first]], np.minimum.reduceat(d[b] + cost, first))
            if np.array_equal(n, d):
                break
            d = n
        far.append(d)
    mine = whole(whole(far[0] < far[1], a, b, first), a, b, first, flip=True)
    if min((q[0] - J["root"][0]) * side for q in line[2:]) < trunk + 0.01:
        mine = near        # a hand on the belly: its side tells us nothing
    return mine, along


CONTACT = 0.45     # below this point of the arm, touching clothes is only contact


def arms(bones, dist, J, points, tris, trunk):
    order = [b[0] for b in bones]
    rest = [i for i, b in enumerate(order) if "arm" not in b and "hand" not in b]
    for tag in "LR":
        arm = [i for i, b in enumerate(order) if b in (f"upper_arm.{tag}", f"forearm.{tag}", f"hand.{tag}")]
        mine, along = on_arm(points, tris, J, tag, dist, arm, rest, trunk)
        yield arm, rest, mine, along


def free_arms(body, joints, neck, trunk, vox):
    """Generated hands are often welded to the hip they touch. Cut that weld and
    cap both sides, so a raised hand does not drag the clothes along."""
    from common import triangles
    points, tris = coords(body.data), triangles(body.data)
    J = {k: np.array(v, float) for k, v in joints.items()}
    bones, dist, _ = bone_distance(J, neck, trunk, points, vox)
    weld = np.zeros(len(tris), bool)
    for tag, (_, _, mine, along) in zip("LR", arms(bones, dist, J, points, tris, trunk)):
        if min(abs(J[f"{q}.{tag}"][0] - J["root"][0]) for q in ("hand", "hand_end")) < trunk + 0.01:
            continue
        # Elbow and wrist belong in the middle of the arm just found.
        for name, t in (("forearm", 0.44), ("hand", 0.76)):
            ring = points[mine & (np.abs(along - t) < 0.05)]
            if len(ring) > 20:
                lo, hi = np.percentile(ring, [4, 96], axis=0)
                better, old = (lo + hi) / 2, J[f"{name}.{tag}"]
                if np.linalg.norm(better - old) < 0.06:
                    joints[f"{name}.{tag}"] = [float(better[0]), float(better[1]), float(old[2])]
        weld |= (mine[tris].any(1) & ~mine[tris].all(1)) & (along[tris] > CONTACT).all(1)
    if not weld.any():
        return 0
    doomed = {tuple(sorted(t)) for t in tris[weld].tolist()}
    bm = bmesh.new()
    bm.from_mesh(body.data)
    faces = [f for f in bm.faces if tuple(sorted(v.index for v in f.verts)) in doomed]
    rim = {e for f in faces for e in f.edges}
    bmesh.ops.delete(bm, geom=faces, context="FACES_ONLY")
    rim = [e for e in rim if e.is_valid]
    bmesh.ops.delete(bm, geom=[e for e in rim if not e.link_faces], context="EDGES")
    rim = [e for e in rim if e.is_valid and len(e.link_faces) == 1]
    todo, uv = set(rim), bm.loops.layers.uv.active
    while todo:
        chain, front = [], [todo.pop()]
        while front:
            e = front.pop()
            chain.append(e)
            for v in e.verts:
                for q in v.link_edges:
                    if q in todo:
                        todo.remove(q)
                        front.append(q)
        if len(chain) < 3:
            continue
        middle = sum((v.co for e in chain for v in e.verts), Vector()) / (2 * len(chain))
        hub = bm.verts.new(middle)
        for e in chain:
            old = e.link_faces[0]
            loop = next(q for q in old.loops if q.edge == e)
            a, b = loop.vert, loop.link_loop_next.vert
            f = bm.faces.new((b, a, hub))
            f.material_index, f.smooth = old.material_index, True
            if uv:
                for q in f.loops:
                    q[uv].uv = loop[uv].uv
    bm.to_mesh(body.data)
    bm.free()
    body.data.update()
    return int(weld.sum())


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


def welded(joints, neck, trunk, points, tris, vox):
    """Would raising the arms drag clothes along, or tear at them?"""
    from motion import comfortable_reach
    names, w = weights("biped", joints, neck, trunk, points, tris, vox)
    J = {k: np.array(v, float) for k, v in joints.items()}
    bones, dist, _ = bone_distance(J, neck, trunk, points, vox)
    size = np.linalg.norm(np.cross(points[tris[:, 1]] - points[tris[:, 0]], points[tris[:, 2]] - points[tris[:, 0]]), axis=1) / 6
    area = sum(np.bincount(tris[:, k], size, len(points)) for k in range(3))
    for tag, (_, _, mine, along) in zip("LR", arms(bones, dist, J, points, tris, trunk)):
        pull = w[:, [names.index(f"{b}.{tag}") for b in ("upper_arm", "forearm", "hand")]].sum(1)
        shirt = ~mine & (along > 0.3) & (np.abs(points[:, 0] - J["root"][0]) < trunk)
        if (area * pull)[shirt].sum() > 0.0045:
            return True
    w = four(settle(w, tris, 8, np.zeros(len(points), bool)))
    return comfortable_reach(joints, points, tris, w) < 0.85


def bind(body, rig, kind, joints, neck, trunk, vox, first_part, apart=False):
    from common import triangles
    points, tris = coords(body.data), triangles(body.data)
    names, w = weights(kind, joints, neck, trunk, points, tris, vox, apart)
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
