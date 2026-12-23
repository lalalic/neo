"""The vision model may answer anything; only what the picture confirms is used."""
import os
from pathlib import Path
import subprocess
import sys
import unittest

HERE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(HERE))
import live3d

CHECK = r'''
import sys; sys.path.insert(0, sys.argv[1])
import numpy as np, cv2, observe as o
size = 896
pic = np.full((size, size, 3), 238, np.uint8)
cv2.circle(pic, (448, 448), 380, (60, 160, 220), -1)
solid = np.zeros((size, size), bool); solid[cv2.circle(np.zeros((size, size), np.uint8), (448, 448), 376, 1, -1) > 0] = True
for x in (330, 566): cv2.circle(pic, (x, 330), 34, (15, 15, 15), -1)
cv2.ellipse(pic, (448, 470), (90, 30), 0, 0, 180, (20, 20, 20), 12)
colour = o.lab(pic)
box = lambda k, x0, y0, x1, y1: {"label": k, "bbox_2d": [round(v * 1000 / size) for v in (x0, y0, x1, y1)]}
class Say:
    def __init__(self, *answers): self.answers = list(answers)
    def ask(self, *_): return self.answers.pop(0) if self.answers else []
eyes = [box("eye", 290, 290, 370, 370), box("eye", 526, 290, 606, 370)]
mouth = box("mouth", 350, 455, 546, 512)
good, _ = o.face(Say(eyes + [mouth], []), pic, colour, solid)
assert set(good) == {"eyes", "mouth"} and good["eyes"]["L"]["box"][0] > good["eyes"]["R"]["box"][0]
# A mouth on the belly, an eye on plain skin, and nothing at all.
low = box("mouth", 350, 700, 546, 760)
wrong, _ = o.face(Say(eyes + [low], []), pic, colour, solid)
assert "eyes" in wrong and "mouth" not in wrong
blank, notes = o.face(Say([eyes[0], box("eye", 600, 560, 680, 640)], []), pic, colour, solid)
assert "eyes" not in blank and notes
assert o.face(Say([], []), pic, colour, solid)[0] == {}
# A sheet standing in front of the body is cut out whole, whatever its colour.
z = np.zeros((320, 320), np.float32); ok = np.ones((320, 320), bool); z[100:160, 80:200] = -0.1
got = o.own_surface(z, ok, (70, 90, 210, 170))
assert got is not None and got[130, 140] and not got[60, 60] and not got[200, 140]
assert o.own_surface(np.zeros((320, 320), np.float32), ok, (70, 90, 210, 170)) is None
print("fine")
'''


@unittest.skipUnless(live3d.python().exists(), "run live3d.py setup first")
class Observe(unittest.TestCase):
    def test_only_confirmed_answers_are_used(self):
        done = subprocess.run([str(live3d.python()), "-c", CHECK, str(HERE / "engine")], capture_output=True, text=True)
        self.assertEqual(done.stdout.strip(), "fine", done.stderr[-800:])

    def test_without_a_vision_model_the_toy_is_still_built(self):
        env = {**os.environ, "NEO_LIVE3D_EYES": "/nowhere", "HF_HOME": "/nowhere"}
        code = "import sys; sys.path.insert(0, sys.argv[1]); import observe; print(observe.weights())"
        done = subprocess.run([str(live3d.python()), "-c", code, str(HERE / "engine")], capture_output=True, text=True, env=env)
        self.assertEqual(done.stdout.strip(), "None")


if __name__ == "__main__":
    unittest.main()
