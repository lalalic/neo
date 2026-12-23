#!/usr/bin/env python3
"""Explicit, nonbinding partner inquiries in the visible Taobao merchant chat."""
import argparse
import datetime
import fcntl
import json
import os
import re
import subprocess
import tempfile
import time
from pathlib import Path
from urllib.parse import urlsplit, parse_qs

SCHEMA = "neo.commerce.partner-inquiries.v1"
ROOT = Path.home() / ".neo/data/app/ecommerce-partners"
STATES = {"candidate", "contact_attempted", "contacted", "reply_available", "declined", "quoted", "qualified", "contracted", "registered"}


def utc():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def item(url):
    p = urlsplit(url)
    q = parse_qs(p.query)
    if p.scheme != "https" or p.netloc not in ("item.taobao.com", "detail.tmall.com") or p.path != "/item.htm" or not re.fullmatch(r"[0-9]{8,20}", q.get("id", [""])[0]):
        raise ValueError("Use the exact official public Taobao/Tmall item URL")
    return q["id"][0]


def private_path(raw):
    p = Path(raw).expanduser()
    if p.parent.resolve() != ROOT.resolve() or p.suffix != ".json" or p.is_symlink():
        raise ValueError("Ledger must be a private JSON file under the commerce partner data directory")
    return p


def save(p, record):
    fd, tmp = tempfile.mkstemp(prefix=".inquiries-", dir=p.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump(record, f, ensure_ascii=False, indent=2)
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp, p)
    finally:
        if os.path.exists(tmp):
            os.unlink(tmp)


def read(p):
    if not p.exists():
        return {"schema": SCHEMA, "partners": []}
    if p.stat().st_mode & 0o077:
        raise ValueError("Ledger must not be readable by other users")
    d = json.loads(p.read_text(encoding="utf-8"))
    if d.get("schema") != SCHEMA or not isinstance(d.get("partners"), list):
        raise ValueError("Invalid private partner ledger")
    for e in d["partners"]:
        if not isinstance(e, dict) or e.get("status") not in STATES or not e.get("shop") or not e.get("message"):
            raise ValueError("Invalid partner record")
        item(e["item_url"])
    if len({e["shop"] for e in d["partners"]}) != len(d["partners"]):
        raise ValueError("Duplicate merchant records")
    return d


