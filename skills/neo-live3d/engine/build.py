"""Stage 3 (Blender): rig, bind, animate, measure and export one character."""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bmesh
import bpy
import numpy as np
from mathutils import Matrix, Quaternion

import common
import face
import features
import motion
import skin
from anatomy import Voxels, settle_toy

GAP = 15    # still frames between clips on the single USD timeline


def read_image(path):
    image = bpy.data.images.load(path)
    w, h = image.size
    px = np.empty(w * h * image.channels, np.float32)
    image.pixels.foreach_get(px)
    out = (px.reshape(h, w, image.channels)[::-1, :, :3] * 255).round().astype(np.uint8)
    bpy.data.images.remove(image)
    return out


def action(name, target, slot_type):
    act = bpy.data.actions.new(name)
    slot = act.slots.new(id_type=slot_type, name=target)
    strip = act.layers.new("Base").strips.new(type="KEYFRAME")
    return act, slot, strip.channelbag(slot, ensure=True)


def curve(bag, path, index, values, start=0):
    values = np.asarray(values, float)
    fc = bag.fcurves.new(path, index=index)
    keep = np.arange(len(values))
    if np.ptp(values) < 1e-6:
        keep = keep[[0, -1]]
    fc.keyframe_points.add(len(keep))
    co = np.stack([keep + start, values[keep]], 1)
    fc.keyframe_points.foreach_set("co", co.ravel())
    fc.keyframe_points.foreach_set("interpolation", np.full(len(keep), 1, np.int32))   # linear
    fc.update()


def channels(rig, names, clip):
    """Blender pose-bone values (path, index, samples) for one baked clip."""
    for i, name in enumerate(names):
        m = rig.data.bones[name].matrix_local.to_quaternion()
        inv = m.inverted()
        q = np.array([inv @ Quaternion(v) @ m for v in clip["rotation"][:, i]])
        for k in range(1, len(q)):
            if q[k] @ q[k - 1] < 0:
                q[k] = -q[k]
        for c in range(4):
            yield f'pose.bones["{name}"].rotation_quaternion', c, q[:, c]
        if name in ("root", "hips"):
            r = np.array(m.to_matrix())
            move = clip["root" if name == "root" else "hips"] @ r
            for c in range(3):
                yield f'pose.bones["{name}"].location', c, move[:, c]
        if name == "root":
            k = clip["squash"]
            for c, v in enumerate((k ** -0.5, k, k ** -0.5)):   # bone Y is up
                yield f'pose.bones["{name}"].scale', c, v


def write_clips(rig, body, names, shapes, clips):
    rig.animation_data_create()
    keys = body.data.shape_keys
    if keys:
        keys.animation_data_create()
    for title, clip in clips.items():
        jobs = [(rig, "OBJECT", channels(rig, names, clip))]
        if keys:
            jobs.append((keys, "KEY", ((f'key_blocks["{s}"].value', 0, clip["face"][:, i]) for i, s in enumerate(shapes))))
        for owner, kind, tracks in jobs:
            act, slot, bag = action(f"{title}.{kind.lower()}", owner.name, kind)
            for path, index, values in tracks:
                curve(bag, path, index, values)
            track = owner.animation_data.nla_tracks.new()
            track.name = title
            strip = track.strips.new(title, 0, act)
            strip.action_slot = slot
            track.mute = True


def solo(owners, title):
    for o in owners:
        for t in o.animation_data.nla_tracks:
            t.mute = t.name != title


def deformed(body):
    graph = bpy.context.evaluated_depsgraph_get()
    ob = body.evaluated_get(graph)
    mesh = ob.to_mesh()
    p = common.coords(mesh)
    ob.to_mesh_clear()
    return p


