"""Likeness, second look: what is this toy made of, and where is what?

A small vision model on this machine names materials in the owner's photos and
points at parts of the model's own pictures. It is often right and sometimes
absurd, so it only suggests: every box must hold something that really looks
different from its surroundings, in a place a face or part can be. Whatever
fails is left out and that part of the toy stays as generated.

  observe.py WORK PHOTO [PHOTO ...]     writes WORK/look.json, look-map.npz, seen.png
"""
import base64
import hashlib
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import time
import urllib.request

import cv2
import numpy as np

REPO = "unsloth/Qwen3.5-4B-GGUF"
MODEL, SIGHT = "Qwen3.5-4B-Q4_K_M.gguf", "mmproj-BF16.gguf"
VIEWS = ("front", "left", "back", "right")
AHEAD = ((1, 1), (0, -1), (1, -1), (0, 1))     # axis and sign that point away from each view's camera
MATERIALS = ["fur_or_plush", "smooth_fabric", "knitted", "rubber_or_vinyl", "hard_plastic", "wood", "metal", "other"]
PILE = {"velvet": 0.010, "short": 0.020, "medium": 0.034, "long": 0.050}
SHOWN = 896                               # picture edge the model sees; at 640 it misses small faces
COATS = ["white_or_cream", "grey", "black", "brown", "other"]
SHINE = {"matte": 0.85, "satin": 0.50, "glossy": 0.30}

SMOOTH = {"rubber_or_vinyl": 0.42, "hard_plastic": 0.36, "metal": 0.36, "wood": 0.6}      # never duller than this


def weights():
    """The two model files, or None. Never downloads."""
    places = [os.environ.get("NEO_LIVE3D_EYES")]
    hub = Path(os.environ.get("HF_HOME", Path.home() / ".cache/huggingface")) / "hub"
    places += sorted((hub / ("models--" + REPO.replace("/", "--")) / "snapshots").glob("*"))
    for p in places:
        if p and (Path(p) / MODEL).exists() and (Path(p) / SIGHT).exists():
            return Path(p) / MODEL, Path(p) / SIGHT
    return None


def server():
    return shutil.which("llama-server") or next((p for p in ("/opt/homebrew/bin/llama-server", "/usr/local/bin/llama-server")
                                                 if Path(p).exists()), None)


class Eyes:
    """The vision model, alive only while one toy is being looked at."""

    def __init__(self, log):
        model, sight = weights()
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            self.port = s.getsockname()[1]
        self.log = open(log, "w")
        self.saved = os.environ.get("NEO_LIVE3D_EYES_REPLAY")     # tests answer from a folder
        self.job = subprocess.Popen([server(), "-m", model, "--mmproj", sight, "--jinja", "--host", "127.0.0.1", "--port",
                                     str(self.port), "-c", "8192", "--no-warmup", "-np", "1", "-ngl", "99"],
                                    stdout=self.log, stderr=subprocess.STDOUT)

    def __enter__(self):
        end = time.monotonic() + 90
        while time.monotonic() < end and self.job.poll() is None:
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{self.port}/health", timeout=2)
                return self
            except OSError:
                time.sleep(0.3)
        self.__exit__()
        raise RuntimeError("vision model did not start")

    def __exit__(self, *_):
        self.job.terminate()
        try:
            self.job.wait(10)
        except subprocess.TimeoutExpired:
            self.job.kill()
        self.log.close()

    def ask(self, images, text, schema):
        parts = []
        for im in images:
            data = cv2.imencode(".jpg", im, [cv2.IMWRITE_JPEG_QUALITY, 92])[1].tobytes()
            parts.append({"type": "image_url", "image_url": {"url": "data:image/jpeg;base64," + base64.b64encode(data).decode()}})
        body = {"messages": [{"role": "user", "content": [*parts, {"type": "text", "text": text}]}], "temperature": 0,
                "max_tokens": 600, "chat_template_kwargs": {"enable_thinking": False},
                "response_format": {"type": "json_schema", "json_schema": {"name": "seen", "strict": True, "schema": schema}}}
        data = json.dumps(body).encode()
        note = Path(self.saved) / f"{hashlib.sha256(data).hexdigest()[:20]}.json" if self.saved else None
        if note and note.exists():
            return json.loads(note.read_text())
        call = urllib.request.Request(f"http://127.0.0.1:{self.port}/v1/chat/completions", data,
                                      {"Content-Type": "application/json"})
        with urllib.request.urlopen(call, timeout=180) as r:
            answer = json.loads(json.load(r)["choices"][0]["message"]["content"])
        if note:
            note.write_text(json.dumps(answer))
        return answer


