"""Fetch and verify only pinned public Google checkpoints."""
import hashlib
import json
from pathlib import Path
from urllib.request import urlopen
import os

def prepare(root):
    root = Path(root)
    for entry in json.loads(Path(__file__).with_name("checkpoints.json").read_text()):
        p = root / entry["relative"]
        p.parent.mkdir(parents=True, exist_ok=True)
        def valid(path):
            if not path.is_file() or path.stat().st_size != entry["size"]:
                return False
            with path.open("rb") as f:
                return hashlib.file_digest(f, "sha256").hexdigest() == entry["sha256"]
        if valid(p):
            continue
        url = f"https://huggingface.co/{entry['officialRepo']}/resolve/{entry['revision']}/{entry.get('remote', p.name)}"
        tmp = p.with_suffix(p.suffix + ".part")
        print("Downloading", p.name, flush=True)
        try:
            with urlopen(url, timeout=90) as src, tmp.open("wb") as dst:
                total = 0
                while chunk := src.read(1024 * 1024):
                    total += len(chunk)
                    if total > entry["size"]:
                        raise ValueError("Checkpoint exceeds expected size")
                    dst.write(chunk)
            if not valid(tmp):
                raise ValueError("Checkpoint digest mismatch")
            os.replace(tmp, p)
        finally:
            tmp.unlink(missing_ok=True)
    return root

if __name__ == "__main__":
    import sys
    prepare(sys.argv[1])
