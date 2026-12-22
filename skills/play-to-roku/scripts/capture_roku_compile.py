#!/usr/bin/env python3
"""Capture Roku developer compile/launch logs while a package is installed."""
import socket,threading,time,os,tempfile
from pathlib import Path
out=Path(os.environ.get("NEO_ROKU_COMPILE_LOG", str(Path(tempfile.mkdtemp(prefix="roku-compile-"))/"compile.log")))
log=[]
def read(p):
    try:
        with socket.create_connection((os.environ.get("NEO_ROKU_TV_IP", "10.0.0.35"),p),timeout=4) as s:
            s.settimeout(.5)
            until=time.monotonic()+28
            while time.monotonic()<until:
                try:
                    part=s.recv(65536)
                    if not part:break
                    log.append((p,part.decode("utf8","replace")))
                except socket.timeout:pass
    except Exception as e:
        log.append((p,str(e)))
threads=[threading.Thread(target=read,args=(p,),daemon=True) for p in [8085,8080]]
for t in threads:t.start()
for t in threads:t.join()
body="".join(f"PORT {p}: {b}" for p,b in log)
out.write_text(body,encoding="utf8")
print("debug_lines",len(body.splitlines()),"bytes",len(body))
for line in body.splitlines():
    if any(token in line.lower() for token in ("error","failed","compile","syntax","invalid","maincene","mainscene")):
        print(line[:350])
