#!/usr/bin/env python3
"""Optional owner-local FaceFusion 3.5.4 EDTalk lip-sync engine for Playground.

Install as gnm-runtime-v1/owner-engines/personal-facefusion-lipsync/run.py.
Uses the existing FaceFusion installation, not another inference pipeline.
The parent supervisor owns cancellation, deadlines, and the private node lock.
"""
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import time

REVISION = "a498f3d6182e318fdb0d9ec0f597f1a15b7a559d"
MODEL = "edtalk_256"


def run(args, **kwargs):
    return subprocess.run([str(a) for a in args], check=True, stdin=subprocess.DEVNULL, **kwargs)


def probe(file):
    result = run(["ffprobe", "-v", "error", "-protocol_whitelist", "file", "-show_streams", "-show_format", "-of", "json", file],
                 stdout=subprocess.PIPE, text=True, timeout=30)
    return json.loads(result.stdout)


def duration(meta, kind):
    stream = next(s for s in meta["streams"] if s["codec_type"] == kind)
    seconds = float(stream.get("duration") or meta["format"]["duration"])
    if not math.isfinite(seconds) or seconds <= 0:
        raise ValueError("Invalid stream duration")
    return seconds


def main():
    if len(sys.argv) != 4:
        raise ValueError("Usage: run.py GNM_RUNTIME VIDEO VOICE")
    folder = Path.cwd().resolve()
    video, voice = (Path(x).resolve(strict=True) for x in sys.argv[2:4])
    if any(p.parent != folder or not p.is_file() for p in (video, voice)):
        raise ValueError("Inputs must be in the private run folder")
    ff = Path.home() / ".neo/data/app/studio-live-facefusion/v3.5.4"
    upstream, python = ff / "upstream", ff / ".venv/bin/python"
    if (ff / "ready").read_text().strip() != REVISION or not python.is_file():
        raise RuntimeError("Pinned FaceFusion runtime not ready")
    head = run(["git", "-C", upstream, "rev-parse", "HEAD"], stdout=subprocess.PIPE, text=True, timeout=10).stdout.strip()
    if head != REVISION:
        raise RuntimeError("FaceFusion source revision mismatch")
    v = probe(video); a = probe(voice)
    source_s, voice_s = duration(v, "video"), duration(a, "audio")
    if not 0.1 <= source_s <= 60.1 or not 0.1 <= voice_s <= 120.1:
        raise ValueError("Video <=60s, voice <=120s required")
    started = time.monotonic()
    # A longer voice loops the original frames; a shorter voice trims the video.
    # Remux the already-canonical H.264 rather than encoding it a second time.
    target = folder / "facefusion-target.mp4"
    run(["ffmpeg", "-nostdin", "-loglevel", "error", "-y", "-stream_loop", "-1",
         "-i", video, "-map", "0:v:0", "-an", "-t", f"{voice_s:.6f}", "-c:v", "copy",
         "-movflags", "+faststart", target], timeout=60)
    if abs(duration(probe(target), "video") - voice_s) > 0.25:
        raise RuntimeError("Reference timeline does not match speech")
    env = dict(os.environ)
    # Do not import the parent GNM runtime's Python packages into FaceFusion.
    env.pop("PYTHONPATH", None)
    env.update(PYTHONNOUSERSITE="1", PYTHONDONTWRITEBYTECODE="1", OMP_NUM_THREADS="1")
    jobs = folder / "facefusion-jobs"
    temp = folder / "facefusion-temp"
    jobs.mkdir(mode=0o700, exist_ok=True)
    temp.mkdir(mode=0o700, exist_ok=True)
    rendered = folder / "facefusion-rendered.mp4"
    print("FaceFusion 3.5.4 / EDTalk 256; original-video lip sync", flush=True)
    # Upstream headless workflow retains its own content/weight validation.
    run([python, upstream / "facefusion.py", "headless-run",
         "--source-paths", voice, "--target-path", target, "--output-path", rendered,
         "--jobs-path", jobs, "--temp-path", temp, "--processors", "lip_syncer",
         "--lip-syncer-model", MODEL, "--lip-syncer-weight", "0.5",
         "--execution-providers", "coreml", "cpu", "--execution-thread-count", "4",
         "--face-selector-mode", "one", "--face-detector-model", "yolo_face",
         "--face-mask-types", "box", "--output-video-fps", "25",
         "--output-video-encoder", "libx264", "--output-video-preset", "veryfast",
         "--output-video-quality", "75", "--output-audio-encoder", "aac",
         "--video-memory-strategy", "tolerant", "--log-level", "info"],
        cwd=upstream, env=env)
    out = probe(rendered)
    if abs(duration(out, "video") - voice_s) > .25 or abs(duration(out, "audio") - voice_s) > .25:
        raise RuntimeError("FaceFusion output failed duration validation")
    run(["ffmpeg", "-nostdin", "-v", "error", "-xerror", "-i", rendered,
         "-map", "0:v:0", "-map", "0:a:0", "-f", "null", "-"], timeout=120)
    os.replace(rendered, folder / "result.mp4")
    report = {"engine": "facefusion", "revision": REVISION, "model": MODEL,
              "voice_s": voice_s, "wall_s_worknode": round(time.monotonic()-started, 2),
              "output_bytes": (folder / "result.mp4").stat().st_size}
    (folder / "result.json.tmp").write_text(json.dumps(report) + "\n")
    os.replace(folder / "result.json.tmp", folder / "result.json")


if __name__ == "__main__":
    main()