class Helm:
    def __init__(self, profile):
        self.profile = profile
        self.sid = None

    def call(self, *args, code=None):
        r = subprocess.run(["webhelm", "--profile", self.profile, "session", *args],
                           input=code, text=True, capture_output=True, timeout=45)
        if r.returncode:
            raise RuntimeError("WebHelm step failed; inspect actual session instead of replaying external action")
        return json.loads(r.stdout)

    def execute(self, code):
        result = self.call("exec", self.sid, code=code)
        if not result.get("ok"):
            raise RuntimeError("WebHelm session execution not confirmed")
        return json.loads(result["stdout"])

    def frame(self, frame, expression):
        return self.execute("console.log(await js_in_frame(" + json.dumps(frame) + "," + json.dumps(expression) + "));")

    def wait_for(self, fn, timeout=45, stage="merchant UI"):
        until = time.monotonic() + timeout
        while time.monotonic() < until:
            v = fn()
            if v:
                return v
            time.sleep(1)
        raise RuntimeError(stage + " not ready or changed; do not guess target")

    def open(self, url, shop):
        gid = item(url)
        self.sid = self.call("start", "--url", url)["session_id"]
        q = json.dumps(shop, ensure_ascii=False)
        # Customer service is a visible product-page control, not a private API.
        visible = """(()=>{const a=[...document.querySelectorAll('a')];return a.some(e=>e.innerText.includes(%s))&&a.filter(e=>e.innerText.trim()==='客服').length===1})()""" % q
        self.wait_for(lambda: self.execute("console.log(await js(" + json.dumps(visible) + "));"),stage="product merchant link")
        selector = """(()=>{const a=[...document.querySelectorAll('a')].filter(e=>e.innerText.trim()==='客服');return a.length===1&&a[0].classList.contains('button--vyee3AWi')})()"""
        if not self.execute("console.log(await js(" + json.dumps(selector) + "));"):
            raise RuntimeError("Merchant contact control changed")
        # The real Tab-group browser may not be foregrounded. A visible,
        # verified anchor's DOM click opens the normal marketplace chat.
        opener = """(()=>{const a=document.querySelector('a.button--vyee3AWi');if(a?.innerText.trim()!=='客服')return false;a.click();return true})()"""
        if not self.execute("console.log(await js(" + json.dumps(opener) + "));"):
            raise RuntimeError("Chat opener changed")
        def chat():
            tabs = self.execute("console.log(await list_tabs());")
            found = [t for t in tabs if "/app/im/chat/index.html" in t["url"] and
                     urlsplit(t["url"]).netloc == "market.m.taobao.com" and
                     parse_qs(urlsplit(t["url"]).query).get("gid") == [gid]]
            return found[0]["targetId"] if len(found) == 1 else None
        tid = self.wait_for(chat, stage="exact merchant popup")
        self.call("exec", self.sid, code="await switch_tab(" + json.dumps(tid) + ");")
        def core():
            frames = self.execute("console.log(await list_frames());")
            found = [f for f in frames if urlsplit(f["url"]).netloc == "market.m.taobao.com"
                     and "/app/im/chat-core/" in urlsplit(f["url"]).path]
            return found[0]["id"] if len(found) == 1 else None
        frame = self.wait_for(core, stage="merchant chat frame")
        self.wait_for(lambda: self.frame(frame, "document.querySelector('.conversation-header .name')?.innerText.trim()===" + q), stage="exact merchant header")
        return frame

    def close(self):
        if self.sid:
            try:
                self.call("stop", self.sid)
            finally:
                self.sid = None


def inspect(h, frame, record):
    message = json.dumps(record["message"], ensure_ascii=False)
    shop = json.dumps(record["shop"], ensure_ascii=False)
    expression = """(()=>{const h=document.querySelector('.conversation-header .name'),c=h?.closest('.ww_container'),e=c?.querySelector('pre.edit[contenteditable=true]');if(h?.innerText.trim()!==%s||!c||!e)return {verified:false};const t=c.innerText,m=%s;const i=t.lastIndexOf(m);const tail=i<0?'':t.slice(i+m.length).split('请输入消息')[0].slice(0,4000);return {verified:true,messageVisible:i>=0,editorEmpty:!e.innerText.trim(),failure:/发送失败|发送中|重试/.test(tail),responseTail:tail}})()""" % (shop, message)
    return h.frame(frame, expression)