def record(**fields):
    return {"type": "object", "additionalProperties": False, "required": list(fields), "properties": fields}


def boxes(labels):
    label = {"enum": labels} if labels else {"type": "string", "maxLength": 30}
    box = {"type": "array", "items": {"type": "integer", "minimum": 0, "maximum": 1000}, "minItems": 4, "maxItems": 4}
    return {"type": "array", "maxItems": 8, "items": record(label=label, bbox_2d=box)}


TOY = record(toy={"type": "string", "maxLength": 80}, body_material={"enum": MATERIALS}, pile={"enum": ["none", *PILE]},
             coat_colours={"type": "array", "maxItems": 3, "items": {"enum": COATS}}, shine={"enum": list(SHINE)}, eyes={"enum": ["none", "glossy_beads", "printed_or_painted", "stitched"]},
             other_parts={"type": "array", "maxItems": 6, "items": {"type": "string", "maxLength": 40}})


def photo(path):
    im = cv2.imread(str(path), cv2.IMREAD_COLOR)
    if im is None:
        raise ValueError("photo cannot be read")
    return shrink(im, 640)


def shrink(im, edge=SHOWN):
    f = min(1.0, edge / max(im.shape[:2]))
    return cv2.resize(im, None, fx=f, fy=f, interpolation=cv2.INTER_AREA)


def lab(im):
    return cv2.cvtColor(im.astype(np.float32) / 255, cv2.COLOR_BGR2LAB)


def pixels(found, w, h, off=(0, 0)):
    """Model answer (0-1000) -> (label, x0, y0, x1, y1) in picture pixels."""
    out = []
    for f in found:
        x0, y0, x1, y1 = f["bbox_2d"]
        if x1 - x0 > 4 and y1 - y0 > 4:
            out.append((f["label"], off[0] + x0 * w / 1000, off[1] + y0 * h / 1000, off[0] + x1 * w / 1000, off[1] + y1 * h / 1000))
    return out


def blob(colour, solid, box, grow=0.45, least=14):
    """The compact shape inside a box that differs from what surrounds it."""
    _, x0, y0, x1, y1 = box
    w, h = x1 - x0, y1 - y0
    X0, Y0 = int(max(0, x0 - grow * w)), int(max(0, y0 - grow * h))
    X1, Y1 = int(min(colour.shape[1], x1 + grow * w)), int(min(colour.shape[0], y1 + grow * h))
    patch, ok = colour[Y0:Y1, X0:X1], solid[Y0:Y1, X0:X1]
    yy, xx = np.mgrid[Y0:Y1, X0:X1]
    ring = ok & ((xx < x0) | (xx > x1) | (yy < y0) | (yy > y1))
    if ring.sum() < 20:
        return None
    far = np.linalg.norm(patch - np.median(patch[ring], axis=0), axis=2)
    noise = np.median(far[ring])
    mask = (ok & (far > max(least, 3.5 * noise))).astype(np.uint8)
    mask = cv2.morphologyEx(mask, cv2.MORPH_CLOSE, np.ones((3, 3), np.uint8))
    n, name, stats, centre = cv2.connectedComponentsWithStats(mask)
    best, score = None, 0
    for i in range(1, n):
        bx, by, bw, bh, area = stats[i]
        inside = (name == i) & (xx >= x0) & (xx <= x1) & (yy >= y0) & (yy <= y1)
        if inside.sum() < 0.55 * area:
            continue
        if inside.sum() > score:
            best, score = i, inside.sum()
    if best is None or score < 0.10 * w * h:
        return None
    full = np.zeros(solid.shape, bool)
    full[Y0:Y1, X0:X1] = name == best
    bx, by, bw, bh, _ = stats[best]
    return {"mask": full, "box": (X0 + bx, Y0 + by, X0 + bx + bw, Y0 + by + bh), "contrast": float(np.median(far[name == best]))}


