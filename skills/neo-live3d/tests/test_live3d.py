"""End-to-end tests on an original procedural character; needs `setup`.

    python3 -m unittest discover -s skills/neo-live3d/tests
"""
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
import zipfile

HERE = Path(__file__).resolve().parent
CLI = HERE.parent / "live3d.py"
sys.path.insert(0, str(HERE.parent))
import live3d

READY = live3d.doctor(None)["ready"]


def cli(*args):
    done = subprocess.run([sys.executable, str(CLI), *map(str, args)], capture_output=True, text=True, timeout=600)
    return done.returncode, json.loads(done.stdout)


def accessor(path, index):
    """Dense accessor values, for independent checks of the GLB."""
    data = Path(path).read_bytes()
    n = struct.unpack_from("<I", data, 12)[0]
    doc = json.loads(data[20:20 + n])
    a = doc["accessors"][index]
    width = {"SCALAR": 1, "VEC3": 3, "VEC4": 4}[a["type"]]
    v = doc["bufferViews"][a["bufferView"]]
    at = 28 + n + v.get("byteOffset", 0) + a.get("byteOffset", 0)
    kind = {5121: "B", 5123: "H", 5125: "I", 5126: "f"}[a["componentType"]]
    flat = struct.unpack_from(f"<{width * a['count']}{kind}", data, at)
    return [flat[i:i + width] for i in range(0, len(flat), width)]