def send(h, frame, record, before_click, after_click):
    MSG = json.dumps(record["message"], ensure_ascii=False)
    SHOP = json.dumps(record["shop"], ensure_ascii=False)
    st = inspect(h, frame, record)
    if not st.get("verified") or st.get("messageVisible") or not st.get("editorEmpty"):
        raise RuntimeError("Existing message, draft or wrong merchant; do not resend")
    prepare = """(()=>{const h=document.querySelector('.conversation-header .name'),c=h?.closest('.ww_container'),e=c?.querySelector('pre.edit[contenteditable=true]');if(h?.innerText.trim()!==%s||!e||e.innerText.trim()||c.innerText.includes(%s))return {prepared:false};e.focus();document.execCommand('insertText',false,%s);return {prepared:e.innerText.trim()===%s}})()""" % (SHOP, MSG, MSG, MSG)
    if not h.frame(frame, prepare).get("prepared"):
        raise RuntimeError("Draft not verified")
    # Durable uncertainty fence BEFORE external action. Never treat an exception
    # after click as permission to retry it.
    before_click()
    click = """(()=>{const h=document.querySelector('.conversation-header .name'),c=h?.closest('.ww_container'),e=c?.querySelector('pre.edit[contenteditable=true]'),b=[...(c?.querySelectorAll('button')||[])].filter(x=>x.innerText.trim()==='发送');if(h?.innerText.trim()!==%s||!e||e.innerText.trim()!==%s||b.length!==1||b[0].disabled)return {clicked:false};b[0].click();return {clicked:true}})()""" % (SHOP, MSG)
    if not h.frame(frame, click).get("clicked"):
        raise RuntimeError("Send not confirmed; reconcile in merchant chat")
    def delivered():
        s = inspect(h, frame, record)
        return s if s.get("verified") and s.get("editorEmpty") and s.get("messageVisible") and not s.get("failure") else None
    evidence = h.wait_for(delivered)
    after_click(evidence)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=["inspect", "inquire"])
    p.add_argument("--profile", required=True)
    p.add_argument("--ledger", required=True)
    p.add_argument("--shop")
    p.add_argument("--item-url")
    p.add_argument("--message-file")
    p.add_argument("--allow-contact", action="store_true")
    p.add_argument("--approval-reference")
    a = p.parse_args()
    ledger = private_path(a.ledger)
    ROOT.mkdir(mode=0o700, parents=True, exist_ok=True)
    if ROOT.stat().st_mode & 0o077:
        p.error("Private partner directory permissions must be 0700")
    lock = os.open(str(ledger)+".lock", os.O_CREAT|os.O_RDWR|os.O_NOFOLLOW, 0o600)
    with os.fdopen(lock, "r+") as f:
        fcntl.flock(f, fcntl.LOCK_EX)
        d = read(ledger)
        if a.action == "inquire":
            if not (a.allow_contact and a.approval_reference and a.shop and a.item_url and a.message_file):
                p.error("Inquiry requires specific contact approval, reference, exact shop/item and private message file")
            item(a.item_url)
            if any(x["shop"] == a.shop for x in d["partners"]):
                p.error("Merchant already exists; inspect and reconcile instead of sending again")
            msg = Path(a.message_file).read_text(encoding="utf-8").strip()
            if not 1 <= len(msg) <= 500:
                p.error("A nonbinding inquiry must be 1–500 characters")
            row = {"shop":a.shop,"item_url":a.item_url,"message":msg,"status":"candidate",
                   "channel":"taobao-wangwang","owner_authorization":a.approval_reference}
            d["partners"].append(row)
            save(ledger,d)
            h=Helm(a.profile)
            try:
                frame=h.open(row["item_url"],row["shop"])
                def before():
                    row.update(status="contact_attempted",attempted_at=utc());save(ledger,d)
                def after(s):
                    row.update(status="contacted",verified_at=utc(),verification="Exact merchant message visible; editor empty; no visible failure",response_tail=s["responseTail"]);save(ledger,d)
                send(h,frame,row,before,after)
            finally:
                h.close()
            print(json.dumps({"shop":row["shop"],"status":row["status"]},ensure_ascii=False))
            return
        if a.allow_contact or a.approval_reference or a.message_file or a.item_url:
            p.error("Inspect is read-only in merchant UI")
        rows=[e for e in d["partners"] if e["status"] in ("contact_attempted","contacted","reply_available","quoted") and (not a.shop or e["shop"]==a.shop)]
        output=[]
        for row in rows:
            h=Helm(a.profile)
            try:
                s=inspect(h,h.open(row["item_url"],row["shop"]),row)
                row.update(checked_at=utc())
                if s.get("verified") and s.get("messageVisible") and s.get("editorEmpty") and not s.get("failure"):
                    if row["status"]=="contact_attempted": row["status"]="contacted"
                    row["response_tail"]=s["responseTail"]
                    # Merchant response is raw evidence only; an agent must
                    # separately evaluate refusal, quote and official eligibility.
                    output.append({"shop":row["shop"],"status":row["status"],"tail":s["responseTail"]})
                else:
                    output.append({"shop":row["shop"],"status":"unverified"})
                save(ledger,d)
            except (RuntimeError, ValueError, subprocess.TimeoutExpired) as e:
                output.append({"shop":row["shop"],"status":"blocked","reason":str(e) if isinstance(e,RuntimeError) else type(e).__name__})
            finally:
                h.close()
        print(json.dumps(output,ensure_ascii=False))


if __name__ == "__main__":
    main()