def face(eyes, picture, colour, solid):
    """Eyes, nose and mouth on the front picture, each one checked."""
    size = picture.shape[0]
    text = ("Locate the face of this toy: each eyeball (only the eye itself, not a coloured patch around it), the nose, "
            "and the mouth or beak. Output bbox_2d for each one that is really visible.")
    kinds = boxes(["eye", "nose", "mouth", "beak"])
    first = pixels(eyes.ask([shrink(picture)], text, kinds), size, size)
    if not first:
        return {}, ["no face seen"]
    b = np.array([f[1:] for f in first])
    c, half = (b[:, :2].min(0) + b[:, 2:].max(0)) / 2, 0.75 * max((b[:, 2:].max(0) - b[:, :2].min(0)).max(), 0.16 * size)
    x0, y0 = np.clip(c - half, 0, size - 2).astype(int)
    x1, y1 = np.clip(c + half, 2, size).astype(int)
    near = cv2.resize(picture[y0:y1, x0:x1], (768, round(768 * (y1 - y0) / (x1 - x0))), interpolation=cv2.INTER_CUBIC)
    close = pixels(eyes.ask([near], text, kinds), x1 - x0, y1 - y0, (x0, y0))
    out, notes = {}, []
    for found in (close, first):               # the closer look wins when it holds up
        pair = [f for f in found if f[0] == "eye"]
        if "eyes" not in out and len(pair) >= 2:
            pair = sorted(pair, key=lambda f: -(f[3] - f[1]) * (f[4] - f[2]))[:2]
            seen = [blob(colour, solid, f) for f in sorted(pair, key=lambda f: f[1])]
            if all(seen):
                (ax0, ay0, ax1, ay1), (bx0, by0, bx1, by1) = seen[0]["box"], seen[1]["box"]
                aw, bw, gap = ax1 - ax0, bx1 - bx0, (bx0 + bx1 - ax0 - ax1) / 2
                level = abs((ay0 + ay1) - (by0 + by1)) / 2 < 0.35 * gap
                if level and max(aw, bw) < 2.2 * min(aw, bw) and gap > 1.1 * max(aw, bw) and max(aw, bw) < 0.16 * size:
                    out["eyes"] = {"R": seen[0], "L": seen[1]}    # the toy's right is on the picture's left
        for kind in ("nose", "mouth", "beak"):
            for f in found:
                if f[0] == kind and kind not in out:
                    s = blob(colour, solid, f, 0.3)
                    if s:
                        out[kind] = s
    if "eyes" not in out:
        return {k: v for k, v in out.items() if k == "nose"}, ["no trustworthy eyes"]
    centre = lambda s: np.array([(s["box"][0] + s["box"][2]) / 2, (s["box"][1] + s["box"][3]) / 2])
    l, r = centre(out["eyes"]["L"]), centre(out["eyes"]["R"])
    gap, mid = l[0] - r[0], (l + r) / 2
    for kind in ("nose", "mouth", "beak"):
        if kind in out:
            d = centre(out[kind]) - mid
            wide = out[kind]["box"][2] - out[kind]["box"][0]
            if abs(d[0]) > 0.35 * gap or not 0.05 * gap < d[1] < 1.6 * gap or wide > 1.9 * gap:
                notes.append(f"{kind} not believable")
                del out[kind]
    if "beak" not in out:
        for kind in ("mouth", "nose"):
            if kind in out:
                x0, y0, x1, y1 = out[kind]["box"]
                hue = np.median(colour[out[kind]["mask"]], axis=0)
                if out[kind]["mask"].sum() > 0.5 * (x1 - x0) * (y1 - y0) and x1 - x0 > 0.55 * gap and np.hypot(*hue[1:]) > 35:
                    out["beak"] = out.pop(kind)
                    break
    if "beak" in out:
        out.pop("nose", None)
        out.pop("mouth", None)
    return out, notes


