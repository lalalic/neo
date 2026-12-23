"""Stage 2, alternative: use face marks placed by a person or an agent."""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import features

if __name__ == "__main__":
    with open(sys.argv[1]) as f:
        marks = json.load(f)
    with open(sys.argv[2], "w") as f:
        json.dump(features.placed(marks), f)