def measure(body, owners, clips, first_part, kind):
    """Objective motion quality on the real deformed mesh."""
    scene = bpy.context.scene
    solo(owners, None)
    rest = common.coords(body.data)
    tris = common.triangles(body.data)
    tris = tris[(tris < first_part).all(1)]
    edge = np.unique(np.sort(np.concatenate([tris[:, [0, 1]], tris[:, [1, 2]], tris[:, [2, 0]]]), 1), axis=0)
    size = np.linalg.norm(rest[edge[:, 0]] - rest[edge[:, 1]], axis=1)
    real = size > 0.0025
    edge, size = edge[real], size[real]
    report = {}
    for title, clip in clips.items():
        solo(owners, title)
        worst, floor, travel = 0.0, 0.0, 0.0
        first = last = None
        for f in np.unique(np.linspace(0, clip["frames"], 9).round().astype(int)):
            scene.frame_set(int(f))
            p = deformed(body)
            stretch = np.linalg.norm(p[edge[:, 0]] - p[edge[:, 1]], axis=1) / size
            worst = max(worst, float(np.percentile(stretch, 99.8)))
            floor = min(floor, float(p[:, 2].min()))
            first = p if first is None else first
            travel = max(travel, float(np.linalg.norm(p - first, axis=1).max()))
            last = p
        report[title] = {"stretch": round(worst, 3), "below_floor": round(-floor, 4), "travel": round(travel, 4),
                         "loop_gap": round(float(np.linalg.norm(last - first, axis=1).max()), 6)}
    solo(owners, None)
    scene.frame_set(0)
    return report


def select(*objects):
    bpy.ops.object.select_all(action="DESELECT")
    for o in objects:
        o.select_set(True)
    bpy.context.view_layer.objects.active = objects[0]


def export_glb(path, objects, animated, sparse):
    select(*objects)
    bpy.ops.export_scene.gltf(
        filepath=path, export_format="GLB", use_selection=True, export_yup=True, export_apply=False,
        export_animations=animated, export_animation_mode="NLA_TRACKS", export_force_sampling=True,
        export_optimize_animation_size=True, export_skins=animated, export_influence_nb=4,
        export_morph=True, export_morph_normal=False, export_morph_animation=animated, export_try_sparse_sk=sparse,
        export_image_format="JPEG", export_image_quality=90, export_tangents=False, export_extras=False,
        export_cameras=False, export_lights=False, export_attributes=False, export_vertex_color="NONE")


def export_head(path, body, neck, first_part, kind):
    """A closed, morphing head on its own, for camera avatars."""
    head = body.copy()
    head.data = body.data.copy()
    bpy.context.scene.collection.objects.link(head)
    head.modifiers.clear()
    head.parent = None
    head.vertex_groups.clear()
    head.name = head.data.name = "Head"
    bm = bmesh.new()
    bm.from_mesh(head.data)
    cut = neck + (0.004 if kind == "biped" else 0.0)
    bm.verts.ensure_lookup_table()
    skin_faces = [f for f in bm.faces if all(v.index < first_part for v in f.verts)]
    geom = skin_faces + list({e for f in skin_faces for e in f.edges}) + list({v for f in skin_faces for v in f.verts})
    done = bmesh.ops.bisect_plane(bm, geom=geom, plane_co=(0, 0, cut), plane_no=(0, 0, 1), clear_inner=True)
    rim = [e for e in done["geom_cut"] if isinstance(e, bmesh.types.BMEdge) and e.is_boundary]
    # Drop islands (a raised collar) that are not part of the head itself.
    bm.verts.ensure_lookup_table()
    seen, groups = set(), []
    for v in bm.verts:
        if v in seen:
            continue
        todo, part = [v], []
        seen.add(v)
        while todo:
            a = todo.pop()
            part.append(a)
            for e in a.link_edges:
                o = e.other_vert(a)
                if o not in seen:
                    seen.add(o)
                    todo.append(o)
        groups.append(part)
    tall = max(max(v.co.z for v in g) for g in groups)
    low = [v for g in groups if max(v.co.z for v in g) < cut + 0.14 * (tall - cut) for v in g]
    if low:
        bmesh.ops.delete(bm, geom=low, context="VERTS")
    rim = [e for e in rim if e.is_valid]
    if rim:
        bmesh.ops.holes_fill(bm, edges=rim, sides=0)
    bmesh.ops.triangulate(bm, faces=[f for f in bm.faces if len(f.verts) > 3])
    bm.to_mesh(head.data)
    bm.free()
    count = len(head.data.vertices)
    export_glb(path, [head], False, False)
    data = head.data
    bpy.data.objects.remove(head)
    bpy.data.meshes.remove(data)
    return count


