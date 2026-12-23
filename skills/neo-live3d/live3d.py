#!/usr/bin/env python3
"""neo-live3d: turn one static 3D model into a living character.

  live3d.py setup                        install the pinned local runtime once
  live3d.py doctor                       report readiness as JSON
  live3d.py build MODEL --out DIR        rig, animate, check and publish DIR
  live3d.py check DIR                    re-verify a finished character

Everything runs on this machine. No model, photo or measurement is uploaded.
Standard library only; Blender and a private Python do the heavy work.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import urllib.request
import zipfile

HERE = Path(__file__).resolve().parent
ENGINE = HERE / "engine"
CONTRACT = "neo-live3d/1"
TASK_URL = "https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/face_landmarker.task"
TASK_SHA = "64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff"
PINS = ("mediapipe==1.5.0", "pillow>=11,<13", "numpy>=2,<3")
MAX_INPUT = 120 * 1024 * 1024
KINDS = {".glb", ".gltf", ".usdz", ".usd", ".usdc", ".usda", ".fbx", ".obj"}
LIMITS = {"stretch": 6.0, "below_floor": 0.03, "loop_gap": 0.001}
# Mouth shapes a speech engine can drive on top of any clip.
VISEMES = {
    "sil": {}, "mbp": {"mouthPucker": 0.12}, "fv": {"jawOpen": 0.10, "mouthFunnel": 0.12},
    "aa": {"jawOpen": 0.72}, "ih": {"jawOpen": 0.30, "mouthSmileLeft": 0.18, "mouthSmileRight": 0.18},
    "ee": {"jawOpen": 0.20, "mouthSmileLeft": 0.42, "mouthSmileRight": 0.42},
    "oh": {"jawOpen": 0.42, "mouthFunnel": 0.60}, "ou": {"jawOpen": 0.16, "mouthPucker": 0.90},
    "cons": {"jawOpen": 0.16}}


class Failure(Exception):
    pass


def root():
    base = os.environ.get("NEO_LIVE3D_HOME")
    return Path(base) if base else Path(os.environ.get("NEO_HOME", Path.home() / ".neo")) / "data" / "live3d"


def python():
    return root() / "runtime" / "bin" / "python"


def blender():
    for c in (os.environ.get("NEO_BLENDER"), shutil.which("blender"), "/opt/homebrew/bin/blender",
              "/Applications/Blender.app/Contents/MacOS/Blender"):
        if c and Path(c).exists():
            return c
    return None


def sha(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def run(cmd, timeout, log=None):
    """Run one stage; the log stays private and the caller gets a plain reason."""
    try:
        done = subprocess.run([str(c) for c in cmd], stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              timeout=timeout, stdin=subprocess.DEVNULL)
    except subprocess.TimeoutExpired as e:
        raise Failure("处理超时") from e
    text = done.stdout.decode("utf-8", "replace")
    if log:
        with open(log, "a") as f:
            f.write(text)
    if done.returncode:
        reason = next((l.split("Unsupported:", 1)[1].strip() for l in text.splitlines() if "Unsupported:" in l), None)
        last = next((l.strip() for l in reversed(text.splitlines()) if "Error:" in l and "script failed" not in l), "")
        raise Failure(reason or f"引擎阶段失败 {last}"[:300])
    return text


def setup(_):
    base = root()
    base.mkdir(parents=True, exist_ok=True, mode=0o700)
    base.chmod(0o700)
    if not blender():
        raise Failure("缺少 Blender 5.0 以上版本：brew install --cask blender")
    if not python().exists():
        uv = shutil.which("uv")
        if uv:
            run([uv, "venv", "-q", "--python", "3.12", base / "runtime"], 300)
        else:
            run([shutil.which("python3.12") or sys.executable, "-m", "venv", base / "runtime"], 300)
    uv = shutil.which("uv")
    run([uv, "pip", "install", "-q", "--python", python(), *PINS] if uv
        else [python(), "-m", "pip", "install", "-q", *PINS], 900)
    task = base / "face_landmarker.task"
    if not task.exists() or sha(task) != TASK_SHA:
        part = task.with_suffix(".part")
        with urllib.request.urlopen(TASK_URL, timeout=60) as r, open(part, "wb") as f:
            shutil.copyfileobj(r, f)
        if sha(part) != TASK_SHA:
            part.unlink()
            raise Failure("面部模型校验失败")
        part.replace(task)
    return doctor(_)


def doctor(_):
    b, version = blender(), None
    if b:
        line = subprocess.run([b, "--version"], capture_output=True, text=True, timeout=60).stdout.split("\n")[0]
        version = line.replace("Blender", "").strip()
    task = root() / "face_landmarker.task"
    out = {"contract": CONTRACT, "home": str(root()), "blender": version, "runtime": python().exists(),
           "face_model": task.exists() and sha(task) == TASK_SHA}
    out["ready"] = bool(version and int(version.split(".")[0]) >= 5 and out["runtime"] and out["face_model"])
    return out


def glb(path):
    data = Path(path).read_bytes()
    if data[:4] != b"glTF" or struct.unpack_from("<II", data, 4) != (2, len(data)):
        raise Failure(f"{Path(path).name} 不是完整的 GLB")
    n = struct.unpack_from("<I", data, 12)[0]
    return json.loads(data[20:20 + n])


def verify(folder, manifest):
    """Checks that read the shipped files, not the engine's own claims."""
    problems = []
    for name, entry in manifest["files"].items():
        path = folder / name
        if not path.is_file() or path.stat().st_size != entry["bytes"] or sha(path) != entry["sha256"]:
            problems.append(f"{name} 缺失或被改动")
    if problems:
        return problems
    doc = glb(folder / "avatar.glb")
    clips = {a.get("name") for a in doc.get("animations", [])}
    if clips != set(manifest["clips"]):
        problems.append("动作片段不完整")
    if len(doc.get("skins", [])) != 1 or len(doc["skins"][0]["joints"]) != len(manifest["bones"]):
        problems.append("骨骼不完整")
    names = [m.get("extras", {}).get("targetNames", []) for m in doc["meshes"]]
    if sorted(sum(names, [])) != sorted(manifest["shapes"]):
        problems.append("表情形变不完整")
    if doc.get("extensionsRequired"):
        problems.append("包含非标准扩展")
    for clip, q in manifest["quality"].items():
        for key, limit in LIMITS.items():
            if q[key] > limit and not (key == "loop_gap" and not manifest["clips"][clip]["loop"]):
                problems.append(f"动作 {clip} 的 {key}={q[key]} 超过 {limit}")
    try:
        with zipfile.ZipFile(folder / "avatar.usdz") as z:
            pictures = [n for n in z.namelist() if n.lower().endswith((".png", ".jpg", ".jpeg"))]
        if len(pictures) < len(doc.get("images", [])):
            problems.append("USDZ 贴图不完整")
    except zipfile.BadZipFile:
        problems.append("USDZ 无效")
    checker = shutil.which("usdchecker")
    if checker:
        done = subprocess.run([checker, str(folder / "avatar.usdz")], capture_output=True, text=True, timeout=120)
        if done.returncode:
            problems.append("usdchecker: " + (done.stdout + done.stderr).strip()[-240:])
    return problems


