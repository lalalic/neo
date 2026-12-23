"""Open a mouth: cut a skin mesh along the painted line between its lips."""
import heapq

import bmesh
import numpy as np


def cut(body, line, surface):
    """Returns (upper, lower, side) or None. upper/lower list the seam's
    vertices from the viewer's left to right; side[v] is +1/-1 for vertices
    that belong to the upper/lower lip area and 0 elsewhere."""
    f = lambda x: float(np.interp(x, line[:, 0], line[:, 1]))
    x0, x1 = line[0, 0], line[-1, 0]
    width = x1 - x0
    bm = bmesh.new()
    bm.from_mesh(body.data)
    # Layers first: adding one later would invalidate every element reference.
    top, bottom = bm.faces.layers.int.new("seam_top"), bm.faces.layers.int.new("seam_low")
    order = bm.verts.layers.int.new("seam_order")

    def visible(v, slack):
        y = surface.y(v.co.x, v.co.z)
        return y is not None and v.co.y - y < slack

    zone = {v for v in bm.verts if x0 - 0.12 * width < v.co.x < x1 + 0.12 * width
            and abs(v.co.z - f(v.co.x)) < 0.17 * width and visible(v, 0.16 * width)}
    if len(zone) < 60:
        bm.free()
        return None
    on = insert(bm, zone, f, x0, x1)
    zone |= on
    path = trace(zone, line, f, width)
    if path is None:
        bm.free()
        return None
    relax(path, 4)

    # Facing the viewer, a face above the seam runs left -> right along it.
    seam = []
    for i, (a, b) in enumerate(zip(path, path[1:])):
        edge = bm.edges.get((a, b))
        seam.append(edge)
        for loop in edge.link_loops:
            loop.face[top if loop.vert is a else bottom] = 1
    for i, v in enumerate(path):
        v[order] = i + 1
    bmesh.ops.split_edges(bm, edges=seam)
    n = len(path)
    upper, lower = [None] * n, [None] * n
    for v in bm.verts:
        i = v[order] - 1
        if i < 0:
            continue
        if any(fc[top] for fc in v.link_faces):
            upper[i] = v
        if any(fc[bottom] for fc in v.link_faces):
            lower[i] = v
    if any(v is None for v in upper + lower) or any(u is l for u, l in zip(upper[1:-1], lower[1:-1])):
        bm.free()
        return None
    side = label(upper, lower, 0.42 * width)
    bm.verts.index_update()
    result = ([v.index for v in upper], [v.index for v in lower])
    sides = np.zeros(len(bm.verts), int)
    for v, s in side.items():
        sides[v.index] = s
    for layer in (top, bottom):
        bm.faces.layers.int.remove(layer)
    bm.verts.layers.int.remove(bm.verts.layers.int["seam_order"])
    bm.to_mesh(body.data)
    bm.free()
    return (*result, sides)


def insert(bm, zone, f, x0, x1):
    """Embed the exact line in the triangles it crosses."""
    on = set()
    for v in zone:
        s = v.co.z - f(v.co.x)
        if x0 <= v.co.x <= x1 and abs(s) < 0.18 * min(e.calc_length() for e in v.link_edges):
            v.co.z -= s
            on.add(v)
    for e in list({e for v in zone for e in v.link_edges}):
        a, b = e.verts
        if a not in zone or b not in zone or a in on or b in on:
            continue
        sa, sb = a.co.z - f(a.co.x), b.co.z - f(b.co.x)
        if sa * sb >= 0:
            continue
        lo, hi = 0.0, 1.0
        for _ in range(22):
            t = (lo + hi) / 2
            p = a.co.lerp(b.co, t)
            if (p.z - f(p.x)) * sa > 0:
                lo = t
            else:
                hi = t
        if x0 <= a.co.lerp(b.co, t).x <= x1:
            on.add(bmesh.utils.edge_split(e, a, t)[1])
    for face in list({fc for v in on for fc in v.link_faces}):
        marks = [v for v in face.verts if v in on]
        if len(marks) == 2 and bm.edges.get(marks) is None:
            bmesh.utils.face_split(face, marks[0], marks[1])
    bmesh.ops.triangulate(bm, faces=list({fc for v in on for fc in v.link_faces if len(fc.verts) > 3}))
    return on


def trace(zone, line, f, width):
    """Cheapest edge path between the mouth corners, hugging the line."""
    inside = [v for v in zone if all(len(e.link_faces) == 2 for e in v.link_edges)]
    if not inside:
        return None
    allowed = set(inside)

    def nearest(q):
        return min(inside, key=lambda v: (v.co.x - q[0]) ** 2 + (v.co.z - q[1]) ** 2)

    start, goal = nearest(line[0]), nearest(line[-1])
    best, back, heap, tie = {start: 0.0}, {}, [(0.0, 0, start)], 0
    while heap:
        d, _, v = heapq.heappop(heap)
        if v is goal:
            break
        if d > best[v]:
            continue
        for e in v.link_edges:
            o = e.other_vert(v)
            if o not in allowed:
                continue
            off = max(abs(o.co.z - f(o.co.x)), abs(v.co.z - f(v.co.x))) / (0.02 * width)
            c = d + e.calc_length() * (1 + 6 * off * off)
            if c < best.get(o, 1e18):
                best[o], back[o] = c, v
                tie += 1
                heapq.heappush(heap, (c, tie, o))
    if goal not in back:
        return None
    path = [goal]
    while path[-1] is not start:
        path.append(back[path[-1]])
    path.reverse()
    if len(path) < 10 or path[-1].co.x - path[0].co.x < 0.8 * width:
        return None
    return path


def relax(path, rounds):
    for _ in range(rounds):
        old = [v.co.copy() for v in path]
        for i in range(1, len(path) - 1):
            path[i].co = old[i] * 0.5 + (old[i - 1] + old[i + 1]) * 0.25


def label(upper, lower, reach):
    """Which lip does skin belong to? Whichever rim reaches it first."""
    heap, done, tie = [], {}, 0
    for rim, s in ((upper, 1), (lower, -1)):
        for v in rim[1:-1]:
            tie += 1
            heapq.heappush(heap, (0.0, tie, v, s))
    while heap:
        d, _, v, s = heapq.heappop(heap)
        if v in done:
            continue
        done[v] = s
        for e in v.link_edges:
            o = e.other_vert(v)
            c = d + e.calc_length()
            if o not in done and c < reach:
                tie += 1
                heapq.heappush(heap, (c, tie, o, s))
    return done
