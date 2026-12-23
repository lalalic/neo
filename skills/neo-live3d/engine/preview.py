"""Stage 4 (Blender): poster and a short film of the finished character."""
import json
import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bpy

import build
import common
import motion

REEL = (("wave", None, 0), ("idle", 3.2, 0), ("talk", 4.6, 14), ("think", 2.4, -16), ("walk", 2.8, 58),
        ("hop", None, 12), ("dance", 4.0, 0), ("cheer", None, -10), ("bow", None, 8))
TURN = 14


def speech(t):
    """Syllable-like mouth motion so the film shows a talking face."""
    s = max(0.0, math.sin(2 * math.pi * 3.9 * t) * 0.6 + 0.4 * math.sin(2 * math.pi * 2.3 * t + 1))
    gate = 0 if (t % 1.9) > 1.55 else 1
    r = 0.5 + 0.5 * math.sin(2 * math.pi * 1.1 * t)
    return {"jawOpen": 0.62 * s * gate, "mouthFunnel": 0.5 * s * gate * r, "mouthPucker": 0.25 * (1 - s) * gate * r}


def main(job):
    work, out = job["work"], job["output"]
    bpy.ops.wm.open_mainfile(filepath=os.path.join(work, "character.blend"))
    rig, body = bpy.data.objects["Rig"], bpy.data.objects["Body"]
    keys = body.data.shape_keys
    owners = [rig] + ([keys] if keys else [])
    film = os.path.join(work, "film")
    os.makedirs(film, exist_ok=True)
    scene = bpy.context.scene
    scene.display.render_aa = "8"
    n, angle = 0, 0.0
    for title, seconds, view in REEL:
        make, length, _, _ = motion.CLIPS[title]
        build.solo(owners, title)
        frames = round(length * motion.FPS)
        for f in range(round((seconds or length) * motion.FPS)):
            scene.frame_set(f % frames)
            if title == "talk" and keys:
                for name, v in speech(f / motion.FPS).items():
                    k = keys.key_blocks.get(name)
                    if k:                    # evaluated after the clip, as a player would
                        k.value = min(1, v)
            angle += (view - angle) * (1 / TURN)
            common.render(os.path.join(film, f"{n:05d}.png"), [0, 0, 0.54], 1.30, 720, angle)
            n += 1
    build.solo(owners, "idle")
    scene.frame_set(75)
    common.render(os.path.join(out, "poster.png"), [0, 0, 0.52], 1.12, 640, 16)


if __name__ == "__main__":
    with open(sys.argv[sys.argv.index("--") + 1]) as f:
        main(json.load(f))
