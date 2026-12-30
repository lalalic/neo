"""Fit GNM identity locally from calibrated webcam frames, export canonical GLB."""
import argparse
import json
import hashlib
import os
from pathlib import Path
import struct
import numpy as np
from PIL import Image
from gnm.prediction.predictors import gmr, landmarks
from gnm.prediction.predictors.core import camera
from gnm.prediction.predictors.detectors import iterative_detector
from gnm.shape import gnm_numpy

POSES = ("neutral", "left", "right", "blink", "jawOpen", "smile")
MORPHS = ("blink", "jawOpen", "smile")


def write_glb(path, vertices, faces, morphs):
    """Simple indexed, opaque, self-contained GLB 2.0 with real GNM shape deltas."""
    chunks, views, accessors = [], [], []
    def put(a, typ, component, target=None):
        a = np.ascontiguousarray(a)
        offset = sum(len(c) for c in chunks)
        raw = a.tobytes()
        views.append(dict(buffer=0, byteOffset=offset, byteLength=len(raw)))
        if target:
            views[-1]["target"] = target
        chunks.append(raw + b"\0" * (-len(raw) % 4))
        accessors.append(dict(bufferView=len(views)-1, componentType=component, count=len(a), type=typ))
        if typ == "VEC3":
            accessors[-1].update(min=a.min(0).tolist(), max=a.max(0).tolist())
        return len(accessors)-1
    v = np.asarray(vertices, dtype="<f4")
    f = np.asarray(faces, dtype="<u4").reshape(-1)
    if v.ndim != 2 or v.shape[1] != 3 or not np.isfinite(v).all() or f.max() >= len(v):
        raise ValueError("Invalid GNM geometry")
    pos = put(v, "VEC3", 5126, 34962)
    idx = put(f, "SCALAR", 5125, 34963)
    primitive = dict(attributes={"POSITION": pos}, indices=idx, material=0)
    mesh = {"name": "My GNM Head", "primitives": [primitive]}
    if morphs:
        primitive["targets"] = [{"POSITION": put(np.asarray(delta, dtype="<f4"), "VEC3", 5126, 34962)} for delta in morphs.values()]
        mesh.update(extras={"targetNames": list(morphs)}, weights=[0]*len(morphs))
    binary = b"".join(chunks)
    doc = dict(asset={"version": "2.0", "generator": "Neo Studio Live / Google GNM v4"}, scene=0,
               scenes=[{"nodes":[0]}], nodes=[{"mesh":0}], meshes=[mesh],
               materials=[{"pbrMetallicRoughness":{"baseColorFactor":[0.66,0.48,0.37,1],"metallicFactor":0,"roughnessFactor":0.82}}],
               buffers=[{"byteLength":len(binary)}], bufferViews=views, accessors=accessors)
    meta = json.dumps(doc, separators=(",", ":")).encode()
    meta += b" " * (-len(meta) % 4)
    data = struct.pack("<4sII", b"glTF", 2, 28+len(meta)+len(binary))
    data += struct.pack("<I4s",len(meta),b"JSON")+meta+struct.pack("<I4s",len(binary),b"BIN\0")+binary
    if len(data) > 12*1024*1024:
        raise ValueError("GLB exceeds Studio Live limit")
    path.write_bytes(data)


def run(weights, folder):
    manifest = json.loads((weights/"manifest.json").read_text())
    expected = {"glr/metadata.json","glr/model.tflite","gmr/metadata.json","gmr/model.tflite","shape/gnm_head.npz"}
    if {entry["relative"] for entry in manifest} != expected:
        raise ValueError("Invalid GNM checkpoint manifest")
    for entry in manifest:
        checkpoint = weights/entry["relative"]
        if checkpoint.is_symlink() or not checkpoint.resolve().is_relative_to(weights.resolve()) or checkpoint.stat().st_size!=entry["size"]:
            raise ValueError("Invalid checkpoint")
        with checkpoint.open("rb") as f:
            if hashlib.file_digest(f,"sha256").hexdigest()!=entry["sha256"]:
                raise ValueError("Invalid checkpoint digest")
    samples = json.loads((folder/"samples.json").read_text())
    detector = iterative_detector.IterativeDetector(model=landmarks.LandmarkModel.from_custom_dir(weights/"glr", accelerator="cpu"))
    regressor = gmr.GMRModel.from_custom_dir(weights/"gmr", signature="inference_with_camera_to_image", accelerator="cpu")
    head = gnm_numpy.GNM.from_custom_file(weights/"shape"/"gnm_head.npz")
    valid = []
    for sample in samples:
        with Image.open(folder/sample["file"]) as im:
            if im.format!="JPEG" or min(im.size)<64 or max(im.size)>640:
                continue
            image = np.asarray(im.convert("RGB"), dtype=np.uint8)
        h,w = image.shape[:2]
        boxes = detector.predict_from_image(image)
        if len(boxes)!=1:
            continue
        roi=regressor.roi_from_box(boxes[0])
        intrinsics=camera.PinholeIntrinsics.from_image_sizes([(w,h)])
        p=regressor.predict_from_rois([image],[roi],camera_to_image=intrinsics.crop([roi]))
        identity,expression=np.asarray(p.identity[0],dtype=np.float32),np.asarray(p.expression[0],dtype=np.float32)
        if np.isfinite(identity).all() and np.isfinite(expression).all():
            valid.append((sample["pose"],identity,expression))
    basics=[x for x in valid if x[0] in ("neutral","left","right")]
    if not basics:
        raise ValueError("No clear neutral face found; retake the neutral photo.")
    identity = np.median([x[1] for x in basics],axis=0).astype(np.float32)
    shape = lambda expr: np.asarray(head(identity=identity,expression=expr,rotations=np.zeros((head.num_joints,3),np.float32),
                                        translation=np.zeros(3,np.float32)),dtype=np.float32)
    base = shape(np.zeros(head.expression_dim,np.float32))
    neutral = [x[2] for x in basics if x[0]=="neutral"]
    neutral_expr = np.median(neutral,axis=0).astype(np.float32) if neutral else np.zeros(head.expression_dim,np.float32)
    morphs = {}
    for name in MORPHS:
        expressions=[x[2] for x in valid if x[0]==name]
        if expressions:
            delta=shape(np.median(expressions,axis=0).astype(np.float32))-shape(neutral_expr)
            if np.isfinite(delta).all() and float(np.max(np.linalg.norm(delta,axis=1)))>1e-6:
                morphs[name]=delta
    # Keep static exports useful, but don't present a partial rig as Live compatible.
    rigged = all(name in morphs for name in MORPHS)
    write_glb(folder/"head.glb",base,head.triangles,morphs if rigged else {})
    np.savez_compressed(folder/"identity.npz",identity=identity,neutral_expression=neutral_expr)
    report={"model":"Google GNM v4 Head","vertices":len(base),"triangles":len(head.triangles),
            "accepted_frames":len(valid),"identity_frames":len(basics),"rigged":rigged,"calibrations":list(morphs)}
    (folder/"result.json").write_text(json.dumps(report))

if __name__=="__main__":
    os.umask(0o077)
    parser=argparse.ArgumentParser()
    parser.add_argument("--weights",type=Path,required=True)
    parser.add_argument("--folder",type=Path,required=True)
    args=parser.parse_args()
    run(args.weights,args.folder)