def line(shape, beak):
    """Points along the lips: through the ink, or across a beak's corners."""
    ys, xs = np.nonzero(shape["mask"])
    x0, x1 = np.percentile(xs, 2), np.percentile(xs, 98)
    if beak:
        rows = np.bincount(ys, minlength=shape["mask"].shape[0])
        y = float(np.median(np.flatnonzero(rows > 0.97 * rows.max())))
        return [[x0 + (x1 - x0) * t, y] for t in (0.03, 0.25, 0.5, 0.75, 0.97)]
    at = np.linspace(x0, x1, 9)
    reach = max(1.5, (x1 - x0) / 24)
    return [[float(x), float(np.mean(ys[np.abs(xs - x) <= reach]))] for x in at if (np.abs(xs - x) <= reach).any()]


def main_colours(colour, solid, skip):
    """Colours that cover a real share of the toy."""
    px = np.concatenate([c[s & ~k] for c, s, k in zip(colour, solid, skip)]).astype(np.float32)
    px = px[np.random.default_rng(5).permutation(len(px))[:30000]]
    cv2.setRNGSeed(5)
    _, name, centre = cv2.kmeans(px, min(7, len(px)), None, (3, 40, 0.5), 3, cv2.KMEANS_PP_CENTERS)
    share = np.bincount(name.ravel(), minlength=len(centre)) / len(px)
    # Shades of one colour count together: a folded cloth has many.
    keep = []
    for i in np.argsort(-share):
        near = np.linalg.norm((centre - centre[i]) * [0.5, 1, 1], axis=1) < 16
        if share[near].sum() > 0.07:
            keep.append(centre[i])
    return np.array(keep)


def unlike(colour, mains):
    d = np.stack([np.linalg.norm((colour - m) * [0.55, 1, 1], axis=2) for m in mains])
    return d.min(0)


def sheets(z, ok, step=0.011):
    """Continuous surfaces of one view, split where the depth jumps."""
    z = np.where(ok, z, 9.0).astype(np.float32)
    jump = (cv2.dilate(z, np.ones((3, 3), np.uint8)) - cv2.erode(z, np.ones((3, 3), np.uint8))) > 2 * step
    return cv2.connectedComponents((ok & ~jump).astype(np.uint8), connectivity=4)


def own_surface(z, ok, box, sure=None, body=None):
    """A part standing free of the body is a sheet that ends inside its box."""
    x0, y0, x1, y1 = box
    inside = np.zeros(ok.shape, bool)
    inside[y0:y1, x0:x1] = True
    count, name = sheets(z, ok)
    total = np.bincount(name.ravel(), minlength=count)
    within = np.bincount(name[inside], minlength=count)
    if sure is None:
        mine = (within > 0.9 * total) & (total > 0.05 * (x1 - x0) * (y1 - y0))
    else:
        near = cv2.dilate(sure.astype(np.uint8), np.ones((7, 7), np.uint8)) > 0
        a, b = np.bincount(name[near], minlength=count), np.bincount(name[body], minlength=count)
        mine = (a > 12) & (a > 4 * b) & (total < 0.35 * ok.sum())
    mine[0] = False
    got = mine[name]
    if sure is None and got.sum() < 0.30 * (inside & ok).sum():
        return None
    if not got.any():
        return None
    return cv2.dilate(got.astype(np.uint8), np.ones((3, 3), np.uint8)).astype(bool) & ok