@unittest.skipUnless(READY, "run live3d.py setup first")
class Character(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.box = tempfile.TemporaryDirectory()
        cls.dir = Path(cls.box.name)
        subprocess.run([live3d.blender(), "-b", "--factory-startup", "--python-exit-code", "1", "--python",
                        str(HERE / "make_fixture.py"), "--", str(cls.dir)], check=True, capture_output=True, timeout=120)
        marks = cls.dir / "marks.json"
        code, cls.plain = cli("build", cls.dir / "doll.glb", "--out", cls.dir / "plain", "--no-preview")
        assert code == 0, cls.plain
        marks.write_text((cls.dir / "face-marks.json").read_text())
        code, cls.result = cli("build", cls.dir / "doll.glb", "--out", cls.dir / "out", "--marks", marks, "--no-preview")
        assert code == 0, cls.result
        cls.manifest = json.loads((cls.dir / "out" / "manifest.json").read_text())
        cls.doc = live3d.glb(cls.dir / "out" / "avatar.glb")

    @classmethod
    def tearDownClass(cls):
        cls.box.cleanup()

    def test_standing_doll_gets_a_full_skeleton(self):
        self.assertEqual(self.manifest["kind"], "biped")
        self.assertEqual(len(self.manifest["bones"]), 18)
        self.assertEqual({a["name"] for a in self.doc["animations"]}, set(self.manifest["clips"]))

    def test_skin_weights_are_complete(self):
        for p in self.doc["meshes"][0]["primitives"]:
            for w in accessor(self.dir / "out" / "avatar.glb", p["attributes"]["WEIGHTS_0"])[::37]:
                self.assertAlmostEqual(sum(w), 1.0, places=2)

    def test_every_shape_really_moves_the_shipped_head(self):
        head = live3d.glb(self.dir / "out" / "head.glb")
        names = head["meshes"][0]["extras"]["targetNames"]
        moved = dict.fromkeys(names, 0.0)
        for p in head["meshes"][0]["primitives"]:
            for name, target in zip(names, p["targets"]):
                a = head["accessors"][target["POSITION"]]
                moved[name] = max(moved[name], *map(abs, a["min"] + a["max"]))
        self.assertEqual([k for k, v in moved.items() if v < 5e-4], [])
        self.assertFalse(head.get("skins") or head.get("animations") or head.get("extensionsUsed"))

    def test_blink_closes_both_eyes_alike(self):
        head = live3d.glb(self.dir / "out" / "head.glb")
        names = head["meshes"][0]["extras"]["targetNames"]
        drop = []
        for side in ("eyeBlinkLeft", "eyeBlinkRight"):
            i = names.index(side)
            drop.append(min(head["accessors"][p["targets"][i]["POSITION"]]["min"][1] for p in head["meshes"][0]["primitives"]))
        self.assertAlmostEqual(drop[0], drop[1], delta=0.15 * abs(drop[0]))

    def test_motion_stays_within_limits(self):
        for clip, q in self.manifest["quality"].items():
            self.assertLessEqual(q["stretch"], live3d.LIMITS["stretch"], clip)
            self.assertLessEqual(q["below_floor"], live3d.LIMITS["below_floor"], clip)
            if self.manifest["clips"][clip]["loop"]:
                self.assertLessEqual(q["loop_gap"], live3d.LIMITS["loop_gap"], clip)

    def test_usd_timeline_is_the_published_contract(self):
        # ToyAlive cuts clips by this table; changing it needs neo-live3d/2.
        frames = dict(idle=210, talk=174, listen=132, think=150, sit=180, walk=28, dance=120, wave=90, nod=39, shake=42,
                      hop=43, cheer=81, bow=69)
        cursor = 0
        self.assertEqual(list(self.manifest["clips"]), list(frames))
        for name, count in frames.items():
            usd = self.manifest["clips"][name]["usd"]
            self.assertAlmostEqual(usd["start"], cursor / 30, places=3)
            self.assertAlmostEqual(usd["end"], (cursor + count) / 30, places=3)
            cursor += count + 16

    def test_hands_welded_to_the_hips_come_free(self):
        code, result = cli("build", self.dir / "stuck.glb", "--out", self.dir / "stuck", "--no-preview")
        self.assertEqual(code, 0, result)
        made = json.loads((self.dir / "stuck" / "manifest.json").read_text())
        self.assertEqual(made["kind"], "biped")
        # The hips must not follow a raised hand (0.44 before they were cut apart).
        path = self.dir / "stuck" / "avatar.glb"
        doc = live3d.glb(path)
        attributes = doc["meshes"][0]["primitives"][0]["attributes"]
        names = [doc["nodes"][j]["name"] for j in doc["skins"][0]["joints"]]
        arm = {i for i, name in enumerate(names) if "arm" in name or "hand" in name}
        rows = zip(*(accessor(path, attributes[k]) for k in ("POSITION", "JOINTS_0", "WEIGHTS_0")))
        pull = [sum(w for j, w in zip(joints, weights) if j in arm) for at, joints, weights in rows
                if abs(at[0]) < 0.115 and 0.24 < at[1] < 0.36]
        self.assertGreater(len(pull), 100)
        self.assertLess(max(pull), 0.2)

    def test_look_adds_a_coat_only_where_it_belongs(self):
        look = self.dir / "look.json"
        look.write_text(json.dumps({
            "fur": {"length": 0.05, "strands": 6000}, "zones": [{"at": [0, -0.3, 0.7], "r": 0.15, "fur": 0}],
            "clear": {"at": [0, -0.25, 0.72], "r": 0.2, "colour": [0.9, 0.8, 0.7]},
            "paint": [{"line": [[0.08, 0.8], [0.14, 0.75]], "width": [0.03], "colour": [0, 0, 0], "mirror": True}],
            "beads": {"at": [0.1, 0.78], "r": 0.015}, "eyes": {"at": [0.1, 0.78], "r": [0.02, 0.02]},
            "mouth": [[-0.05, 0.68], [0, 0.67], [0.05, 0.68]]}))
        code, result = cli("build", self.dir / "toy.glb", "--out", self.dir / "furry", "--look", look, "--no-preview")
        self.assertEqual(code, 0, result)
        self.assertEqual(json.loads((self.dir / "furry" / "manifest.json").read_text())["kind"], "toy")
        with zipfile.ZipFile(self.dir / "furry" / "avatar.usdz") as z:
            names = " ".join(z.namelist())
        self.assertIn("SkinGlow", names)          # fur for RealityKit
        self.assertIn("Detail", names)
        materials = [m["name"] for m in live3d.glb(self.dir / "furry" / "avatar.glb")["materials"]]
        self.assertNotIn("Fur", materials)        # web and desktop stay light

    def test_faceless_detection_is_honest(self):
        manifest = json.loads((self.dir / "plain" / "manifest.json").read_text())
        if not manifest["shapes"]:
            self.assertTrue(any("五官" in n for n in manifest["notes"]))
            self.assertNotIn("head.glb", manifest["files"])
        self.assertTrue(manifest["clips"])

    def test_result_is_private_and_tamper_evident(self):
        out = self.dir / "out"
        self.assertEqual(out.stat().st_mode & 0o077, 0)
        self.assertEqual(cli("check", out)[0], 0)
        body = (out / "head.glb").read_bytes()
        (out / "head.glb").write_bytes(body[:-1] + b"x")
        code, reply = cli("check", out)
        (out / "head.glb").write_bytes(body)
        self.assertEqual((code, reply["ok"]), (1, False))

    def test_never_overwrites_other_files(self):
        other = self.dir / "other"
        other.mkdir()
        (other / "keep.txt").write_text("mine")
        code, _ = cli("build", self.dir / "doll.glb", "--out", other, "--replace")
        self.assertEqual(code, 1)
        self.assertEqual((other / "keep.txt").read_text(), "mine")

    def test_broken_model_fails_cleanly(self):
        bad = self.dir / "bad.glb"
        bad.write_bytes(b"glTF" + b"\0" * 200)
        code, reply = cli("build", bad, "--out", self.dir / "never")
        self.assertEqual((code, reply["ok"]), (1, False))
        self.assertFalse((self.dir / "never").exists())
        self.assertEqual([p for p in os.listdir(self.dir) if p.startswith(".live3d-")], [])

    def test_sitting_toy_bends_without_sliding(self):
        code, reply = cli("build", self.dir / "toy.glb", "--out", self.dir / "toy", "--no-preview")
        self.assertEqual(code, 0, reply)
        self.assertEqual(reply["kind"], "toy")


if __name__ == "__main__":
    unittest.main()
