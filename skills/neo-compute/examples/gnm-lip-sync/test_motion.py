import unittest
import numpy as np
from motion import animation, viseme

class MotionTest(unittest.TestCase):
    def test_distinct_phones(self):
        self.assertNotEqual(viseme("P"),viseme("AA"))
        self.assertNotEqual(viseme("UW"),viseme("IY"))
        self.assertEqual(viseme("SIL"),{})
    def test_shape_and_timing(self):
        names=sorted(set(viseme("AA"))|set(viseme("P")))
        a=animation(1.,[(0,.2,"SIL"),(.2,.5,"AA"),(.5,.8,"P"),(.8,1.,"SIL")],names)
        self.assertEqual(a.shape,(25,len(names)))
        self.assertEqual(float(a[0].max()),0)
        self.assertGreater(float(a[8,names.index("jaw_drop")]),.5)
        self.assertGreater(float(a[15,names.index("lip_pressor_l")]),.5)
        self.assertEqual(float(a[-1].max()),0)
if __name__=="__main__": unittest.main()