def look_marks(job, work):
    """A look file may say where the eyes and mouth are, in body units."""
    look = job["look"]
    if not look.get("eyes") and not look.get("mouth"):
        return None
    view = json.loads((work / "anatomy.json").read_text())["view"]
    size, scale, (cx, _, cz) = view["size"], view["scale"], view["centre"]
    place = lambda x, z: [((x - cx) / scale + 0.5) * size, (0.5 - (z - cz) / scale) * size]
    marks = {}
    if look.get("eyes"):
        both = look["eyes"]
        if "at" in both:                       # one eye, mirrored
            (x, z), r = both["at"], both["r"]
            both = {"L": {"at": [x, z], "r": r}, "R": {"at": [-x, z], "r": r}}
        marks["eyes"] = {k: [*place(*e["at"]), e["r"][0] / scale * size, e["r"][1] / scale * size] for k, e in both.items()}
    if look.get("mouth"):
        marks["mouth"] = [place(*q) for q in look["mouth"]]
    if look.get("width"):
        marks["width"] = look["width"] / scale * size
    path = work / "marks.json"
    path.write_text(json.dumps(marks))
    return path


def look_at(photos, job, work, engine, log):
    """Work out the toy's materials and parts from its photos. Returns a note
    when that was not possible; the toy is then built as generated."""
    files = [Path(p).expanduser().resolve() for p in photos]
    if any(not f.is_file() for f in files):
        raise Failure("找不到照片文件")
    ready = "import sys; sys.path.insert(0, sys.argv[1]); import observe; sys.exit(not (observe.weights() and observe.server()))"
    if subprocess.run([str(python()), "-c", ready, str(ENGINE)], capture_output=True).returncode:
        return "本机没有看图模型，外观保持生成时的样子"
    try:
        run([*engine, ENGINE / "views.py", "--", work / "job.json"], 300, log)
        run([python(), ENGINE / "observe.py", work, *files], 600, log)
        job["look"] = json.loads((work / "look.json").read_text())
    except (Failure, ValueError, OSError):
        return "没能看懂照片，外观保持生成时的样子"
    job["look"]["map"] = str(work / job["look"]["map"])
    (work / "job.json").write_text(json.dumps(job))
    return None


