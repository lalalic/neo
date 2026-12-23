"""Turn face.json pixels into exact feature curves on the measured surface."""
import numpy as np


def resample(points, n):
    p = np.asarray(points, float)
    d = np.r_[0, np.cumsum(np.linalg.norm(np.diff(p, axis=0), axis=1))]
    t = np.linspace(0, d[-1], n)
    return np.stack([np.interp(t, d, p[:, k]) for k in range(p.shape[1])], 1)


def lum(rgb):
    return rgb[..., :3] @ np.array([0.299, 0.587, 0.114])


def flood(mask, seed):
    """Connected region of a boolean image grown from seed pixels."""
    grown = np.zeros_like(mask)
    grown[seed & mask] = True
    while True:
        n = grown.copy()
        n[1:] |= grown[:-1]
        n[:-1] |= grown[1:]
        n[:, 1:] |= grown[:, :-1]
        n[:, :-1] |= grown[:, 1:]
        n &= mask
        if (n == grown).all():
            return grown
        grown = n


def painted_eye(image, eye):
    """Cartoon eyes are larger than a human detector's guess. If a compact
    non-skin shape surrounds the detected eye, use that whole shape."""
    ring = np.array(eye["upper"] + eye["lower"][::-1], float)
    lo, hi = ring.min(0), ring.max(0)
    c, w = (lo + hi) / 2, max(hi[0] - lo[0], 8.0)
    r = int(w * 1.15)
    x0, y0 = int(c[0]) - r, int(c[1]) - r
    if x0 < 0 or y0 < 0 or x0 + 2 * r >= image.shape[1] or y0 + 2 * r >= image.shape[0]:
        return None
    patch = image[y0:y0 + 2 * r, x0:x0 + 2 * r, :3].astype(float) / 255
    yy, xx = np.mgrid[0:2 * r, 0:2 * r]
    rad = np.hypot(xx - r, yy - r) / w
    # Skin just below the eye: brows and fringe live above it.
    under = (rad > 0.85) & (rad < 1.1) & (yy > r * 1.15)
    skin = np.median(patch[under], axis=0)
    noise = np.median(np.linalg.norm(patch[under] - skin, axis=1))
    mask = np.linalg.norm(patch - skin, axis=2) > max(0.13, 4 * noise)
    shape = flood(mask, rad < 0.18)
    ys, xs = np.where(shape)
    if len(xs) < 0.15 * w * w:
        return None
    a, b = (np.ptp(xs) + 1) / 2, (np.ptp(ys) + 1) / 2
    m = np.array([xs.min() + a, ys.min() + b])
    fill = len(xs) / (np.pi * a * b)
    touches = xs.min() == 0 or ys.min() == 0 or xs.max() == 2 * r - 1 or ys.max() == 2 * r - 1
    human = hi[1] - lo[1]
    if touches or not 0.80 < fill < 1.2 or 2 * b < 1.25 * human or not 0.6 < a / b < 2.2:
        return None
    m += [x0, y0]
    sign = 1 if eye["upper"][-1][0] > eye["upper"][0][0] else -1   # inner -> outer
    t = np.linspace(np.pi, 0, 17)
    arc = lambda s: np.stack([m[0] + sign * a * np.cos(t), m[1] + s * b * np.sin(t)], 1).tolist()
    return {**eye, "upper": arc(-1), "lower": arc(1), "painted": True}


