"""Shared Blender helpers: import, normalise and unlit measurement renders.

Working space for every stage: Z up, character faces -Y, height 1, feet on z=0,
the character's own left is +X (so glTF export is +Z forward, +X = left).
"""
import math
import os

import bmesh
import bpy
import numpy as np
from mathutils import Matrix, Vector


class Unsupported(Exception):
    """The input cannot become a living model; the message is user-facing."""


def smooth(a, b, x):
    t = np.clip((np.asarray(x, dtype=np.float64) - a) / max(b - a, 1e-9), 0, 1)
    return t * t * (3 - 2 * t)


def coords(mesh):
    out = np.empty(len(mesh.vertices) * 3, np.float64)
    mesh.vertices.foreach_get("co", out)
    return out.reshape(-1, 3)


def triangles(mesh):
    mesh.calc_loop_triangles()
    out = np.empty(len(mesh.loop_triangles) * 3, np.int32)
    mesh.loop_triangles.foreach_get("vertices", out)
    return out.reshape(-1, 3)


def load(path):
    """Import one model file into an empty scene and return a single mesh object."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    kind = os.path.splitext(path)[1].lower()
    if kind in (".glb", ".gltf"):
        bpy.ops.import_scene.gltf(filepath=path, merge_vertices=True)
    elif kind in (".usdz", ".usd", ".usdc", ".usda"):
        bpy.ops.wm.usd_import(filepath=path)
    elif kind == ".fbx":
        bpy.ops.import_scene.fbx(filepath=path)
    elif kind == ".obj":
        bpy.ops.wm.obj_import(filepath=path)
    else:
        raise Unsupported("只支持 GLB、USDZ、FBX 或 OBJ 模型")
    meshes = [o for o in bpy.context.scene.objects if o.type == "MESH" and len(o.data.polygons)]
    if not meshes:
        raise Unsupported("文件里没有可用的网格")
    for o in meshes:
        world = o.matrix_world.copy()
        o.modifiers.clear()
        o.shape_key_clear()
        o.vertex_groups.clear()
        o.parent = None
        o.data = o.data.copy()
        o.data.transform(world)
        o.matrix_world = Matrix.Identity(4)
        if world.determinant() < 0:
            o.data.flip_normals()
    for o in list(bpy.context.scene.objects):
        if o not in meshes:
            bpy.data.objects.remove(o)
    bpy.ops.object.select_all(action="DESELECT")
    for o in meshes:
        o.select_set(True)
    bpy.context.view_layer.objects.active = meshes[0]
    if len(meshes) > 1:
        bpy.ops.object.join()
    body = bpy.context.view_layer.objects.active
    body.name = body.data.name = "Body"
    return body


def normalise(body, budget, yaw=0.0):
    mesh = body.data
    if yaw:
        mesh.transform(Matrix.Rotation(math.radians(yaw), 4, "Z"))
    p = coords(mesh)
    if not np.isfinite(p).all():
        raise Unsupported("网格含有无效坐标")
    lo, hi = p.min(0), p.max(0)
    height = hi[2] - lo[2]
    if height <= 1e-9:
        raise Unsupported("模型没有高度")
    mid = (lo + hi) / 2
    mesh.transform(Matrix.Scale(1 / height, 4) @ Matrix.Translation((-mid[0], -mid[1], -lo[2])))
    bm = bmesh.new()
    bm.from_mesh(mesh)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=2e-5)
    bmesh.ops.delete(bm, geom=[v for v in bm.verts if not v.link_faces], context="VERTS")
    bm.to_mesh(mesh)
    bm.free()
    if "custom_normal" in mesh.attributes:
        mesh.attributes.remove(mesh.attributes["custom_normal"])
    source = len(mesh.polygons)
    if source > budget:
        mod = body.modifiers.new("budget", "DECIMATE")
        mod.ratio = budget / source
        bpy.ops.object.modifier_apply(modifier=mod.name)
    for poly in body.data.polygons:
        poly.use_smooth = True
    body.data.update()
    return source


def base_image(material):
    """The image feeding a material's base colour, if any."""
    if not material or not material.node_tree:
        return None
    for node in material.node_tree.nodes:
        if node.type == "BSDF_PRINCIPLED":
            todo = [l.from_node for l in node.inputs["Base Color"].links]
            seen = set()
            while todo:
                n = todo.pop()
                if n in seen:
                    continue
                seen.add(n)
                if n.type == "TEX_IMAGE" and n.image:
                    return n.image
                todo += [l.from_node for i in n.inputs for l in i.links]
    return None


def limit_images(edge):
    for image in bpy.data.images:
        w, h = image.size
        if max(w, h) > edge:
            f = edge / max(w, h)
            image.scale(max(1, round(w * f)), max(1, round(h * f)))
            image.pack()


def render(path, center, scale, size=768, angle=0.0, lit=True, elevation=0.0):
    """Orthographic render looking at `center`; angle 0 is the character's front."""
    scene = bpy.context.scene
    cam = bpy.data.objects.get("MeasureCamera")
    if not cam:
        data = bpy.data.cameras.new("MeasureCamera")
        data.type = "ORTHO"
        cam = bpy.data.objects.new("MeasureCamera", data)
        scene.collection.objects.link(cam)
    if not scene.world:
        scene.world = bpy.data.worlds.new("World")
    scene.world.color = (0.86, 0.86, 0.88)
    a, e = math.radians(angle), math.radians(elevation)
    d = Vector((math.sin(a) * math.cos(e), -math.cos(a) * math.cos(e), math.sin(e)))
    cam.location = Vector(center) + d * 10
    cam.rotation_euler = (-d).to_track_quat("-Z", "Y").to_euler()
    cam.data.ortho_scale = scale
    cam.data.clip_end = 100
    scene.camera = cam
    r = scene.render
    r.engine = "BLENDER_WORKBENCH"
    scene.display.shading.light = "STUDIO" if lit else "FLAT"
    scene.display.shading.color_type = "TEXTURE"
    scene.view_settings.view_transform = "Standard"
    r.resolution_x = r.resolution_y = size
    r.resolution_percentage = 100
    r.image_settings.file_format = "PNG"
    r.filepath = path
    bpy.ops.render.render(write_still=True)
