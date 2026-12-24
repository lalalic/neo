"""Local composition regression with known masks (not a Vision model test)."""
import json
import pathlib
import subprocess
import tempfile
import unittest

try:
    import cv2
    import numpy as np
except ImportError:
    cv2 = None
from prepare_video import process_frames

@unittest.skipIf(cv2 is None, "requires OpenCV/NumPy")
class PrepareVideoTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = pathlib.Path(self.temp.name)
        (self.root/"frames").mkdir()
        (self.root/"masks").mkdir()
        self.records = []
        for i in range(1, 13):
            frame = np.full((120,160,3), (210,30,10), dtype=np.uint8)
            frame[:, :16+i] = (10,40,200)
            frame[25:105,60:100] = (0,255,0)
            mask = np.zeros((120,160),dtype=np.uint8)
            mask[25:105,60:100]=255
            name=f"{i:06d}.jpg"
            cv2.imwrite(str(self.root/"frames"/name),frame,[cv2.IMWRITE_JPEG_QUALITY,100])
            cv2.imwrite(str(self.root/"masks"/f"{i:06d}.png"),mask)
            self.records.append({"frame":name,"faces":[[0.4,0.24,0.20,0.30]]})
    def tearDown(self):
        self.temp.cleanup()
    def test_derived_background_is_muted_loop_with_person_pixels_removed(self):
        p=self.root/"portrait.png"
        bg=self.root/"output.mp4"
        result=process_frames(self.root,self.records,p,str(bg),2.0)
        self.assertTrue(result["backgroundDerived"])
        self.assertEqual(result["frames"],12)
        self.assertIsNotNone(cv2.imread(str(p)))
        data=json.loads(subprocess.check_output(["ffprobe","-v","error","-show_streams","-show_format","-of","json",str(bg)]))
        self.assertEqual([s["codec_type"] for s in data["streams"]],["video"])
        self.assertAlmostEqual(float(data["format"]["duration"]),2.0,delta=0.1)
        cap=cv2.VideoCapture(str(bg))
        ok, first=cap.read()
        self.assertTrue(ok)
        # Original synthetic green figure center must not remain.
        self.assertLess(int(first[60,80,1]),100)
        cap.release()
    def test_explicit_background_skips_derivation(self):
        p=self.root/"portrait.png"
        result=process_frames(self.root,self.records,p,None,2)
        self.assertFalse(result["backgroundDerived"])
        self.assertFalse((self.root/"clean").exists())
    def test_ambiguous_faces_rejected(self):
        self.records[0]["faces"].append([0.1,0.1,0.3,0.3])
        with self.assertRaisesRegex(ValueError,"Multiple faces"):
            process_frames(self.root,self.records,self.root/"portrait.png",None,2)
if __name__=="__main__":
    unittest.main()
