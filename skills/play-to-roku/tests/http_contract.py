#!/usr/bin/env python3
"""Read-only comparison against isolated stage; never operates the TV."""
import json, sys, urllib.request, urllib.error
stage,live=sys.argv[1:3]
def get(base,path,headers=None):
    req=urllib.request.Request(base+path,headers=headers or {})
    try:
        with urllib.request.urlopen(req,timeout=8) as r:return r.status,r.headers,r.read()
    except urllib.error.HTTPError as e:return e.code,e.headers,e.read()
for path in ['/health','/live']:
    a,_,raw=get(stage,path); b,_,old=get(live,path)
    assert a==b==200 and json.loads(raw)==json.loads(old),path
    print('PASS',path)
a,_,raw=get(stage,'/service/status'); s=json.loads(raw); assert a==200 and s['engine']=='rust' and s['features']['live_tv']==7
for path in ['/episodes?show=bad%2Fshow','/play?show=bad%2Fshow&id=bad%2Fid']:
    assert get(stage,path)[0]==400,path
assert get(stage,'/spotify/playlists')[0]==404
status,h,raw=get(stage,'/demo.mp4',{'Range':'bytes=0-99'}); assert status==206 and len(raw)==100 and h['Content-Range'].startswith('bytes 0-99/')
assert get(stage,'/simulator')[0]==200
print('PASS status, invalid IDs, removed Spotify API, MP4 range, simulator')
