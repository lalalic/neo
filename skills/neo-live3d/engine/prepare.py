"""Stage 1 (Blender): import, normalise, measure, and render the face view."""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bpy
import numpy as np

import anatomy
import common


def main(job):
    body = common.load(job["input"])
    source = common.normalise(body, job["triangles"], job.get("yaw", 0))
    common.simplify_materials(body)
    common.own_images(body, job["texture"])
    points, tris = common.coords(body.data), common.triangles(body.data)
    vox = anatomy.voxelise(points, tris)
    found = anatomy.analyse(vox)
    head = points[points[:, 2] > found.neck - 0.02]
    lo, hi = head.min(0), head.max(0)
    centre = [(lo[0] + hi[0]) / 2, 0, (lo[2] + hi[2]) / 2]
    scale = float(max(hi[0] - lo[0], hi[2] - lo[2]) * 1.16)
    common.render(os.path.join(job["work"], "face.png"), centre, scale, 1024)
    common.render(os.path.join(job["work"], "face-flat.png"), centre, scale, 1024, lit=False)
    np.savez_compressed(os.path.join(job["work"], "voxels.npz"), solid=vox.solid, origin=vox.origin, cell=vox.cell)
    out = {"kind": found.kind, "neck": found.neck, "crotch": found.crotch, "trunk": found.trunk, "notes": found.notes,
           "joints": {k: [float(x) for x in v] for k, v in found.joints.items()},
           "view": {"centre": [float(x) for x in centre], "scale": scale, "size": 1024},
           "source": {"triangles": source, "vertices": len(body.data.vertices), "kept": len(body.data.polygons)}}
    with open(os.path.join(job["work"], "anatomy.json"), "w") as f:
        json.dump(out, f, indent=1)
    bpy.ops.wm.save_as_mainfile(filepath=os.path.join(job["work"], "prepared.blend"), compress=True)


if __name__ == "__main__":
    with open(sys.argv[sys.argv.index("--") + 1]) as f:
        main(json.load(f))
