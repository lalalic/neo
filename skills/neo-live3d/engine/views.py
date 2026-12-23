"""Likeness, first look (Blender): four flat pictures with the 3D point behind every pixel."""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bpy
import numpy as np
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree

import common

NAMES = ("front", "left", "back", "right")     # the toy's own left and right
SIZE, GRID = 896, 320


def main(job):
    body = common.load(job["input"])
    if len(body.material_slots) != 1:
        raise common.Unsupported("外观识别只支持单一材质的模型")
    common.normalise(body, 90000, job.get("yaw", 0))
    common.simplify_materials(body)
    common.own_images(body, 1024)
    p = common.coords(body.data)
    reach = float(np.linalg.norm(p[:, :2], axis=1).max())
    scale = max(1.0, 2 * reach) * 1.06
    centre = [0, 0, 0.5]
    tree = BVHTree.FromPolygons(p.tolist(), common.triangles(body.data).tolist())
    out = {}
    step = (np.arange(GRID) + 0.5) / GRID - 0.5
    for i, name in enumerate(NAMES):
        turn = Matrix.Rotation(-i * np.pi / 2, 3, "Z")     # brings side i to the front
        back = turn.inverted()
        body.data.transform(turn.to_4x4())
        common.render(os.path.join(job["work"], f"view-{name}.png"), centre, scale, SIZE, lit=False)
        body.data.transform(back.to_4x4())
        ahead = back @ Vector((0, 1, 0))
        points = np.full((GRID, GRID, 3), np.nan, np.float32)
        for y in range(GRID):
            for x in range(GRID):
                hit = tree.ray_cast(back @ Vector((step[x] * scale, -4, 0.5 - step[y] * scale)), ahead)[0]
                if hit is not None:
                    points[y, x] = hit
        out[name] = points
    np.savez_compressed(os.path.join(job["work"], "views.npz"), scale=scale, **out)


if __name__ == "__main__":
    with open(sys.argv[sys.argv.index("--") + 1]) as f:
        main(json.load(f))
