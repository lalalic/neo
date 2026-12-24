#!/usr/bin/env python3
"""Local person extraction for Neo Compute. No network or external model upload."""
import argparse
import json
import pathlib
import subprocess
import sys

def command(args):
    subprocess.run(args, check=True, stdout=subprocess.DEVNULL, stdin=subprocess.DEVNULL)

def main():
    p = argparse.ArgumentParser()
    p.add_argument("visual")
    p.add_argument("portrait")
    p.add_argument("workspace")
    p.add_argument("swift")
    p.add_argument("--background")
    p.add_argument("--duration", type=float, required=True)
    a = p.parse_args()
    if sys.platform != "darwin":
        p.error("automatic person extraction currently requires macOS 12+")
    try:
        import cv2
        import numpy as np
    except ImportError:
        p.error("local video preparation requires Python OpenCV and NumPy")
    root = pathlib.Path(a.workspace)
    frames, masks = root / "frames", root / "masks"
    frames.mkdir()
    masks.mkdir()
    # Decode through FFmpeg so display rotation and local-file protocols are respected.
    command(["ffmpeg","-nostdin","-v","error","-protocol_whitelist","file,pipe","-i",a.visual,
             "-map","0:v:0","-t","30","-vf","fps=12,scale='min(960,iw)':'min(960,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2",
             "-q:v","2",str(frames/"%06d.jpg")])
    command(["swift",a.swift,str(frames),str(masks)])
    records = json.loads((masks/"faces.json").read_text())
    print(json.dumps(process_frames(root, records, a.portrait, a.background, a.duration)))

def process_frames(root, records, portrait_path, background_path, duration):
    """Compose from local decoded frames and Vision mask receipts."""
    import cv2
    import numpy as np
    frames, masks = root / "frames", root / "masks"
    if not records:
        raise ValueError("No video frames decoded")
    if any(len(record["faces"]) > 1 for record in records):
        raise ValueError("Multiple faces detected; provide a single-person clip")
    def read_pair(record):
        image = cv2.imread(str(frames/record["frame"]))
        mask = cv2.imread(str(masks/pathlib.Path(record["frame"]).with_suffix(".png")),cv2.IMREAD_GRAYSCALE)
        if image is None or mask is None:
            raise ValueError("Missing decoded frame or segmentation mask")
        mask = cv2.resize(mask, (image.shape[1],image.shape[0]), interpolation=cv2.INTER_LINEAR)
        return image, mask
    # Prefer a large, sharp single face. Reject ambiguous/no-person visual instead of
    # silently extracting an arbitrary frame or another speaker.
    best = None
    for record in records:
        if len(record["faces"]) != 1:
            continue
        image, mask = read_pair(record)
        height,width = image.shape[:2]
        x,y,w,h = record["faces"][0]
        cx,cy = int((x+w/2)*width),int((y+h/2)*height)
        if not (0<=cx<width and 0<=cy<height and mask[cy,cx]>=100):
            continue
        box=(max(0,int(x*width)),max(0,int(y*height)),min(width,int((x+w)*width)),min(height,int((y+h)*height)))
        l,t,r,b=box
        if r-l<30 or b-t<30: continue
        sharpness=float(cv2.Laplacian(image[t:b,l:r],cv2.CV_64F).var())
        score=w*h*(1+min(sharpness,500)/500)
        if best is None or score>best[0]: best=score,record
    if best is None:
        raise ValueError("No clear single person face found; use a clearer short visual")
    image, mask = read_pair(best[1])
    height,width=image.shape[:2]
    x,y,w,h=best[1]["faces"][0]
    # Frame head and shoulders with a neutral backing. OpenSpline accepts RGB;
    # transparency is not a supported input and the output remains a portrait inset.
    left=max(0,int((x-0.75*w)*width));right=min(width,int((x+1.75*w)*width))
    top=max(0,int((y-0.55*h)*height));bottom=min(height,int((y+2.15*h)*height))
    alpha=(mask[top:bottom,left:right].astype(np.float32)/255)[...,None]
    person=image[top:bottom,left:right]
    portrait=np.clip(person*alpha+np.full_like(person,127)*(1-alpha),0,255).astype(np.uint8)
    if not cv2.imwrite(str(portrait_path),portrait): raise ValueError("Portrait write failed")
    if background_path:
        # Remove the segmented human, preserve moving unmasked pixels; reconstruct
        # occluded areas approximately by spatial inpainting. No duplicate figure.
        # Large hidden areas cannot be faithfully recovered; reject instead.
        clean=root/"clean"
        clean.mkdir()
        for record in records:
            image, mask=read_pair(record)
            binary=np.uint8(mask>75)*255
            # A visible face whose center was not marked as person would leave a
            # duplicate face in the backdrop. Fail before any upload.
            for x,y,w,h in record["faces"]:
                cy=min(mask.shape[0]-1,max(0,int((y+h/2)*mask.shape[0])))
                cx=min(mask.shape[1]-1,max(0,int((x+w/2)*mask.shape[1])))
                if not binary[cy,cx]:
                    raise ValueError("Person mask missed a visible face; supply --background")
            dilated=cv2.dilate(binary,cv2.getStructuringElement(cv2.MORPH_ELLIPSE,(15,15)))
            fraction=float(np.count_nonzero(dilated))/dilated.size
            if fraction>0.65: raise ValueError("Person hides too much background; supply --background")
            restored=cv2.inpaint(image,dilated,5,cv2.INPAINT_TELEA) if fraction else image
            if not cv2.imwrite(str(clean/record["frame"]),restored,[cv2.IMWRITE_JPEG_QUALITY,95]):
                raise ValueError("Background frame write failed")
        # Encoding a muted intentional loop supports short visual clips with longer speech.
        loop=root/"clean-loop.mp4"
        command(["ffmpeg","-nostdin","-v","error","-framerate","12","-i",str(clean/"%06d.jpg"),
                 "-an","-c:v","libx264","-pix_fmt","yuv420p",str(loop)])
        command(["ffmpeg","-nostdin","-v","error","-stream_loop","-1","-i",str(loop),
                 "-t",str(duration),"-an","-c:v","libx264","-pix_fmt","yuv420p","-movflags","+faststart",background_path])
    return {"portraitFrame":best[1]["frame"],"frames":len(records),"backgroundDerived":bool(background_path),"backgroundMethod":"approximate local person mask + inpaint" if background_path else None}

if __name__ == "__main__":
    try:
        main()
    except (ValueError, RuntimeError, subprocess.CalledProcessError) as error:
        message = str(error) if isinstance(error, ValueError) else "Local Vision or FFmpeg preparation failed"
        print(json.dumps({"error": message}))