def cut_out(colour, solid, depth, box, cell):
    """The attached part inside a box, told apart by colour and by standing out
    from the body. Returns a mask, or None when nothing separate is there."""
    x0, y0, x1, y1 = box
    w, h = x1 - x0, y1 - y0
    m = int(0.35 * max(w, h)) + 4
    X0, Y0, X1, Y1 = max(0, x0 - m), max(0, y0 - m), min(solid.shape[1], x1 + m), min(solid.shape[0], y1 + m)
    c, ok, z = colour[Y0:Y1, X0:X1], solid[Y0:Y1, X0:X1], depth[Y0:Y1, X0:X1].copy()
    if not ok.any():
        return None
    z = z.astype(np.float32)
    # Height above the body: the body is what remains after shaving off bumps smaller than the box.
    k = int(0.55 * min(w, h)) | 1
    behind = cv2.dilate(np.where(ok, z, -9).astype(np.float32), np.ones((k, k), np.uint8))     # empty air is not body
    behind = np.where(behind < -8, float(np.median(z[ok])), behind).astype(np.float32)
    rise = np.where(ok, np.clip((cv2.GaussianBlur(behind, (k, k), 0) - z) / cell, 0, 30), 0)
    look = np.stack([np.clip(c[..., 0] * 1.4, 0, 255), np.clip(128 + 3.2 * c[..., 1] + 1.2 * c[..., 2], 0, 255), rise * 8], 2).astype(np.uint8)
    held = np.zeros(ok.shape, bool)
    held[y0 - Y0:y1 - Y0, x0 - X0:x1 - X0] = True
    if not (ok & held).any() or not (ok & ~held).any():
        return None
    tint = np.linalg.norm(np.percentile(c[ok & held][:, 1:], (15, 50, 85), axis=0) - np.median(c[ok & ~held][:, 1:], axis=0), axis=1)
    if tint.max() > 9:                         # it has a colour of its own; light and folds only mislead
        look = np.clip(np.stack([128 + 6 * c[..., 1], 128 + 6 * c[..., 1], 128 + 4 * c[..., 2]], 2), 0, 255).astype(np.uint8)
    mask = np.full(ok.shape, cv2.GC_BGD, np.uint8)
    mask[y0 - Y0:y1 - Y0, x0 - X0:x1 - X0] = cv2.GC_PR_FGD
    mask[~ok] = cv2.GC_BGD
    if (mask == cv2.GC_PR_FGD).sum() < 60 or (ok & (mask == cv2.GC_BGD)).sum() < 60:
        return None
    # Only toy pixels may teach the model what "body" looks like.
    look[~ok] = np.median(look[ok & (mask == cv2.GC_BGD)], axis=0)
    cv2.setRNGSeed(5)
    cv2.grabCut(look, mask, None, np.zeros((1, 65)), np.zeros((1, 65)), 6, cv2.GC_INIT_WITH_MASK)
    got = ((mask == cv2.GC_PR_FGD) | (mask == cv2.GC_FGD)) & ok
    share = got.sum() / max(1, (ok[y0 - Y0:y1 - Y0, x0 - X0:x1 - X0]).sum())
    if not 0.12 < share < 0.985:
        return None
    # Close pinholes and drop crumbs, but keep real openings such as a ring's.
    n = max(3, int(0.03 * min(w, h)) | 1)
    got = cv2.morphologyEx(got.astype(np.uint8), cv2.MORPH_OPEN, np.ones((3, 3), np.uint8))
    got = cv2.morphologyEx(got, cv2.MORPH_CLOSE, np.ones((n, n), np.uint8)) & ok
    for value, least in ((1, 0.02), (0, 0.012)):
        count, name, stats, _ = cv2.connectedComponentsWithStats((got == value).astype(np.uint8), connectivity=4)
        for j in range(1, count):
            if stats[j, 4] < least * w * h:
                got[(name == j) & ok] = 1 - value
    got = got > 0
    full = np.zeros(solid.shape, bool)
    full[Y0:Y1, X0:X1] = got
    return full


