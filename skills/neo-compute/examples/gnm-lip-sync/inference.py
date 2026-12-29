"""GNM head prediction + offline phone-driven 3D mesh → H.264/AAC MP4."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import cv2
import numpy as np
from PIL import Image
from motion import phones, animation
from weights import prepare

FPS = 25
SIZE = 512

def run(*args):
    subprocess.run([str(a) for a in args], check=True)

def fit(image, weights):
    from gnm.prediction.predictors import gmr, landmarks
    from gnm.prediction.predictors.core import camera
    from gnm.prediction.predictors.detectors import iterative_detector
    detector = iterative_detector.IterativeDetector(
        model=landmarks.LandmarkModel.from_custom_dir(weights / "glr", accelerator="cpu"))
    regressor = gmr.GMRModel.from_custom_dir(weights / "gmr", signature="inference_with_camera_to_image", accelerator="cpu")
    boxes = detector.predict_from_image(image)
    if len(boxes) != 1:
        raise ValueError("GNM requires exactly one detectable face")
    roi = regressor.roi_from_box(boxes[0])
    intrinsics = camera.PinholeIntrinsics.from_image_sizes([(image.shape[1], image.shape[0])])
    fitted = regressor.predict_from_rois([image], [roi], camera_to_image=intrinsics.crop([roi]))
    identity = np.asarray(fitted.identity[0], np.float32)
    if identity.shape != (253,) or not np.isfinite(identity).all():
        raise ValueError("Invalid fitted identity")
    return identity

def render(vertices, faces, center, scale):
    # Orthographic, fixed frontal camera (+Z); software painter rendering for
    # predictable CPU portability. Plain material, not a recovered texture.
    points = (vertices - center) * scale
    projected = np.round(np.column_stack((points[:,0] + SIZE/2, SIZE/2 - points[:,1]))).astype(np.int32)
    xyz = points[faces]
    normals = np.cross(xyz[:,1]-xyz[:,0], xyz[:,2]-xyz[:,0])
    normals /= np.maximum(np.linalg.norm(normals, axis=1, keepdims=True), 1e-6)
    lighting = .35 + .65 * np.maximum(0, normals @ np.array([-.42,.55,.72]))
    colors = np.clip(lighting[:,None] * np.array([154, 188, 215]), 0, 255).astype(np.uint8)
    frame = np.full((SIZE,SIZE,3), (35,29,25), np.uint8)
    # Far to near, include both sides to support eyes and the oral cavity.
    for i in np.argsort(xyz[:,:,2].mean(1)):
        cv2.fillConvexPoly(frame, projected[faces[i]], tuple(int(c) for c in colors[i]), lineType=cv2.LINE_8)
    return frame

def generate(portrait, speech, output, weights_root, avatar_in=None, avatar_out=None):
    from gnm.shape import gnm_numpy
    from gnm.shape.conversion.openxr.openxr_to_pca.openxr_to_pca_converter import OpenXRToPCAConverter
    started = time.monotonic()
    weights = prepare(weights_root)
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="gnm-") as d:
        d = Path(d)
        image_p = d / "portrait.png"
        wav = d / "speech.wav"
        if avatar_in is None:
            run("ffmpeg","-nostdin","-loglevel","error","-y","-i",portrait,"-frames:v","1",image_p)
        run("ffmpeg","-nostdin","-loglevel","error","-y","-i",speech,"-vn","-ar","16000","-ac","1","-c:a","pcm_s16le",wav)
        duration, segments = phones(wav)
        if not 0 < duration <= 120 or not segments:
            raise ValueError("Need 0–120 seconds of audio with recognized phonemes")
        print("Recognized phone segments:", len(segments), flush=True)
        if avatar_in is not None:
            identity = np.load(avatar_in, allow_pickle=False)
            if identity.shape != (253,) or not np.isfinite(identity).all():
                raise ValueError("Invalid GNM v4 avatar identity")
            identity = identity.astype(np.float32)
        else:
            with Image.open(image_p) as im:
                identity = fit(np.asarray(im.convert("RGB")), weights)
        print("GNM identity fitted:", identity.shape, flush=True)
        head = gnm_numpy.GNM.from_custom_file(weights / "shape/gnm_head.npz")
        xr = gnm_numpy.GNM.from_custom_file(weights / "shape/gnm_openxr_head.npz")
        converter = OpenXRToPCAConverter(head, xr)
        names = list(xr.expression_names)
        curves = animation(duration, segments, names, FPS)
        neutral = np.asarray(head(identity=identity), np.float32)
        faces = np.asarray(head.triangles, np.int32)
        if neutral.shape != (17821,3) or not np.isfinite(neutral).all():
            raise ValueError("Unexpected GNM mesh")
        center = (neutral.min(0) + neutral.max(0))/2
        scale = SIZE*.86 / np.ptp(neutral,axis=0).max()
        # Precompute actual GNM mesh deltas once for used OpenXR channels.
        active = np.flatnonzero(np.max(curves,axis=0)>0)
        if not len(active):
            raise ValueError("No articulated speech phones")
        coefficients = converter(np.eye(len(names),dtype=np.float32)[active])
        deltas = np.asarray([head(identity=identity,expression=c)-neutral for c in coefficients],np.float32)
        if not np.isfinite(deltas).all() or np.max(np.abs(deltas)) < 1e-6:
            raise ValueError("No valid expression deformation")
        print("Rendering", len(curves), "frames, active controls", len(active), flush=True)
        temporary = d / "render.mp4"
        cmd = ["ffmpeg","-nostdin","-loglevel","error","-y","-f","rawvideo","-pix_fmt","bgr24","-s",f"{SIZE}x{SIZE}","-r",str(FPS),"-i","-","-i",str(wav),"-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac","-movflags","+faststart",str(temporary)]
        proc = subprocess.Popen(cmd, stdin=subprocess.PIPE)
        try:
            for row in curves:
                vertices = neutral + np.tensordot(row[active], deltas, axes=1)
                proc.stdin.write(render(vertices,faces,center,scale).tobytes())
            proc.stdin.close()
            if proc.wait() != 0:
                raise RuntimeError("MP4 encoding failed")
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
        # Publish only after all frames and both streams encode successfully.
        import shutil
        shutil.copyfile(temporary, output.with_suffix(".partial"))
        os.replace(output.with_suffix(".partial"),output)
        if avatar_out is not None:
            avatar_out.parent.mkdir(parents=True,exist_ok=True)
            with avatar_out.open("wb") as f:
                np.save(f, identity, allow_pickle=False)
        print(json.dumps({"duration_s":duration,"frames":len(curves),"phone_segments":len(segments),"active_controls":len(active),"identity_dim":len(identity),"elapsed_s":round(time.monotonic()-started,2)}),flush=True)

if __name__ == "__main__":
    inp = Path(os.environ.get("NEO_GPU_INPUT_DIR", "/neo/input"))
    out = Path(os.environ.get("NEO_GPU_OUTPUT_DIR", "/neo/output"))
    p = argparse.ArgumentParser()
    p.add_argument("--portrait",type=Path,default=inp/"portrait.png")
    p.add_argument("--speech",type=Path,default=inp/"speech.wav")
    p.add_argument("--output",type=Path,default=out/"result.mp4")
    p.add_argument("--weights",type=Path,default=Path(os.environ.get("GNM_WEIGHTS", "/opt/gnm/weights")))
    p.add_argument("--avatar-in",type=Path,help="Previously fitted GNM v4 identity .npy")
    p.add_argument("--avatar-out",type=Path,help="Optional reusable identity .npy")
    a=p.parse_args()
    generate(a.portrait,a.speech,a.output,a.weights,a.avatar_in,a.avatar_out)
