"""Non-billing actual native runtime + upstream CPU test backend contract E2E.
Usage: python test_runtime.py --upstream PATH --runtime PATH
Run inside a Python environment with OpenSpline's public server and SDK/media.
"""
import argparse
import contextlib
import http.client
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time


def port():
    with socket.socket() as s:
        s.bind(('127.0.0.1', 0))
        return s.getsockname()[1]


def request(p, method, path, body=None):
    with contextlib.closing(http.client.HTTPConnection('127.0.0.1', p, timeout=5)) as c:
        c.request(method, path, body=body)
        resp = c.getresponse()
        return resp.status, resp.read()


def eventually(call, timeout=15):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            state = call()
            if state:
                return state
        except OSError:
            pass
        time.sleep(.15)
    raise TimeoutError('local runtime test timed out')


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--upstream', required=True, type=Path)
    ap.add_argument('--runtime', required=True, type=Path)
    args = ap.parse_args()
    with tempfile.TemporaryDirectory(prefix='neo-lip-sync-e2e-') as tmp:
        from PIL import Image
        root = Path(tmp)
        image = root/'portrait.png'; audio = root/'speech.wav'; result = root/'download.mp4'
        Image.open(args.upstream/'media/examples/professor.gif').convert('RGB').save(image)
        subprocess.run(['ffmpeg','-v','error','-f','lavfi','-i','sine=frequency=440:sample_rate=24000:duration=3','-ac','1',str(audio)],check=True)
        outer, inner = port(), port()
        while inner == outer:
            inner = port()
        cmd=[sys.executable,str(Path(__file__).with_name('inference.py').resolve()),'--upstream',str(args.upstream.resolve()),'--backend','test','--port',str(inner),'--timeout','90']
        env={**os.environ,'NEO_GPU_MODE':'batch','NEO_GPU_PORT':str(outer),'NEO_GPU_INPUT_DIR':str(root/'input'),'NEO_GPU_OUTPUT_DIR':str(root/'output'),'NEO_GPU_CMD_JSON':json.dumps(cmd)}
        with (root/'runtime.log').open('w+') as log:
            runtime=subprocess.Popen([str(args.runtime.resolve())],env=env,stdout=log,stderr=log)
            try:
                eventually(lambda: request(outer,'GET','/health')[0]==200)
                for item in (image,audio):
                    assert request(outer,'POST','/inputs/'+item.name,item.read_bytes())[0]==200
                assert request(outer,'POST','/start',b'{}')[0]==202
                assert request(outer,'POST','/start',b'{}')[0]==409
                def final():
                    status,body=request(outer,'GET','/status')
                    assert status==200
                    state=json.loads(body)
                    return state if state['phase'] in ('completed','failed') else None
                state=eventually(final,120)
                assert state['phase']=='completed',state
                status,media=request(outer,'GET','/outputs/result.mp4')
                assert status==200
                result.write_bytes(media)
                from inference import check_video
                duration=check_video(result)
                assert 2.5<duration<3.5,duration
                print('PASS native batch transport: H.264/AAC MP4',duration,'seconds; CPU test backend, no inference')
            finally:
                if runtime.poll() is None:
                    runtime.terminate()
                    try: runtime.wait(timeout=10)
                    except subprocess.TimeoutExpired: runtime.kill(); runtime.wait()
                if sys.exc_info()[0]:
                    log.seek(0); print(log.read()[-6000:],file=sys.stderr)

if __name__=='__main__': main()
