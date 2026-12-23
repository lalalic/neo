"""Original test characters: a standing doll with a painted face and a
neckless sitting toy, each one watertight textured mesh like a generator's."""
import json
import os
import sys

import bpy
import numpy as np

OUT = sys.argv[sys.argv.index("--") + 1]
EYE_X, EYE_Z, EYE_R, MOUTH_Z, MOUTH_W = 0.095, 0.755, (0.036, 0.040), 0.655, 0.075


def ball(x, y, z, sx, sy, sz):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=32, ring_count=20, location=(x, y, z))
    bpy.context.object.scale = (sx, sy, sz)
    return bpy.context.object


def limb(a, b, r):
    a, b = np.array(a, float), np.array(b, float)
    return [ball(*(a + t * (b - a)), r, r, r) for t in np.linspace(0, 1, 9)]


def fuse(parts, name, detail):
    bpy.ops.object.select_all(action="DESELECT")
    for p in parts:
        p.select_set(True)
    bpy.context.view_layer.objects.active = parts[0]
    bpy.ops.object.join()
    ob = bpy.context.object
    ob.data.transform(ob.matrix_world)
    ob.matrix_world.identity()
    ob.data.remesh_voxel_size = detail
    bpy.ops.object.voxel_remesh()
    ob.name = name
    return ob


def paint(ob, face):
    """Front projection, so painted features land exactly where marks say."""
    n = 1024
    v, u = np.mgrid[0:n, 0:n] / (n - 1)
    x, z = u - 0.5, v
    px = np.ones((n, n, 4), np.float32)
    px[..., :3] = (0.88, 0.67, 0.55)
    px[z < 0.52, :3] = (0.25, 0.45, 0.75)
    px[z < 0.24, :3] = (0.22, 0.22, 0.28)
    if face:
        for s in (-1, 1):
            d = ((x - s * EYE_X) / EYE_R[0]) ** 2 + ((z - EYE_Z) / EYE_R[1]) ** 2
            px[d < 1, :3] = (0.97, 0.97, 0.97)
            px[d < 0.35, :3] = (0.08, 0.06, 0.06)
        line = MOUTH_Z + 0.02 * (x / MOUTH_W) ** 2
        px[(np.abs(z - line) < 0.004) & (np.abs(x) < MOUTH_W), :3] = (0.35, 0.10, 0.10)
    image = bpy.data.images.new(ob.name, n, n)
    image.pixels.foreach_set(px.ravel())
    image.pack()
    mat = bpy.data.materials.new(ob.name)
    if mat.node_tree is None:
        mat.use_nodes = True
    tex = mat.node_tree.nodes.new("ShaderNodeTexImage")
    tex.image = image
    shader = next(k for k in mat.node_tree.nodes if k.type == "BSDF_PRINCIPLED")
    mat.node_tree.links.new(tex.outputs["Color"], shader.inputs["Base Color"])
    ob.data.materials.clear()
    ob.data.materials.append(mat)
    while ob.data.uv_layers:          # the spheres bring their own
        ob.data.uv_layers.remove(ob.data.uv_layers[0])
    layer = ob.data.uv_layers.new(name="UVMap")
    for loop in ob.data.loops:
        co = ob.data.vertices[loop.vertex_index].co
        layer.uv[loop.index].vector = (co.x + 0.5, co.z)


def save(ob, name):
    bpy.ops.object.select_all(action="DESELECT")
    ob.select_set(True)
    bpy.ops.export_scene.gltf(filepath=os.path.join(OUT, name), export_format="GLB", use_selection=True)


bpy.ops.wm.read_factory_settings(use_empty=True)
# "stuck" is the same doll with both hands welded to its hips.
for name, wrist in (("doll", (0.27, 0.26)), ("stuck", (0.165, 0.21))):
    doll = [ball(0, 0, 0.76, 0.22, 0.20, 0.24), ball(0, 0, 0.52, 0.055, 0.055, 0.06), ball(0, 0, 0.37, 0.115, 0.085, 0.14)]
    for s in (-1, 1):
        doll += limb((s * 0.10, 0, 0.45), (s * wrist[0], -0.01, wrist[1]), 0.036)
        doll += limb((s * 0.065, 0, 0.27), (s * 0.075, 0, 0.045), 0.047)
        doll.append(ball(s * 0.075, -0.035, 0.034, 0.05, 0.085, 0.034))
    doll = fuse(doll, name, 0.011)
    paint(doll, True)
    save(doll, name + ".glb")
    bpy.data.objects.remove(doll)
toy = fuse([ball(0, 0, 0.30, 0.34, 0.30, 0.30), ball(0, -0.02, 0.70, 0.29, 0.27, 0.30),
            ball(-0.2, -0.2, 0.10, 0.14, 0.18, 0.10), ball(0.2, -0.2, 0.10, 0.14, 0.18, 0.10)], "toy", 0.014)
paint(toy, False)
save(toy, "toy.glb")

# The engine frames the head with a 16% margin; marks use that view's pixels.
neck, top, half = 0.52, 1.0, 0.22
centre, scale = (neck + top) / 2, max(2 * half, top - neck) * 1.16
to = lambda x, z: [round((x / scale + 0.5) * 1024, 1), round((0.5 - (z - centre) / scale) * 1024, 1)]
r = [EYE_R[0] / scale * 1024, EYE_R[1] / scale * 1024]
with open(os.path.join(OUT, "face-marks.json"), "w") as f:
    json.dump({"eyes": {"L": to(EYE_X, EYE_Z) + r, "R": to(-EYE_X, EYE_Z) + r},
               "mouth": [to(x, MOUTH_Z + 0.02 * (x / MOUTH_W) ** 2) for x in np.linspace(-MOUTH_W, MOUTH_W, 7)]}, f)