def parts(eyes, pictures, colour, solid, points, names, feats):
    """Which pixels are not body material, in all four views."""
    size = pictures[0].shape[0]
    listed = {}
    hint = f" For example: {', '.join(names)}." if names else ""
    for i in (0, 2):
        text = ("The body of this toy is covered by one main material. Locate every part that is NOT made of the body material, "
                f"such as clothes, ribbons, flowers, straps, tags or rings.{hint} Do not list body parts, eyes, nose or mouth. "
                "Output bbox_2d and label, or an empty list.")
        # A box over most of the toy is the toy.
        area = solid[i].sum()
        listed[i] = [f for f in pixels(eyes.ask([shrink(pictures[i])], text, boxes(None)), size, size)
                     if (f[3] - f[1]) * (f[4] - f[2]) < 0.62 * area]
    skip = [np.zeros((size, size), bool) for _ in VIEWS]
    for i, found in listed.items():
        for _, x0, y0, x1, y1 in found:
            skip[i][int(y0):int(y1), int(x0):int(x1)] = True
    mains = main_colours(colour, solid, skip)
    # Depth away from the camera of each view, in the pictures' own pixels.
    ahead = AHEAD
    depth = [cv2.resize(np.nan_to_num(p[..., a] * s, nan=9.0), (size, size), interpolation=cv2.INTER_NEAREST)
             for p, (a, s) in zip(points, ahead)]
    cell = 0.005
    bare, labels, worn = [], [""] * 4, [np.zeros((size, size), bool) for _ in VIEWS]
    for i in range(4):
        odd = unlike(colour[i], mains)
        k = (odd > 24) & solid[i]
        k = cv2.morphologyEx(k.astype(np.uint8), cv2.MORPH_OPEN, np.ones((5, 5), np.uint8)) > 0
        n, name, stats, _ = cv2.connectedComponentsWithStats(k.astype(np.uint8))
        for j in range(1, n):
            if stats[j, 4] < 0.0012 * size * size:
                k[name == j] = False
        for label, x0, y0, x1, y1 in listed.get(i, []):
            x0, y0, x1, y1 = (int(v) for v in (x0, y0, x1, y1))
            f = size / points[i].shape[0]
            fine = np.isfinite(points[i][..., 0])
            axis, sign = ahead[i]
            m = 2                              # the model's boxes are a little tight
            own = own_surface(np.nan_to_num(points[i][..., axis] * sign, nan=9.0), fine,
                              (max(0, int(x0 / f) - m), max(0, int(y0 / f) - m), int(x1 / f) + m, int(y1 / f) + m))
            if own is not None:
                whole = (cv2.resize(own.astype(np.uint8), (size, size), interpolation=cv2.INTER_NEAREST) > 0) & solid[i]
            else:
                whole = cut_out(colour[i], solid[i], depth[i], (x0, y0, x1, y1), cell)
            if whole is None:
                continue                       # nothing separate there
            k |= whole
            worn[i] |= whole
            labels[i] += label + ";"
        bare.append(k)
    return bare, labels, mains, listed, worn, depth, cell


