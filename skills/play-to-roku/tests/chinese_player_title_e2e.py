#!/usr/bin/env python3
"""Verify Chinese playback labels in the Roku native SceneGraph UI."""
import os as _guard_os
if _guard_os.environ.get("NEO_ROKU_ALLOW_DEVICE_TEST") != "1":
    raise SystemExit("Explicit device test approval required")
import time
import urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path

API = "http://10.0.0.35:8060"

def press(key):
    with urllib.request.urlopen(urllib.request.Request(API+"/keypress/"+key,data=b"",method="POST"),timeout=5) as f:
        assert f.status == 200
    time.sleep(.35)

def screen():
    with urllib.request.urlopen(API+"/query/app-ui",timeout=6) as f:
        root = ET.fromstring(f.read())
    assert root.findtext("status")=="OK"
    def node(name):
        return next((n for n in root.iter() if n.get("name")==name),None)
    title, banner, category = map(node, ("playerTitle","playerBanner","section"))
    assert title is not None and banner is not None and category is not None
    return title.get("text"),banner.get("visible")!="false",category.get("text")

def main():
    root = Path(__file__).resolve().parents[1]
    xml=ET.parse(root/"channel/components/MainScene.xml")
    title=next(n for n in xml.iter("Label") if n.get("id")=="playerTitle")
    assert next(title.iter("Font")).get("uri")=="pkg:/fonts/NotoSansCJKsc-Roku.otf"
    press("Home")
    with urllib.request.urlopen(urllib.request.Request(API+"/launch/dev",data=b"",method="POST"),timeout=5) as r:
        assert r.status in (200,204)
    time.sleep(1.6)
    press("Right");press("Right")
    assert "电视直播" in screen()[2]
    press("Select");time.sleep(.6)
    assert screen()[:2]==("北京卫视",True),screen()
    print("PASS BTV-1 Chinese player title")
    press("Back")
    assert not screen()[1]
    for i in range(5):press("Down")
    press("Select");time.sleep(.6)
    assert screen()[:2]==("CCTV-13 新闻",True),screen()
    print("PASS CCTV-13 Chinese player title")
    press("Back")
    assert not screen()[1]
    print("ROKU_CHINESE_PLAYER_TITLE_E2E_PASS")

if __name__=="__main__":main()
