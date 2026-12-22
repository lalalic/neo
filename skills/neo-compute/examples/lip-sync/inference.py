#!/usr/bin/env python3
"""One-shot OpenSpline adapter for the generic Neo Compute container contract."""
import argparse
import asyncio
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import urllib.request


def probe(path):
    raw = subprocess.check_output([
        'ffprobe', '-v', 'error', '-show_streams', '-show_format', '-of', 'json', str(path)
    ], timeout=30)
    return json.loads(raw)


def check_video(path):
    info = probe(path)
    kinds = {s['codec_type']: s for s in info['streams']}
    duration = float(info['format']['duration'])
    if not (duration > 0 and kinds.get('video', {}).get('codec_name') == 'h264'
            and kinds.get('audio', {}).get('codec_name') == 'aac'):
        raise RuntimeError('output lacks positive-duration H.264/AAC streams')
    return duration


async def record(url, portrait, audio, output, timeout):
    from openspline import Openspline
    frames = sounds = 0
    encoder = None
    # Use an absolute deadline; a stalled remote stream must not spin indefinitely.
    deadline = time.monotonic() + timeout
    try:
        async with Openspline(url=url, timeout=min(timeout, 120), viewer_timeout=120).avatar(
                str(portrait), quality='low') as avatar:
            await avatar.viewer()
            avatar.session['transport'] = 'websocket'
            stream = await avatar.media()
            playback = asyncio.create_task(avatar.play_file(str(audio)))
            try:
                while True:
                    if playback.done() and stream.frames.empty():
                        await playback
                        break
                    remaining = deadline - time.monotonic()
                    if remaining <= 0:
                        raise TimeoutError('OpenSpline render deadline exceeded')
                    try:
                        kind, frame = await asyncio.wait_for(anext(stream), min(5, remaining))
                    except asyncio.TimeoutError:
                        if playback.done():
                            await playback
                            break
                        continue
                    if kind == 'audio':
                        sounds += 1
                        stream.acknowledge()
                    elif kind == 'video' and stream.idle_ack is None:
                        rgb = frame.to_ndarray(format='rgb24')
                        if encoder is None:
                            height, width = rgb.shape[:2]
                            encoder = subprocess.Popen([
                                'ffmpeg', '-hide_banner', '-loglevel', 'error', '-y',
                                '-f', 'rawvideo', '-pixel_format', 'rgb24', '-video_size',
                                f'{width}x{height}', '-framerate', '25', '-i', 'pipe:0',
                                '-i', str(audio), '-map', '0:v:0', '-map', '1:a:0',
                                '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-preset', 'veryfast',
                                '-crf', '24', '-c:a', 'aac', '-shortest', '-movflags', '+faststart',
                                str(output)
                            ], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL)
                        encoder.stdin.write(rgb.tobytes())
                        frames += 1
                if not frames or not sounds:
                    raise RuntimeError('OpenSpline emitted no synchronized media')
            finally:
                if not playback.done():
                    playback.cancel()
                    await asyncio.gather(playback, return_exceptions=True)
        if encoder is None:
            raise RuntimeError('missing video encoder')
        encoder.stdin.close()
        if encoder.wait(timeout=30):
            raise RuntimeError('ffmpeg failed')
    finally:
        if encoder is not None and encoder.poll() is None:
            encoder.kill()
            encoder.wait(timeout=10)
    duration = check_video(output)
    print(json.dumps({'event': 'openspline_rendered', 'videoFrames': frames,
                      'audioFrames': sounds, 'durationSeconds': duration}), flush=True)
    return duration


