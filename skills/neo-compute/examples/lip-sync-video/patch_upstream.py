"""Strictly preserve frame/latent correspondence in pinned MuseTalk source."""
from pathlib import Path
import sys
root = Path(sys.argv[1])


def replace(file, old, new):
    p = root / file
    content = p.read_text()
    if content.count(old) != 1:
        raise RuntimeError(f"Unexpected upstream source: {file}")
    p.write_text(content.replace(old, new))


replace("scripts/inference.py", "if bbox == coord_placeholder:\n                    continue",
        'if bbox == coord_placeholder:\n                    raise ValueError("Missing source face; refusing misaligned frames")')
replace("scripts/inference.py", "except Exception as e:\n            print(\"Error occurred during processing:\", e)",
        "except Exception:\n            raise")
replace("musetalk/utils/face_detection/api.py",
        "            d = d[0]\n",
        '            if len(d) != 1:\n                raise ValueError("Multiple faces in source frame")\n            d = d[0]\n')