def build(args):
    source = Path(args.model).expanduser().resolve()
    if not source.is_file() or source.suffix.lower() not in KINDS:
        raise Failure("请提供 GLB、USDZ、FBX 或 OBJ 模型")
    if not 64 <= source.stat().st_size <= MAX_INPUT:
        raise Failure("模型文件大小超出范围")
    target = Path(args.out).expanduser().resolve()
    if target.exists() and not args.replace:
        raise Failure("输出目录已存在；加 --replace 覆盖上一次的结果")
    if target.exists() and any(target.iterdir()) and not (target / "manifest.json").exists():
        raise Failure("输出目录里有别的文件，不会覆盖")
    state = doctor(args)
    if not state["ready"]:
        raise Failure("运行环境未就绪，先运行 live3d.py setup")
    begin = time.monotonic()
    target.parent.mkdir(parents=True, exist_ok=True)
    say = lambda stage: print(json.dumps({"stage": stage}), file=sys.stderr, flush=True)
    # Work beside the target so the final move is atomic and stays private.
    with tempfile.TemporaryDirectory(prefix=".live3d-", dir=target.parent) as scratch:
        work, out = Path(scratch) / "work", Path(scratch) / "out"
        work.mkdir()
        out.mkdir()
        log = work / "engine.log"
        job = {"input": str(source), "work": str(work), "output": str(out), "triangles": args.triangles,
               "texture": args.texture, "yaw": args.yaw}
        if args.look:
            file = Path(args.look).expanduser().resolve()
            job["look"] = json.loads(file.read_text())
            if job["look"].get("map"):
                job["look"]["map"] = str(file.parent / job["look"]["map"])
        (work / "job.json").write_text(json.dumps(job))
        engine = [blender(), "-b", "--factory-startup", "--python-exit-code", "1", "--python"]
        skipped = None
        try:
            if args.photos and not args.look:
                say("looking")
                skipped = look_at(args.photos, job, work, engine, log)
            say("measuring")
            run([*engine, ENGINE / "prepare.py", "--", work / "job.json"], 300, log)
            say("finding-face")
            marks = look_marks(job, work) if job.get("look") and not args.marks else args.marks
            if marks:
                run([python(), ENGINE / "marks.py", Path(marks).expanduser().resolve(), work / "face.json"], 60, log)
            else:
                run([python(), ENGINE / "landmarks.py", work, root() / "face_landmarker.task"], 120, log)
            say("animating")
            run([*engine, ENGINE / "build.py", "--", work / "job.json"], 600, log)
            if not args.no_preview:
                say("filming")
                run([*engine, ENGINE / "preview.py", "--", work / "job.json"], 600, log)
                film(work, out)
        finally:
            if args.keep_work:
                keep = Path(args.keep_work).expanduser().resolve()
                shutil.copytree(work, keep, dirs_exist_ok=True)
        info = json.loads((work / "character.json").read_text())
        shutil.copy(work / "face.png", out / "face.png")
        if (work / "seen.png").exists():
            shutil.copy(work / "seen.png", out / "seen.png")
        files = {p.name: {"bytes": p.stat().st_size, "sha256": sha(p)} for p in sorted(out.iterdir())}
        manifest = {
            "contract": CONTRACT, "name": (args.name or source.stem)[:60], "kind": info["kind"],
            "source": {"sha256": sha(source), **info["source"]}, "files": files,
            "axes": {"up": "+Y", "forward": "+Z", "height": 1.0},
            "vertices": info["vertices"], "triangles": info["triangles"], "fps": info["fps"],
            "bones": info["bones"], "shapes": info["shapes"], "clips": info["clips"], "arm_reach": info["reach"],
            "visemes": {k: v for k, v in VISEMES.items()} if "jawOpen" in info["shapes"] else {},
            "look": (job.get("look") or {}).get("seen"),
            "quality": info["quality"], "notes": info["notes"] + ([skipped] if skipped else []), "seconds": round(time.monotonic() - begin, 1)}
        (out / "manifest.json").write_text(json.dumps(manifest, indent=1, ensure_ascii=False))
        say("checking")
        problems = verify(out, manifest)
        if problems:
            raise Failure("质量检查未通过：" + "；".join(problems))
        for p in out.iterdir():
            p.chmod(0o600)
        out.chmod(0o700)
        old = Path(scratch) / "previous"
        if target.exists():
            target.rename(old)
        try:
            out.rename(target)
        except OSError:
            if old.exists():
                old.rename(target)
            raise
    return summary(target, manifest)