def main(work, photos):
    begin = time.monotonic()
    lap = lambda what: print(f"{what} {time.monotonic() - begin:.1f}", file=sys.stderr)
    work = Path(work)
    data = np.load(work / "views.npz")
    points = [data[v] for v in VIEWS]
    grid = points[0].shape[0]
    pictures = [cv2.imread(str(work / f"view-{v}.png")) for v in VIEWS]
    size = pictures[0].shape[0]
    solid = [cv2.resize(np.isfinite(p[..., 0]).astype(np.uint8), (size, size), interpolation=cv2.INTER_NEAREST) > 0 for p in points]
    solid = [cv2.erode(s.astype(np.uint8), np.ones((5, 5), np.uint8)) > 0 for s in solid]
    colour = [lab(p) for p in pictures]
    notes = []
    lap("pictures")
    with Eyes(work / "eyes.log") as eyes:
        lap("awake")
        toy = eyes.ask([photo(p) for p in photos[:4]],
                       "These are photos of one toy. Describe only what is visible. body_material is the material covering most of "
                       "the toy's body. pile is the hair: none, velvet (flocked, no single hairs visible), short (dense even pile), "
                       "medium (single hairs visible, soft fuzzy outline), long (shaggy hairs that stick out from the outline). "
                       "coat_colours are the main colours of the body itself. "
                       "other_parts lists parts made of a different material than the body, such as clothes, ribbons, flowers, "
                       "straps, tags, rings.", TOY)
        lap("toy")
        furry = toy["body_material"] == "fur_or_plush" and toy["pile"] != "none"
        feats, why = face(eyes, pictures[0], colour[0], solid[0])
        notes += why
        lap("face")
        bare = [np.zeros((size, size), bool) for _ in VIEWS]
        mains, listed, worn = None, {}, None
        if furry:
            bare, _, mains, listed, worn, depth, cell = parts(eyes, pictures, colour, solid, points, toy["other_parts"], feats)

    lap("parts")
    shiny = np.zeros((size, size), bool)
    around = np.ones((3, 3), np.uint8)
    beads = toy["eyes"] == "glossy_beads"
    for kind, s in [*feats.get("eyes", {}).items(), *((k, feats[k]) for k in ("nose", "mouth", "beak") if k in feats)]:
        ys, xs = np.nonzero(s["mask"])
        hull = np.zeros((size, size), np.uint8)
        cv2.fillConvexPoly(hull, cv2.convexHull(np.stack([xs, ys], 1).astype(np.int32)), 1)
        shape = hull if kind != "mouth" else s["mask"].astype(np.uint8)
        bare[0] |= cv2.dilate(shape, around, iterations=2) > 0
        dark = np.median(colour[0][s["mask"]][:, 0]) < 35
        if kind in "LR" and (beads or not furry) or kind == "nose" and beads and dark:
            shiny |= cv2.dilate(shape, around) > 0

    # What the front and back show also holds for the same spots seen from the side.
    small = lambda m: cv2.resize(m.astype(np.uint8), (grid, grid), interpolation=cv2.INTER_AREA) > 0
    flags = [small(b) & np.isfinite(p[..., 0]) for b, p in zip(bare, points)]
    gloss = [small(shiny) & np.isfinite(points[0][..., 0])] + [np.zeros((grid, grid), bool)] * 3
    scale = float(data["scale"])
    for i in (1, 3):
        ok = np.isfinite(points[i][..., 0])
        seen = {}
        for v, s in ((0, 1), (2, -1)):
            # Where would this spot be in the front or back picture, and is it the same spot?
            q = np.nan_to_num(points[i], nan=0.0)
            gx = np.clip(((s * q[..., 0]) / scale + 0.5) * grid, 0, grid - 1).astype(int)
            gy = np.clip((0.5 - (q[..., 2] - 0.5) / scale) * grid, 0, grid - 1).astype(int)
            other = points[v][gy, gx]
            seen[v] = (ok & (np.linalg.norm(np.nan_to_num(other, nan=9.0) - q, axis=2) < 0.016), gy, gx)
        say = flags[i].copy()
        for v in (0, 2):
            hit, gy, gx = seen[v]
            say[hit] = flags[v][gy, gx][hit]
        clean = np.zeros((grid, grid), np.uint8)
        clean[ok] = say[ok]
        flags[i] = cv2.morphologyEx(clean, cv2.MORPH_CLOSE, np.ones((5, 5), np.uint8)) > 0
        if worn is None:
            continue
        # A part seen from the front goes on around the corner: find its far edge here.
        body = (seen[0][0] & ~flags[0][seen[0][1:]]) | (seen[2][0] & ~flags[2][seen[2][1:]])
        for v in (0, 2):
            count, name = cv2.connectedComponents(cv2.resize(worn[v].astype(np.uint8), (grid, grid), interpolation=cv2.INTER_NEAREST))
            here = np.where(seen[v][0], name[seen[v][1:]], 0)
            for j in range(1, count):
                sure = here == j
                if sure.sum() < 25:
                    continue
                axis, sign = AHEAD[i]
                got = own_surface(np.nan_to_num(points[i][..., axis] * sign, nan=9.0), ok, (0, 0, grid, grid), sure, body)
                if got is not None:
                    flags[i] |= got
    # Distance to the nearest bare spot, so hair gets shorter before it would hide it.
    room = [np.where(f, 0, cv2.distanceTransform((~f & np.isfinite(p[..., 0])).astype(np.uint8), cv2.DIST_L2, 5)) * scale / grid
            if f.any() else np.full((grid, grid), 9.0) for f, p in zip(flags, points)]
    np.savez_compressed(work / "look-map.npz", scale=scale, points=np.stack(points), room=np.stack(room).astype(np.float32),
                        gloss=np.stack(gloss))

    lap("map")
    place = lambda x, y: [(x / size - 0.5) * scale, 0.5 + (0.5 - y / size) * scale]
    look = {"contract": "toy-look/1", "seen": toy, "notes": notes, "map": "look-map.npz", "teeth": False,
            "rough": 0.9 if furry else min(SHINE[toy["shine"]], SMOOTH.get(toy["body_material"], 1)), "views_given": len(photos)}
    if furry:
        look["fur"] = {"length": PILE[toy["pile"]], "strands": 110000, "width": 0.0030 + 0.026 * PILE[toy["pile"]],
                       "dark": 0.85, "loose": 1.0, "inset": 0.22, "glow": 0.38}
        look["one_colour"] = len(mains) == 1 or bool(np.ptp(mains[:, 1:], axis=0).max() < 16 and np.ptp(mains[:, 0]) < 48)
    if "eyes" in feats:
        look["eyes"] = {}
        for k, s in feats["eyes"].items():
            x0, y0, x1, y1 = s["box"]
            look["eyes"][k] = {"at": place((x0 + x1) / 2, (y0 + y1) / 2),
                               "r": [(x1 - x0) / 2 * scale / size * 1.08, (y1 - y0) / 2 * scale / size * 1.08]}
        for kind in ("beak", "mouth"):
            if kind in feats:
                look["mouth"] = [place(*q) for q in line(feats[kind], kind == "beak")]
    if furry:
        look["white"] = "white_or_cream" in toy["coat_colours"]
        look["even"] = look.pop("one_colour") and len(photos) < 3      # sides nobody photographed
    (work / "look.json").write_text(json.dumps(look, indent=1))

    board = []
    for i in range(4):
        im = pictures[i].copy()
        f = cv2.resize(flags[i].astype(np.uint8), (size, size), interpolation=cv2.INTER_NEAREST) > 0
        im[f] = (im[f] * 0.45 + np.array([255, 60, 60]) * 0.55).astype(np.uint8)
        for label, x0, y0, x1, y1 in listed.get(i, []):
            cv2.rectangle(im, (int(x0), int(y0)), (int(x1), int(y1)), (0, 160, 0), 2)
        if i == 0:
            im[shiny] = (0, 255, 255)
            for q in look.get("mouth", []):
                cv2.circle(im, (int(((q[0]) / scale + 0.5) * size), int((0.5 - (q[1] - 0.5) / scale) * size)), 4, (0, 0, 255), -1)
        board.append(im)
    cv2.imwrite(str(work / "seen.png"), np.hstack(board))
    print(json.dumps({k: look[k] for k in ("seen", "notes") if k in look}))


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2:])