def gaze(body, eyes, first_part):
    """Two named points, from the eyes to where the face looks. A player turns
    the toy so that it opens looking at its owner."""
    p, tris = common.coords(body.data), common.triangles(body.data)
    tris = tris[(tris < first_part).all(1)]
    side = np.cross(p[tris[:, 1]] - p[tris[:, 0]], p[tris[:, 2]] - p[tris[:, 0]])
    mid = p[tris].mean(1)
    at, look = [], []
    for e in eyes.values():
        ring = np.r_[e["upper"], e["lower"]]
        c, r = ring.mean(0), max(np.ptp(ring[:, 0]), np.ptp(ring[:, 1])) / 2
        near = (np.linalg.norm(mid[:, [0, 2]] - c, axis=1) < 2.2 * r) & (side[:, 1] < 0)
        if not near.any():
            return []
        front = near & (mid[:, 1] < np.percentile(mid[near, 1], 60) + r)
        at.append([c[0], float(np.median(mid[front, 1])), c[1]])
        n = side[front].sum(0)
        look.append(n / np.linalg.norm(n))
    start, way = np.mean(at, 0), np.sum(look, 0)
    out = []
    for name, q in (("view_from", start), ("view_to", start + 0.2 * way / np.linalg.norm(way))):
        ob = bpy.data.objects.new(name, None)
        ob.location = q
        bpy.context.scene.collection.objects.link(ob)
        out.append(ob)
    return out


def export_usdz(path, rig, body, names, shapes, clips, coat=None, extra=()):
    """RealityKit plays one USD timeline: lay every clip end to end."""
    owners = [rig] + ([body.data.shape_keys] if body.data.shape_keys else [])
    solo(owners, None)
    ranges, cursor, joined = {}, 0, None
    fields = ("rotation", "hips", "root", "squash", "face")
    rows = {k: [] for k in fields}
    for title, clip in clips.items():
        ranges[title] = {"start": round(cursor / motion.FPS, 4), "end": round((cursor + clip["frames"]) / motion.FPS, 4),
                         "loop": clip["loop"]}
        for k in fields:
            rows[k].append(clip[k])
            rows[k].append(np.repeat(clip[k][-1:], GAP, 0))
        cursor += clip["frames"] + 1 + GAP
    joined = {k: np.concatenate(v) for k, v in rows.items()}
    act, slot, bag = action("timeline", rig.name, "OBJECT")
    for p, i, v in channels(rig, names, joined):
        curve(bag, p, i, v)
    rig.animation_data.action, rig.animation_data.action_slot = act, slot
    if body.data.shape_keys:
        keys = body.data.shape_keys
        act2, slot2, bag2 = action("timeline.key", keys.name, "KEY")
        for i, s in enumerate(shapes):
            curve(bag2, f'key_blocks["{s}"].value', 0, joined["face"][:, i])
        keys.animation_data.action, keys.animation_data.action_slot = act2, slot2
    scene = bpy.context.scene
    scene.frame_start, scene.frame_end = 0, cursor - 1
    select(*filter(None, (rig, body, coat)), *extra)
    bpy.ops.wm.usd_export(filepath=path, selected_objects_only=True, export_animation=True, export_armatures=True,
                          export_shapekeys=True, export_materials=True, generate_preview_surface=True,
                          export_textures_mode="NEW", convert_orientation=True, export_global_forward_selection="NEGATIVE_Z",
                          export_global_up_selection="Y", root_prim_path="/Character", export_cameras=False,
                          export_lights=False, triangulate_meshes=True, only_deform_bones=False)
    for o in owners:
        o.animation_data.action = None
    return ranges


