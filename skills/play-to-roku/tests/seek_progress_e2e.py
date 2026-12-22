#!/usr/bin/env python3
"""Native Roku test: progress bar, cumulative seeking, auto-hide, and Back.

Controls the television via ECP. Must be run only during authorized testing.
"""
import os as _guard_os
if _guard_os.environ.get("NEO_ROKU_ALLOW_DEVICE_TEST") != "1":
    raise SystemExit("Explicit device test approval required")
import re
import time
import urllib.request
import xml.etree.ElementTree as ET

HOST = "http://10.0.0.35:8060"

def press(key):
    with urllib.request.urlopen(
        urllib.request.Request(HOST + "/keypress/" + key, data=b"", method="POST"), timeout=6
    ) as r:
        assert r.status == 200, (key, r.status)
    time.sleep(.24)

def get_ui():
    with urllib.request.urlopen(HOST + "/query/app-ui", timeout=7) as r:
        root = ET.fromstring(r.read())
    if root.findtext("status") != "OK":
        return {"section": "", "video": False, "bar": False, "direction": "", "times": "", "fillWidth": 0}
    def node(name):
        return next((x for x in root.iter() if x.get("name") == name), None)
    sec, video, group, desc, times, fill = (
        node("section"), node("video"), node("seekProgress"),
        node("seekDirection"), node("seekTimes"), node("seekFill")
    )
    assert group is not None and video is not None, "Seek UI or Video missing"
    bounds = re.findall(r"[-\d.]+", fill.get("bounds", "")) if fill is not None else []
    return {
        "section": sec.get("text") if sec is not None else "",
        "video": video.get("visible") != "false",
        "bar": group.get("visible") != "false",
        "direction": desc.get("text") if desc is not None else "",
        "times": times.get("text") if times is not None else "",
        "fillWidth": float(bounds[2]) if len(bounds) >= 4 else 0
    }

def media():
    with urllib.request.urlopen(HOST + "/query/media-player", timeout=6) as r:
        root = ET.fromstring(r.read())
    e = root.find("position")
    return root.get("state"), root.get("error"), float(e.text.split()[0]) / 1000 if e is not None and e.text else None

def wait_until(predicate, title, timeout=15):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        current = predicate()
        if current:
            print("PASS", title)
            return current
        time.sleep(.3)
    raise AssertionError(title)

def main():
    with urllib.request.urlopen(HOST + "/query/apps", timeout=5) as r:
        apps = ET.fromstring(r.read())
    assert any(x.get("id") == "dev" and x.get("version") == "1.0.18" for x in apps.iter("app"))

    press("Home")
    with urllib.request.urlopen(
        urllib.request.Request(HOST + "/launch/dev", data=b"", method="POST"), timeout=6
    ) as r:
        assert r.status in (200, 204)
    wait_until(lambda: "电影" in get_ui()["section"], "movie home")
    press("Right")
    wait_until(lambda: "电视剧" in get_ui()["section"], "TV category")
    press("Select")
    wait_until(lambda: "选集" in get_ui()["section"], "episode list")
    press("Select")
    wait_until(lambda: get_ui()["video"], "native video visible")
    wait_until(lambda: media()[0] == "play" and (media()[2] or 0) > 1, "video playback", 25)

    start = media()[2]
    press("Right")
    a = get_ui()
    assert a["bar"] and "快进 30 秒" in a["direction"]
    assert " / " in a["times"] and a["fillWidth"] > 0
    print("PASS seek bar shown", a["times"], "fillWidth", a["fillWidth"])
    press("Right")
    b = get_ui()
    assert b["bar"] and b["fillWidth"] > a["fillWidth"], (a, b)
    print("PASS repeated seeks accumulate", b["times"], b["fillWidth"])

    wait_until(lambda: media()[0] == "play" and (media()[2] or 0) > start + 50, "playback reached cumulative seek", 25)
    wait_until(lambda: not get_ui()["bar"], "bar auto-hides (including HLS buffering delay)", 21)

    before = media()[2]
    press("Left")
    c = get_ui()
    assert c["bar"] and "快退 30 秒" in c["direction"]
    wait_until(lambda: media()[0] == "play" and (media()[2] or 999999) < before - 15, "rewind moves real position", 25)

    press("Back")
    final = get_ui()
    assert not final["video"] and not final["bar"]
    print("PASS Back closes video and progress")
    print("ROKU_SEEK_PROGRESS_E2E_PASS")

if __name__ == "__main__":
    import os
    if os.environ.get("NEO_ROKU_ALLOW_DEVICE_TEST") != "1":
        raise SystemExit("Explicit device test approval required")
    main()
