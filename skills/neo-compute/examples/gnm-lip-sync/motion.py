"""Offline phone recognition and OpenXR viseme targets; English baseline."""
from pathlib import Path
import wave
import numpy as np

# ARPABET groups: approximate coarticulation, not a learned expression model.
def viseme(phone):
    p = phone.upper().split("(")[0]
    if p in ("SIL", "+SPN+", "+NSN+", "<S>", "</S>"):
        return {}
    if p in ("P", "B", "M"):
        return {"lip_pressor_l": .8, "lip_pressor_r": .8, "lips_toward": .6}
    if p in ("F", "V"):
        return {"jaw_drop": .13, "lip_suck_lb": .55, "lip_suck_rb": .55}
    if p in ("UW", "UH", "W", "OW", "OY", "AO"):
        return {"jaw_drop": .35, "lip_pucker_l": .75, "lip_pucker_r": .75,
                "lip_funneler_lb": .4, "lip_funneler_rb": .4}
    if p in ("IY", "IH", "EY", "EH", "Y"):
        return {"jaw_drop": .25, "lip_stretcher_l": .55, "lip_stretcher_r": .55}
    if p in ("AA", "AE", "AH", "AW", "AY", "ER"):
        return {"jaw_drop": .70, "lower_lip_depressor_l": .2, "lower_lip_depressor_r": .2}
    if p in ("TH", "DH", "L"):
        return {"jaw_drop": .25, "tongue_up": .45}
    if p in ("SH", "ZH", "CH", "JH", "R"):
        return {"jaw_drop": .21, "lip_pucker_l": .38, "lip_pucker_r": .38}
    return {"jaw_drop": .19}

def phones(wav):
    from pocketsphinx import Decoder, get_model_path
    model = Path(get_model_path()) / "en-us"
    decoder = Decoder(hmm=str(model / "en-us"), allphone=str(model / "en-us-phone.lm.bin"), lm=None, dict=None, loglevel="ERROR")
    with wave.open(str(wav), "rb") as f:
        if (f.getframerate(), f.getnchannels(), f.getsampwidth()) != (16000, 1, 2):
            raise ValueError("Expected mono 16 kHz signed 16-bit WAV")
        samples = f.readframes(f.getnframes())
        duration = f.getnframes() / 16000
    decoder.start_utt()
    decoder.process_raw(samples, False, True)
    decoder.end_utt()
    return duration, [(s.start_frame / 100, (s.end_frame + 1) / 100, s.word) for s in decoder.seg()]

def animation(duration, segments, names, fps=25):
    n = int(np.ceil(duration * fps))
    curve = np.zeros((n, len(names)), np.float32)
    index = {name: i for i, name in enumerate(names)}
    for start, end, phone in segments:
        for name, amount in viseme(phone).items():
            curve[max(0, int(start*fps)):min(n, int(np.ceil(end*fps))), index[name]] = amount
    # Symmetric, edge-padded 3-frame smoothing (80 ms transition).
    padded = np.pad(curve, ((1,1),(0,0)), mode="edge")
    curve = .22*padded[:-2] + .56*padded[1:-1] + .22*padded[2:]
    return curve