def film(work, out):
    ffmpeg = shutil.which("ffmpeg") or "/opt/homebrew/bin/ffmpeg"
    if not Path(ffmpeg).exists():
        return
    run([ffmpeg, "-v", "error", "-y", "-framerate", "30", "-i", work / "film" / "%05d.png", "-pix_fmt", "yuv420p",
         "-c:v", "libx264", "-crf", "19", "-movflags", "+faststart", out / "preview.mp4"], 300)


def summary(folder, m):
    return {"ok": True, "folder": str(folder), "kind": m["kind"], "shapes": len(m["shapes"]), "clips": list(m["clips"]),
            "notes": m["notes"], "seconds": m["seconds"], "files": {k: v["bytes"] for k, v in m["files"].items()}}


def check(args):
    folder = Path(args.folder).expanduser().resolve()
    try:
        manifest = json.loads((folder / "manifest.json").read_text())
    except (OSError, ValueError) as e:
        raise Failure("这里没有有效的 manifest.json") from e
    if manifest.get("contract") != CONTRACT:
        raise Failure("不支持的角色包版本")
    problems = verify(folder, manifest)
    if problems:
        raise Failure("；".join(problems))
    return summary(folder, manifest)


def main(argv=None):
    p = argparse.ArgumentParser(prog="live3d", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="command", required=True)
    sub.add_parser("setup").set_defaults(go=setup)
    sub.add_parser("doctor").set_defaults(go=doctor)
    c = sub.add_parser("check")
    c.add_argument("folder")
    c.set_defaults(go=check)
    b = sub.add_parser("build")
    b.add_argument("model")
    b.add_argument("--out", required=True)
    b.add_argument("--name")
    b.add_argument("--marks", help="JSON with eyes and mouth placed on face.png, for faces the detector cannot read")
    b.add_argument("--yaw", type=float, default=0, help="degrees to turn a model that does not face front")
    b.add_argument("--triangles", type=int, default=48000)
    b.add_argument("--texture", type=int, default=1024, choices=(512, 1024, 2048))
    b.add_argument("--replace", action="store_true")
    b.add_argument("--no-preview", action="store_true")
    b.add_argument("--look", help="likeness file: photo-measured paint, surface detail and fur (see SKILL.md)")
    b.add_argument("--photos", nargs="+", help="the owner's photos, front first: materials, fur, parts and face are found automatically")
    b.add_argument("--keep-work", help="copy engine work files here for diagnosis")
    b.set_defaults(go=build)
    args = p.parse_args(argv)
    if args.command == "build" and not 4000 <= args.triangles <= 120000:
        p.error("--triangles must be between 4000 and 120000")
    try:
        print(json.dumps(args.go(args), ensure_ascii=False, indent=1))
    except Failure as e:
        print(json.dumps({"ok": False, "error": str(e)}, ensure_ascii=False))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
