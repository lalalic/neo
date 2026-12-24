#!/usr/bin/env python3
"""Replace the room locally, only when explicitly requested."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import cv2
import numpy as np


def run(args):
    subprocess.run(args, check=True, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL)


def compose(person, background, mask):
    mask = cv2.resize(mask, (person.shape[1], person.shape[0]), interpolation=cv2.INTER_LINEAR)
    alpha = (mask.astype(np.float32) / 255)[..., None]
    return np.clip(person * alpha + background * (1 - alpha), 0, 255).astype(np.uint8)


def main(visual, background, output, swift):
    if sys.platform != "darwin":
        raise RuntimeError("Local replacement background requires macOS Vision")
    with tempfile.TemporaryDirectory(prefix="neo-bg-") as d:
        root = Path(d)
        frames, masks, backgrounds, merged = [root / n for n in ("frames", "masks", "backgrounds", "merged")]
        for p in (frames, masks, backgrounds, merged):
            p.mkdir()
        base = ["ffmpeg", "-nostdin", "-v", "error", "-protocol_whitelist", "file,pipe"]
        run(base + ["-i", visual, "-map", "0:v:0", "-vf", "fps=25", "-q:v", "2", str(frames/"%06d.jpg")])
        files = sorted(frames.glob("*.jpg"))
        if not files or len(files) > 3001:
            raise ValueError("Unsupported video frame count")
        w, h = cv2.imread(str(files[0])).shape[1::-1]
        is_still = Path(background).suffix.lower() in (".png",".jpg",".jpeg",".webp")
        loop = ["-loop", "1"] if is_still else ["-stream_loop", "-1"]
        run(base + loop + ["-i", background, "-map", "0:v:0", "-an",
                            "-vf", f"fps=25,scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}",
                            "-frames:v", str(len(files)), "-q:v", "2", str(backgrounds/"%06d.jpg")])
        run(["swift", swift, str(frames), str(masks)])
        records = json.loads((masks/"faces.json").read_text())
        if len(records)!=len(files):
            raise ValueError("Incomplete person masks")
        for record in records:
            name = record["frame"]
            person=cv2.imread(str(frames/name))
            bg=cv2.imread(str(backgrounds/name))
            mask=cv2.imread(str(masks/Path(name).with_suffix(".png")),cv2.IMREAD_GRAYSCALE)
            if person is None or bg is None or mask is None or len(record["faces"]) != 1:
                raise ValueError("Missing or ambiguous person mask")
            x,y,fw,fh=record["faces"][0]
            cy=min(mask.shape[0]-1,max(0,int((y+fh/2)*mask.shape[0])))
            cx=min(mask.shape[1]-1,max(0,int((x+fw/2)*mask.shape[1])))
            if mask[cy,cx]<100:
                raise ValueError("Mask did not retain the speaker")
            if not cv2.imwrite(str(merged/name),compose(person,bg,mask),[cv2.IMWRITE_JPEG_QUALITY,95]):
                raise RuntimeError("Cannot write composite frame")
        run(base + ["-framerate","25","-i",str(merged/"%06d.jpg"),"-i",visual,
                    "-map","0:v:0","-map","1:a:0","-c:v","libx264","-pix_fmt","yuv420p",
                    "-c:a","copy","-movflags","+faststart",output])
        # The input audio may end between frames. Never truncate composited
        # motion to an AAC packet boundary; the CLI aligns the full voice.
        count = subprocess.check_output(["ffprobe","-v","error","-select_streams","v:0",
                                        "-show_entries","stream=nb_frames","-of","csv=p=0",output],
                                       text=True).strip()
        if int(count) != len(files):
            raise RuntimeError("Replacement background lost video frames")
        print(json.dumps({"frames":len(files),"localBackgroundReplaced":True}))


if __name__=="__main__":
    main(*sys.argv[1:])
