"""Stage 2 (Python + MediaPipe): find the face in the measured front render.

Writes face.json in view pixels, or {"found": false} when there is no
trustworthy face. Runs fully offline with the pinned Face Landmarker bundle.
"""
import json
import os
import sys

import numpy as np
from PIL import Image

EYES = {
    # character's own left is on the viewer's right; inner corner -> outer corner
    "L": {"upper": [362, 398, 384, 385, 386, 387, 388, 466, 263],
          "lower": [362, 382, 381, 380, 374, 373, 390, 249, 263], "iris": [473, 474, 475, 476, 477],
          "brow": [336, 296, 334, 293, 300, 285, 295, 282, 283, 276]},
    "R": {"upper": [133, 173, 157, 158, 159, 160, 161, 246, 33],
          "lower": [133, 155, 154, 153, 145, 144, 163, 7, 33], "iris": [468, 469, 470, 471, 472],
          "brow": [107, 66, 105, 63, 70, 55, 65, 52, 53, 46]},
}
MOUTH = {
    # viewer's left -> right
    "inner_upper": [78, 191, 80, 81, 82, 13, 312, 311, 310, 415, 308],
    "inner_lower": [78, 95, 88, 178, 87, 14, 317, 402, 318, 324, 308],
    "outer_upper": [61, 185, 40, 39, 37, 0, 267, 269, 270, 409, 291],
    "outer_lower": [61, 146, 91, 181, 84, 17, 314, 405, 321, 375, 291],
}


def detect(paths, model):
    import mediapipe as mp
    from mediapipe.tasks import python as tasks
    from mediapipe.tasks.python import vision
    options = vision.FaceLandmarkerOptions(
        base_options=tasks.BaseOptions(model_asset_path=model), num_faces=1,
        min_face_detection_confidence=0.2, min_face_presence_confidence=0.2,
        output_face_blendshapes=True)
    votes, shapes = [], []
    with vision.FaceLandmarker.create_from_options(options) as finder:
        for path in paths:
            full = Image.open(path).convert("RGB")
            w, h = full.size
            # Several framings: the detector prefers faces that do not fill the view.
            for zoom in (1.0, 1.35, 1.8, 0.8):
                W, H = round(w * zoom), round(h * zoom)
                canvas = Image.new("RGB", (W, H), full.getpixel((2, 2)))
                ox, oy = (W - w) // 2, (H - h) // 2
                canvas.paste(full, (ox, oy))
                image = mp.Image(image_format=mp.ImageFormat.SRGB, data=np.asarray(canvas).copy())
                result = finder.detect(image)
                if result.face_landmarks:
                    pts = np.array([[p.x * W - ox, p.y * H - oy] for p in result.face_landmarks[0]])
                    votes.append(pts)
                    shapes.append({c.category_name: c.score for c in result.face_blendshapes[0]})
    return votes, shapes


def main(work, model):
    paths = [os.path.join(work, n) for n in ("face.png", "face-flat.png")]
    votes, shapes = detect(paths, model)
    out = {"found": False, "votes": len(votes)}
    if len(votes) >= 6:      # most framings must agree there is a face
        stack = np.array(votes)
        pts = np.median(stack, axis=0)
        size = np.ptp(pts[:, 0])
        spread = float(np.median(np.linalg.norm(stack - pts, axis=2)) / size)
        out.update(found=spread < 0.025, spread=spread, method="mediapipe", width=float(size),
                   chin=pts[152].tolist(), nose=pts[1].tolist(), brow_top=pts[10].tolist(),
                   neutral={k: float(np.median([s.get(k, 0) for s in shapes])) for k in shapes[0]},
                   eyes={k: {n: pts[i].tolist() for n, i in v.items()} for k, v in EYES.items()},
                   mouth={k: pts[i].tolist() for k, i in MOUTH.items()})
    with open(os.path.join(work, "face.json"), "w") as f:
        json.dump(out, f)
    print(json.dumps({k: out.get(k) for k in ("found", "votes", "spread")}))


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