def drawn_mouth(image, face):
    """A cartoon mouth is ink on skin, often away from where a human detector
    expects lips. Returns its centre line, or None for real lips."""
    mouth = face["mouth"]
    ring = np.array(mouth["outer_upper"] + mouth["outer_lower"], float)
    lo, hi = ring.min(0), ring.max(0)
    w, c = hi[0] - lo[0], (lo + hi) / 2
    eyes = [np.mean(e["lower"], axis=0)[1] for e in face["eyes"].values()]
    top = int(max(c[1] - 0.75 * w, np.mean(eyes) + 0.55 * (c[1] - np.mean(eyes)) if eyes else 0))
    x0, x1 = int(max(0, c[0] - 0.95 * w)), int(min(image.shape[1], c[0] + 0.95 * w))
    y1 = int(min(image.shape[0], c[1] + 0.55 * w))
    patch = image[top:y1, x0:x1, :3].astype(float) / 255
    if min(patch.shape[:2]) < 8:
        return None
    skin = np.median(patch.reshape(-1, 3), axis=0)
    ink = lum(patch) < 0.62 * lum(skin)
    best = None
    left = ink.copy()
    while left.any():
        seed = np.zeros_like(left)
        seed[tuple(np.argwhere(left)[0])] = True
        part = flood(left, seed)
        left &= ~part
        ys, xs = np.where(part)
        wide, tall = np.ptp(xs) + 1, np.ptp(ys) + 1
        edge = xs.min() == 0 or xs.max() == part.shape[1] - 1 or ys.max() == part.shape[0] - 1
        middle = abs((xs.min() + xs.max()) / 2 + x0 - c[0]) < 0.3 * w
        if edge or not middle or wide < 0.4 * w or tall > 0.65 * wide:
            continue
        if best is None or wide > np.ptp(np.where(best)[1]) + 1:
            best = part
    if best is None:
        return None
    cols = np.where(best.any(0))[0]
    cols = cols[max(1, len(cols) // 50):-max(1, len(cols) // 50)]
    rows = np.arange(best.shape[0])[:, None]
    ys = (best[:, cols] * rows).sum(0) / best[:, cols].sum(0)
    n = max(3, len(cols) // 14) | 1
    ys = np.convolve(np.pad(ys, n // 2, "edge"), np.ones(n) / n, "valid")
    return resample(np.stack([cols + x0, ys + top], 1), 41).tolist()


def visible_seam(image, line):
    """Is there really something drawn or folded along this line?"""
    p = np.rint(resample(line, 41)[4:-4]).astype(int)
    at = lambda dy: lum(image[np.clip(p[:, 1] + dy, 0, image.shape[0] - 1), p[:, 0]].astype(float) / 255)
    span = max(4, int(0.10 * (p[-1, 0] - p[0, 0])))
    here = np.minimum.reduce([at(d) for d in (-1, 0, 1)])
    return float(np.mean(here < 0.94 * np.maximum(at(-span), at(span)))) > 0.6


def lip_line(image, mouth):
    """The seam between the lips: darkest smooth path from corner to corner."""
    up, low = np.array(mouth["inner_upper"], float), np.array(mouth["inner_lower"], float)
    top, bottom = np.array(mouth["outer_upper"], float), np.array(mouth["outer_lower"], float)
    guess = (resample(up, 41) + resample(low, 41)) / 2
    x0, x1 = guess[0, 0], guess[-1, 0]
    xs = np.arange(int(np.ceil(x0)), int(x1) + 1)
    if len(xs) < 12:
        return guess.tolist()
    mid = np.interp(xs, guess[:, 0], guess[:, 1])
    t = np.interp(xs, resample(top, 41)[:, 0], resample(top, 41)[:, 1])
    b = np.interp(xs, resample(bottom, 41)[:, 0], resample(bottom, 41)[:, 1])
    reach = int(max(4, 0.6 * np.max(b - t)))
    offs = np.arange(-reach, reach + 1)
    rows = np.clip(np.rint(mid)[:, None].astype(int) + offs, 0, image.shape[0] - 1)
    light = lum(image[rows, xs[:, None]].astype(float) / 255)
    cost = light - light.min() + 0.10 * (offs / reach) ** 2
    for i in range(1, len(xs)):
        prev = cost[i - 1]
        best = np.minimum.reduce([prev, np.r_[np.inf, prev[:-1]] + 0.004, np.r_[prev[1:], np.inf] + 0.004])
        cost[i] += best
    k = int(np.argmin(cost[-1]))
    path = [k]
    for i in range(len(xs) - 1, 0, -1):
        c = [(cost[i - 1][q] + 0.004 * abs(q - k), q) for q in (k - 1, k, k + 1) if 0 <= q < len(offs)]
        k = min(c)[1]
        path.append(k)
    ys = np.rint(mid) + offs[np.array(path[::-1])]
    n = max(3, len(xs) // 12) | 1
    ys = np.convolve(np.pad(ys, n // 2, "edge"), np.ones(n) / n, "valid")
    # Keep the seam inside the detected lips.
    ys = np.clip(ys, t - 2, b + 2)
    return resample(np.stack([xs, ys], 1), 41).tolist()


def placed(marks):
    """Face marks a person or agent placed on face.png -> face.json.
    {"eyes": {"L": [cx, cy, rx, ry], "R": [...]}, "mouth": [[x, y], ...]}
    L is the character's own left, on the viewer's right."""
    out = {"found": True, "method": "placed", "votes": 0, "eyes": {}}
    t = np.linspace(np.pi, 0, 17)
    for k, (cx, cy, rx, ry) in (marks.get("eyes") or {}).items():
        s = 1 if k == "L" else -1
        arc = lambda v: np.stack([cx + s * rx * np.cos(t), cy + v * ry * np.sin(t)], 1).tolist()
        out["eyes"][k] = {"upper": arc(-1), "lower": arc(1), "painted": True}
    if len(out["eyes"]) == 1:
        raise ValueError("mark both eyes or neither")
    mouth = marks.get("mouth")
    if mouth:
        line = sorted(([float(x), float(y)] for x, y in mouth))
        out["mouth"] = {"line": resample(line, 41).tolist()}
    if not out["eyes"] and not mouth:
        raise ValueError("no eyes or mouth marked")
    eyes = [np.mean(e["upper"] + e["lower"], axis=0) for e in out["eyes"].values()]
    span = abs(eyes[0][0] - eyes[1][0]) if len(eyes) == 2 else 0
    wide = np.ptp([p[0] for p in mouth]) if mouth else 0
    out["width"] = float(marks.get("width") or max(2.1 * span, 2.2 * wide))
    return out


def resolve(face, image, view):
    """World-space (x, z) curves for the rig, or None without a usable face."""
    if not face.get("found"):
        return None
    size, scale, centre = view["size"], view["scale"], view["centre"]

    def world(points):
        p = np.asarray(points, float)
        return np.stack([centre[0] + (p[..., 0] / size - 0.5) * scale,
                         centre[2] + (0.5 - p[..., 1] / size) * scale], -1)

    eyes = {}
    placed = face.get("method") == "placed"
    refined = {} if placed else {k: painted_eye(image, e) for k, e in face.get("eyes", {}).items()}
    use = len(refined) == 2 and all(refined.values())
    for k, e in face.get("eyes", {}).items():
        e = refined[k] if use else e
        up, low = world(resample(e["upper"], 17)), world(resample(e["lower"], 17))
        eyes[k] = {"upper": up, "lower": low, "painted": bool(e.get("painted")),
                   "brow": world(e["brow"]) if e.get("brow") else None}
    out = {"eyes": eyes, "width": face["width"] / size * scale,
           "chin": world(face["chin"]) if face.get("chin") else None}
    if face.get("mouth"):
        line = face["mouth"].get("line")
        if not line:
            line = drawn_mouth(image, face) or lip_line(image, face["mouth"])
            if not visible_seam(image, line):
                line = None
        if line:
            out["mouth"] = world(resample(line, 41))
    return out
