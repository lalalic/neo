#!/usr/bin/env python3
"""Roku-native category navigation after video playback; drives ECP keys."""
import os as _guard_os
if _guard_os.environ.get("NEO_ROKU_ALLOW_DEVICE_TEST") != "1":
    raise SystemExit("Explicit device test approval required")
import time,urllib.request,xml.etree.ElementTree as E
ROOT='http://10.0.0.35:8060'
def press(k):
 with urllib.request.urlopen(urllib.request.Request(ROOT+'/keypress/'+k,data=b'',method='POST'),timeout=5) as resp:assert resp.status==200
 time.sleep(.3)
def get(path):
 with urllib.request.urlopen(ROOT+path,timeout=6) as resp:return E.fromstring(resp.read())
def state():
 root=get('/query/app-ui')
 if root.findtext('status')!='OK':return ('', '', '')
 def label(name):return next((x.get('text') for x in root.iter('Label') if x.get('name')==name),'')
 def visible(name):
  x=next((x for x in root.iter() if x.get('name')==name),None)
  return x is not None and x.get('visible')!='false'
 return (label('section'),label('heroTitle'),visible('video'))
def wait(predicate,title,seconds=15):
 limit=time.monotonic()+seconds
 while time.monotonic()<limit:
  s=state()
  if predicate(s):
   print('PASS',title,s,flush=True)
   return s
  time.sleep(.3)
 raise AssertionError(f'{title}: {s}')
apps=get('/query/apps')
assert any(n.get('id')=='dev' and n.get('version')=='1.0.19' for n in apps.iter('app'))
press('Home')
with urllib.request.urlopen(urllib.request.Request(ROOT+'/launch/dev',data=b'',method='POST'),timeout=5) as resp:
 assert resp.status in (200,204)
wait(lambda s:'电影' in s[0],'cold-start movies')
press('Right')
wait(lambda s:'电视剧' in s[0],'right to TV')
press('Select')
wait(lambda s:'选集' in s[0],'TV episode picker')
press('Right')
wait(lambda s:'电视直播' in s[0],'right FROM episodes to live')
press('Left')
wait(lambda s:'电视剧' in s[0],'left from live to TV')
press('Select')
wait(lambda s:'选集' in s[0],'return to episode picker')
press('Select')
wait(lambda s:s[2],'video visible')
limit=time.monotonic()+20
while time.monotonic()<limit:
 player=get('/query/media-player')
 if player.get('state')=='play':break
 time.sleep(.5)
assert player.get('state')=='play',player.attrib
print('PASS VOD playback',player.attrib)
press('Right')
progress=get('/query/app-ui')
bar=next((x for x in progress.iter() if x.get('name')=='seekProgress'),None)
assert bar is not None and bar.get('visible')!='false'
print('PASS playback Right shows seek bar')
press('Back')
wait(lambda s:'选集' in s[0] and not s[2],'Back to episode picker')
press('Left')
wait(lambda s:'电影' in s[0],'left FROM returned episodes to movies')
press('Right')
wait(lambda s:'电视剧' in s[0],'right on main screen')
print('NEO_V119_NAV_AFTER_PLAYBACK_PASS')
