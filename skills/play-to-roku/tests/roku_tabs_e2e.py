#!/usr/bin/env python3
"""Roku native directional navigation + search E2E.

Uses Roku ECP, not Chrome simulation. Do not run on the user's TV during
active viewing without permission, as it drives remote buttons.
"""
import os as _guard_os
if _guard_os.environ.get("NEO_ROKU_ALLOW_DEVICE_TEST") != "1":
    raise SystemExit("Explicit device test approval required")
import time
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET

HOST="10.0.0.35"
BASE=f"http://{HOST}:8060"

def get(path):
    with urllib.request.urlopen(BASE+path,timeout=7) as r:
        return ET.fromstring(r.read())

def key(name):
    endpoint="/keypress/"+urllib.parse.quote(name,safe="")
    with urllib.request.urlopen(urllib.request.Request(BASE+endpoint,method="POST",data=b""),timeout=5) as r:
        assert r.status==200
    time.sleep(.25)

def ui():
    r=get("/query/app-ui")
    if r.findtext("status") != "OK":
        return {"category":"", "list_count":0, "tabs":{}, "search_open":False, "poster_loaded":False}
    listnode=next(r.iter("LabelList"),None)
    section=next((n for n in r.iter("Label") if n.get("name")=="section"),None)
    tabs={n.get("name"):n.get("color") for n in r.iter("Label") if n.get("name","").startswith("tab")}
    dialog=next(r.iter("KeyboardDialog"),None)
    poster=next((n for n in r.iter("Poster") if n.get("name")=="heroPoster"),None)
    return {
        "category":section.get("text") if section is not None else "",
        "list_count":int(listnode.get("count")) if listnode is not None else 0,
        "tabs":tabs,"search_open":dialog is not None,
        "poster_loaded":poster is not None and poster.get("loadStatus")=="3"
    }

def wait_for(predicate,desc,timeout=18):
    deadline=time.monotonic()+timeout
    while time.monotonic()<deadline:
        state=ui()
        if predicate(state):
            print("PASS",desc,state["category"],state["list_count"])
            return state
        time.sleep(.45)
    raise AssertionError(f"{desc}: {state}")

def main():
    apps=get("/query/apps")
    dev=next((x for x in apps.iter("app") if x.get("id")=="dev"),None)
    assert dev is not None and dev.get("version")=="1.0.8"
    key("Home")
    time.sleep(.7)
    with urllib.request.urlopen(urllib.request.Request(BASE+"/launch/dev",method="POST",data=b""),timeout=5) as r:
        assert r.status in (200,201,202,204)
    wait_for(lambda x:"电影" in x["category"] and x["list_count"]>=10,"startup movie list")
    initial=ui()
    assert initial["tabs"]=={
        "tabSearch":"#8eabbbff","tabMovies":"#ffffffff","tabTV":"#8eabbbff"
    }
    key("Right")
    wait_for(lambda x:"电视剧" in x["category"] and x["list_count"]>=8,"right switches to TV")
    key("Down")
    key("Left")
    wait_for(lambda x:"电影" in x["category"] and x["list_count"]>=8,"left switches back after moving in list")
    key("Left")
    wait_for(lambda x:x["search_open"],"search tab opens keyboard")
    for ch in "shaqiu":key("Lit_"+ch)
    key("Enter")
    wait_for(lambda x:"搜索结果" in x["category"] and x["list_count"]>=20,"pinyin search",timeout=30)
    key("Right")
    wait_for(lambda x:"电影" in x["category"],"right exits search to movies")
    key("Right")
    wait_for(lambda x:"电视剧" in x["category"],"right switches back to tv")
    key("Select")
    wait_for(lambda x:"选集" in x["category"] and x["list_count"]>=1,"episode list",timeout=30)
    key("Back")
    wait_for(lambda x:"电视剧" in x["category"],"back returns to tv")
    print("ROKU_V108_E2E_PASS")

if __name__=="__main__":main()