def wait_ready(server, url, timeout):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if server.poll() is not None:
            raise RuntimeError(f'OpenSpline exited ({server.returncode}) before ready')
        try:
            with urllib.request.urlopen(url + '/readyz', timeout=2) as response:
                if any(w.get('ready') is True for w in json.load(response).get('workers', [])):
                    return
        except (OSError, ValueError):
            pass
        time.sleep(1)
    raise TimeoutError('OpenSpline readiness deadline exceeded')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--upstream', type=Path, default=Path('/opt/openspline'))
    parser.add_argument('--input', type=Path, default=Path(os.environ.get('NEO_GPU_INPUT_DIR', '/neo/input')))
    parser.add_argument('--output', type=Path, default=Path(os.environ.get('NEO_GPU_OUTPUT_DIR', '/neo/output')))
    parser.add_argument('--backend', choices=['gpu', 'test'], default='gpu')
    parser.add_argument('--port', type=int, default=7860)
    parser.add_argument('--timeout', type=int, default=900)
    args = parser.parse_args()
    if args.timeout < 1:
        parser.error('timeout must be positive')
    portrait = args.input / 'portrait.png'
    audio = args.input / 'speech.wav'
    if not portrait.is_file() or not audio.is_file():
        raise RuntimeError('required inputs: portrait.png, speech.wav')
    from PIL import Image
    with Image.open(portrait) as image:
        image.verify()
    audio_info = probe(audio)
    source_duration = float(audio_info['format']['duration'])
    if not any(s['codec_type'] == 'audio' for s in audio_info['streams']) or not 0 < source_duration <= 120:
        raise RuntimeError('speech.wav must contain up to 120 seconds of audio')
    args.output.mkdir(parents=True, exist_ok=True)
    result = args.output / 'result.mp4'
    if result.exists():
        raise FileExistsError(result)
    env = os.environ.copy()
    # A local backend must never accidentally select OpenSpline Cloud credentials.
    env.pop('OPENSPLINE_API_KEY', None)
    os.environ.pop('OPENSPLINE_API_KEY', None)
    url = f'http://127.0.0.1:{args.port}'
    deadline = time.monotonic() + args.timeout

    def remaining():
        seconds = deadline - time.monotonic()
        if seconds <= 0:
            raise TimeoutError('total inference deadline exceeded')
        return seconds
    with tempfile.TemporaryDirectory(prefix='openspline-') as work:
        env['OPENSPLINE_RUNTIME_DIR'] = work
        env['OPENSPLINE_PUBLIC_URL'] = url
        if args.backend == 'gpu':
            import torch
            if not torch.cuda.is_available():
                raise RuntimeError('CUDA GPU is required')
            models = Path(work) / 'models'
            subprocess.run([sys.executable, '-m', 'openspline_server.cli', 'models',
                            '--quality', 'low', '--directory', str(models)],
                           cwd=args.upstream, env=env, check=True, timeout=remaining())
            env['OPENSPLINE_MODEL_DIR'] = str(models / 'avatar')
            env['OPENSPLINE_AUDIO_MODEL_DIR'] = str(models / 'audio')
        else:
            print('LOCAL CPU TEST BACKEND: no lip-sync inference', flush=True)
        server = subprocess.Popen([sys.executable, '-m', 'openspline_server.cli', 'serve',
                                  '--host', '127.0.0.1', '--port', str(args.port), '--backend', args.backend,
                                  '--config', str(args.upstream / 'workers.yaml')], cwd=args.upstream, env=env)
        fd, partial = tempfile.mkstemp(prefix='.render-', suffix='.mp4', dir=args.output)
        os.close(fd)
        partial = Path(partial)
        try:
            wait_ready(server, url, min(remaining(), 480))
            seconds = remaining()
            duration = asyncio.run(asyncio.wait_for(record(url, portrait, audio, partial, seconds), seconds))
            if abs(duration - source_duration) > max(0.5, source_duration * 0.1):
                raise RuntimeError('output duration differs from source audio')
            # Publish only after all validation; never replace an existing output.
            os.link(partial, result)
            print('LIP_SYNC_OUTPUT_VERIFIED', result.name, flush=True)
        finally:
            partial.unlink(missing_ok=True)
            if server.poll() is None:
                server.terminate()
                try:
                    server.wait(timeout=15)
                except subprocess.TimeoutExpired:
                    server.kill()
                    server.wait(timeout=10)


if __name__ == '__main__':
    main()
