#!/usr/bin/env python3
"""Live smoke test for the Neo Master iyf.tv search and resolver API.

Tests only metadata and authorized HLS discovery. Does not assert TV decoding.
Signed URLs are never printed.
"""
import json
import time
import urllib.parse
import urllib.request

API = "http://10.0.0.111:8788"

def get(path):
    with urllib.request.urlopen(API + path, timeout=60) as response:
        assert response.status == 200, response.status
        return json.load(response)

def main():
    assert get("/health")["ok"]
    home=get("/home?refresh=1")["items"]
    assert len(home)>=30
    assert any(x["category"] == "电影" for x in home)
    assert any(x["category"] == "电视剧" for x in home)
    assert all(x["kind"] == "show" and x["show"] for x in home)
    assert any(x.get("poster", "").startswith("https://static.iyf.tv/") for x in home)
    series=next(x for x in home if x["category"]=="电视剧")
    eps=get("/episodes?"+urllib.parse.urlencode({"show":series["show"],"last":series["lastKey"]}))["items"]
    assert eps and all(x["kind"]=="episode" and x["show"]==series["show"] for x in eps)
    results = get("/search?q=" + urllib.parse.quote("沙丘"))["items"]
    romanized = get("/search?q=shaqiu")["items"]
    separated = get("/search?q=sha%20qiu")["items"]
    assert [x["title"] for x in romanized] == [x["title"] for x in results]
    assert [x["title"] for x in separated] == [x["title"] for x in results]
    episode = next(x for x in results if x["title"] == "沙丘：预言 - 01")
    assert episode["show"] and episode["id"]
    path = "/play?" + urllib.parse.urlencode({"show": episode["show"], "id": episode["id"]})
    started = time.monotonic()
    first = get(path)["items"][0]
    resolution_time = time.monotonic() - started
    assert urllib.parse.urlparse(first["url"]).path.endswith(".m3u8")
    assert "Referer" in first["headers"] and "User-Agent" in first["headers"]
    started = time.monotonic()
    second = get(path)["items"][0]
    cache_time = time.monotonic() - started
    assert first["url"] == second["url"]
    assert cache_time < 0.6
    try:
        get("/play?show=bad%2Fshow&id=bad%2Fid")
        raise AssertionError("Expected 400 for invalid IDs")
    except urllib.error.HTTPError as e:
        assert e.code == 400
    print(f"PASS home={len(home)} episodes={len(eps)} search={len(results)} pinyin=pass resolution={resolution_time:.2f}s cache={cache_time:.3f}s invalid_id=400")

if __name__ == "__main__":
    main()
