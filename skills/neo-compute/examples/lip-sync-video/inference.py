#!/usr/bin/env python3
"""Neo Compute video-to-video workload; preserve the full source frame."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def probe(path):
    return json.loads(subprocess.check_output(
        ["ffprobe", "-v", "error", "-show_streams", "-show_format", "-of", "json", str(path)],
        timeout=30))


def video_size(info):
    video = next(s for s in info["streams"] if s["codec_type"] == "video")
    return int(video["width"]), int(video["height"])


def duration(info):
    return float(info["format"]["duration"])


def run(source, audio, output, upstream, timeout):
    source, audio, output = map(lambda x: Path(x).resolve(), (source, audio, output))
    dims = video_size(probe(source))
    voice_duration = duration(probe(audio))
    if not 0 < voice_duration <= 120 or output.exists():
        raise ValueError("Invalid target duration or existing output")
    with tempfile.TemporaryDirectory(prefix="neo-muse-") as work:
        root = Path(work)
        # Fixed private names avoid passing arbitrary input paths to upstream shell commands.
        normalized = root / "source.mp4"
        target_voice = root / "speech.wav"
        subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-i", str(source),
                        "-map", "0:v:0", "-an", "-vf", "fps=25", "-pix_fmt", "yuv420p",
                        "-c:v", "libx264", "-crf", "17", str(normalized)], check=True, timeout=90)
        subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-i", str(audio),
                        "-map", "0:a:0", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le",
                        str(target_voice)], check=True, timeout=60)
        config = root / "config.json"  # OmegaConf also accepts JSON.
        config.write_text(json.dumps({"shot": {"video_path": str(normalized), "audio_path": str(target_voice),
                                                 "result_name": "speech.mp4"}}))
        results = root / "results"
        subprocess.run([sys.executable, "-m", "scripts.inference",
                        "--inference_config", str(config), "--result_dir", str(results),
                        "--unet_model_path", "models/musetalkV15/unet.pth",
                        "--unet_config", "models/musetalkV15/musetalk.json",
                        "--version", "v15", "--use_float16", "--batch_size", "4"],
                       cwd=upstream, check=True, timeout=timeout)
        generated = results / "v15" / "speech.mp4"
        # The pinned upstream catches some exceptions; success requires a real verified file.
        if not generated.is_file() or video_size(probe(generated)) != dims:
            raise RuntimeError("MuseTalk did not return the original frame size")
        if abs(duration(probe(generated)) - voice_duration) > .15:
            raise RuntimeError("MuseTalk result duration does not match the voice")
        temp_out = root / "result.mp4"
        # Preserve the authorized source narration, not an upstream re-encode.
        subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-i", str(generated),
                        "-i", str(target_voice), "-map", "0:v:0", "-map", "1:a:0",
                        "-c:v", "copy", "-c:a", "aac", "-shortest", "-movflags", "+faststart",
                        str(temp_out)], check=True, timeout=90)
        result = probe(temp_out)
        kinds = {s["codec_type"]: s for s in result["streams"]}
        if kinds["video"]["codec_name"] != "h264" or kinds["audio"]["codec_name"] != "aac":
            raise RuntimeError("Invalid video result")
        if abs(duration(result) - voice_duration) > .15:
            raise RuntimeError("Final clip duration mismatch")
        output.parent.mkdir(parents=True, exist_ok=True)
        # Publish on the destination filesystem, atomically and without overwrites.
        import shutil
        with tempfile.NamedTemporaryFile(dir=output.parent) as f, temp_out.open("rb") as source_file:
            shutil.copyfileobj(source_file, f)
            f.flush()
            os.fsync(f.fileno())
            os.link(f.name, output)
        print(json.dumps({"engine": "musetalk-v1.5", "preservedFrame": list(dims),
                          "durationSeconds": duration(result)}), flush=True)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--upstream", type=Path, default=Path("/opt/musetalk"))
    p.add_argument("--input", type=Path, default=Path(os.environ.get("NEO_GPU_INPUT_DIR", "/neo/input")))
    p.add_argument("--output", type=Path, default=Path(os.environ.get("NEO_GPU_OUTPUT_DIR", "/neo/output")))
    p.add_argument("--timeout", type=int, default=900)
    a = p.parse_args()
    run(a.input / "visual.mp4", a.input / "speech.wav", a.output / "result.mp4", a.upstream, a.timeout)


if __name__ == "__main__":
    main()