def main(job):
    work, out = job["work"], job["output"]
    bpy.ops.wm.open_mainfile(filepath=os.path.join(work, "prepared.blend"))
    with open(os.path.join(work, "anatomy.json")) as f:
        body_info = json.load(f)
    with open(os.path.join(work, "face.json")) as f:
        found = json.load(f)
    z = np.load(os.path.join(work, "voxels.npz"))
    vox = Voxels(z["solid"], z["origin"], float(z["cell"]))
    scene = bpy.context.scene
    scene.render.fps = motion.FPS
    body = bpy.data.objects["Body"]
    kind, joints, neck, notes = body_info["kind"], body_info["joints"], body_info["neck"], list(body_info["notes"])

    feat = features.resolve(found, read_image(os.path.join(work, "face-flat.png")), body_info["view"])
    apart = kind == "biped" and skin.welded(joints, neck, body_info["trunk"], common.coords(body.data),
                                            common.triangles(body.data), vox)
    if apart:
        skin.free_arms(body, joints, neck, body_info["trunk"], vox)
    shapes, first_part = [], len(body.data.vertices)
    if feat and kind == "toy" and feat.get("mouth") is not None and body_info["notes"]:
        neck = float(np.clip(feat["mouth"][:, 1].mean() - 0.36 * feat["width"], 0.32, 0.80))
        settle_toy(joints, neck)
    if feat:
        feat["teeth"] = (job.get("look") or {}).get("teeth", True)
        shapes, extra, first_part = face.animate_face(body, feat, neck)
        notes += extra
    else:
        notes.append("没有找到可靠的五官，只生成身体动作")
    rig = skin.skeleton(kind, joints)
    names, w = skin.bind(body, rig, kind, joints, neck, body_info["trunk"], vox, first_part, apart)
    reach = 1.0
    if kind == "biped":
        points, tris = common.coords(body.data), common.triangles(body.data)
        reach = motion.comfortable_reach(joints, points, tris[(tris < first_part).all(1)], w)
        if reach < 0.8:
            notes.append("手臂和身体连在一起，抬手幅度已自动收小；用双臂离身的设定图重新生成会更舒展")
    names, clips = motion.bake(kind, joints, shapes, reach)
    write_clips(rig, body, names, shapes, clips)
    owners = [rig] + ([body.data.shape_keys] if shapes else [])
    quality = measure(body, owners, clips, first_part, kind)

    solo(owners, None)
    for o in owners:                          # the exporter reads unmuted tracks
        for t in o.animation_data.nla_tracks:
            t.mute = False
    export_glb(os.path.join(out, "avatar.glb"), [rig, body], True, True)
    solo(owners, None)
    scene.frame_set(0)
    for b in rig.pose.bones:
        b.matrix_basis = Matrix.Identity(4)
    for k in body.data.shape_keys.key_blocks if shapes else []:
        k.value = 0
    head = export_head(os.path.join(out, "head.glb"), body, neck, first_part, kind) if shapes else 0
    look = job.get("look")
    coat = None
    if look:                                  # RealityKit only; the web and desktop files stay light
        import look as likeness
        if look.get("smooth") and shapes:
            likeness.calm_normals(body, look, first_part)
        if look.get("beads"):
            likeness.beads(body, look, first_part, names)
        if look.get("fur"):
            coat = likeness.grow(body, rig, look, first_part, names, w)
    ranges = export_usdz(os.path.join(out, "avatar.usdz"), rig, body, names, shapes, clips, coat,
                         gaze(body, feat["eyes"], first_part) if feat and feat.get("eyes") else ())
    bpy.ops.wm.save_as_mainfile(filepath=os.path.join(work, "character.blend"), compress=True)
    info = {"kind": kind, "neck": neck, "joints": joints, "bones": names, "shapes": shapes, "notes": notes,
            "vertices": len(body.data.vertices), "triangles": len(body.data.polygons), "head_vertices": head,
            "source": body_info["source"], "fps": motion.FPS, "reach": reach, "quality": quality,
            "influences": int((w > 0).sum(1).max()), "weight_error": float(abs(w.sum(1) - 1).max()),
            "clips": {k: {"title": c["title"], "seconds": round(c["frames"] / motion.FPS, 4), "loop": c["loop"],
                          "usd": ranges[k]} for k, c in clips.items()}}
    with open(os.path.join(work, "character.json"), "w") as f:
        json.dump(info, f, indent=1, ensure_ascii=False)


if __name__ == "__main__":
    with open(sys.argv[sys.argv.index("--") + 1]) as f:
        main(json.load(f))
