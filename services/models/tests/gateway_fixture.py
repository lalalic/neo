"""Native HTTP/NATS/WebHelm CLI fixture. No browser or paid provider calls."""
import contextlib
import hashlib
import base64
import re
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request
import urllib.error

TOKEN = "fixture-token-not-a-real-secret-0123456"
CODEX = "11111111-1111-4111-8111-111111111111"

def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]

def wait_port(port):
    end = time.monotonic() + 15
    while time.monotonic() < end:
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=.3):
                return
        except OSError:
            time.sleep(.05)
    raise RuntimeError("listener not ready")

def publish(port, prefix, ident, kind, data):
    value = json.dumps({"type":kind,"source":{"id":"reply/models/"+ident},"data":data}).encode()
    subject = prefix + ".reply.models." + ident
    with socket.create_connection(("127.0.0.1",port),timeout=3) as sock:
        stream=sock.makefile("rb")
        assert stream.readline().startswith(b"INFO ")
        sock.sendall(b'CONNECT {"verbose":false}\r\n'+f"PUB {subject} {len(value)}\r\n".encode()+value+b"\r\nPING\r\n")
        while stream.readline().strip()!=b"PONG":
            pass

def request(port, path, body=None, auth=True, headers=None):
    hdr={"Content-Type":"application/json",**(headers or {})}
    if auth: hdr["Authorization"]="Bearer "+TOKEN
    req=urllib.request.Request(f"http://127.0.0.1:{port}{path}",headers=hdr,
        data=None if body is None else json.dumps(body).encode())
    try: return urllib.request.urlopen(req,timeout=10)
    except urllib.error.HTTPError as e:return e

def write_codex_fixture(root):
    # Native Orchestrator uses its own Codex app-server, never the WebHelm
    # response event bus. Exercise the actual JSON-RPC transport with a fixture.
    codex_actions=root/"codex-actions.jsonl"
    codex=root/"codex";codex.write_text(r"""#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
THREAD="22222222-2222-4222-8222-222222222222"
TURN="33333333-3333-4333-8333-333333333333"
DEFAULT_MODEL=os.environ.get("FIXTURE_DEFAULT_MODEL","fixture-default-model")
MODEL=DEFAULT_MODEL or "fixture-catalog-default"
assert not any(arg.startswith('model=') for arg in sys.argv)
assert 'model_reasoning_effort="none"' in sys.argv
def send(value):
 print(json.dumps(value),flush=True)
for line in sys.stdin:
 msg=json.loads(line)
 method=msg.get("method")
 if method=="initialized": continue
 params=msg.get("params",{})
 if method=="initialize": result={}
 elif method=="config/read": result={"config":{"model":DEFAULT_MODEL or None}}
 elif method=="model/list":
  assert not DEFAULT_MODEL
  result={"data":[{"model":"fixture-not-default","isDefault":False},{"model":MODEL,"isDefault":True}]}
 elif method in ("thread/start","thread/resume"):
  assert params["model"]==MODEL and params["config"]["model_reasoning_effort"]=="none"
  if method=="thread/resume": assert params["threadId"]==THREAD
  result={"thread":{"id":THREAD},"model":MODEL,"reasoningEffort":"none"}
 elif method=="turn/start":
  assert params["threadId"]==THREAD and params["effort"]=="none"
  assert params["model"]==MODEL
  assert params["outputSchema"]["properties"]["control"]=={"type":"null"}
  assert params["sandboxPolicy"]["type"]=="workspaceWrite" and params["sandboxPolicy"]["networkAccess"]
  with open(os.environ["FIXTURE_CODEX_ACTIONS"],"a") as f:f.write(json.dumps(params)+"\n")
  result={"turn":{"id":TURN}}
 else: raise RuntimeError(method)
 send({"jsonrpc":"2.0","id":msg["id"],"result":result})
 if method=="turn/start":
  reply={"schema":"neo.orchestrator.reply.v1","message":{"text":"mobile report","level":"info","needs":"none","jobId":None},"control":None}
  send({"jsonrpc":"2.0","method":"item/completed","params":{"turnId":TURN,"item":{"type":"agentMessage","text":json.dumps(reply)}}})
  send({"jsonrpc":"2.0","method":"turn/completed","params":{"turn":{"id":TURN,"status":"completed"}}})
""");codex.chmod(0o700)
    return codex,codex_actions

def main(binary):
    with tempfile.TemporaryDirectory(prefix="neo-models-rust-") as tmp:
        root=Path(tmp);home=root/"home";home.mkdir();(home/"Workspace").mkdir()
        state=root/"state";token=root/"token";token.write_text(TOKEN);token.chmod(0o600)
        actions=root/"actions.jsonl"
        fixture=root/"webhelm";fixture.write_text("""#!/usr/bin/env python3
import json,os,sys
from pathlib import Path
args=sys.argv[1:]
if args[:2]==["session","start"]:
 print(json.dumps({"session_id":"0123456789abcdef","workspace":"WebHelm"}))
elif args[:2] in [["session","stop"],["session","heartbeat"]]:
 print('{"ok":true}')
elif args[:2]==["session","exec"]:
 script=Path(args[args.index("--code-file")+1]).read_text()
 assert script=="return (await page_info()).url;",script
 print(json.dumps({"ok":True,"value":"https://chatgpt.com/c/fixture_thread_123"}))
elif args[:3]==["platform","run","chatgpt"]:
 config=json.loads(Path(args[args.index("--config")+1]).read_text())
 with open(os.environ["FIXTURE_ACTIONS"],"a") as f:f.write(json.dumps({"action":args[3],"config":config})+"\\n")
 if args[3]=="new-turn" and "fail before Send" in config["message"]:
  print(json.dumps({"ok":False,"error":"ChatGPT prompt.md upload was not observed ready"}))
  sys.exit(1)
 if args[3]=="get_thread_state":
  print(json.dumps({"state":"running","evidence":"fixture"}))
  sys.exit(0)
 if args[3]=="stop_conversation":
  wrong=Path(os.environ["FIXTURE_ACTIONS"]).with_suffix(".wrong-stop").exists()
  print(json.dumps({"status":"stopped","thread_id":"wrong_thread" if wrong else config["thread_id"]}))
  sys.exit(0)
 if args[3]=="new-thread":
  assert config["recover_thread_receipt"] is True
  print(json.dumps({"status":"submitted","thread_id":None,"thread_url":None,"verified_by":"send-clicked","receipt_pending":True}))
 else:
  print(json.dumps({"status":"submitted","thread_id":"fixture_thread_123","thread_url":"https://chatgpt.com/c/fixture_thread_123","verified_by":"fixture"}))
else: sys.exit(2)
""");fixture.chmod(0o700)
        codex,codex_actions=write_codex_fixture(root)
        nats_port=free_port();port=free_port();prefix="test.models.native.job"
        with contextlib.ExitStack() as stack:
            log=stack.enter_context(open(root/"nats.log","w"))
            broker=subprocess.Popen(["nats-server","-a","127.0.0.1","-p",str(nats_port)],stdout=log,stderr=log)
            def stop(p):
                if p.poll() is None:
                    p.terminate()
                    try:p.wait(timeout=4)
                    except subprocess.TimeoutExpired:p.kill();p.wait()
            stack.callback(stop,broker);wait_port(nats_port)
            env={**os.environ,"HOME":str(home),"NEO_MODELS_STATE_DIR":str(state),
                "NEO_MODELS_TOKEN_FILE":str(token),"NEO_MODEL_GATEWAY_PORT":str(port),
                "NEO_MODELS_WEBHELM_COMMAND":str(fixture),"FIXTURE_ACTIONS":str(actions),
                "NEO_ORCHESTRATOR_CODEX_BIN":str(codex),"FIXTURE_CODEX_ACTIONS":str(codex_actions),
                "EVENTS_BUS_NATS_URL":f"nats://127.0.0.1:{nats_port}","EVENTS_BUS_SUBJECT_PREFIX":prefix,
                "EVENTS_BUS_CONFIG":str(root/"absent.json"),"NEO_MODEL_REPLY_EVENTS":"1",
                "NEO_MODEL_HOLD_CHATGPT_SESSION":"1","NEO_MODEL_WEBHELM_PLATFORM":"chatgpt"}
            env.pop("NEO_MODELS_LEGACY_ORIGIN",None)
            slog=stack.enter_context(open(root/"models.log","w"))
            server=subprocess.Popen([binary],env=env,stdout=slog,stderr=slog)
            stack.callback(stop,server);wait_port(port)
            assert request(port,"/v1/models",auth=False).status==401
            assert json.load(request(port,"/v1/models"))["data"][0]["id"]=="neo"
            catalog=json.load(request(port,"/v1/models?client_version=0.165.0"))["models"][0]
            assert catalog["slug"]=="neo"
            assert catalog["default_reasoning_level"]=="high"
            print("PASS authenticated OpenAI/Codex catalogs",flush=True)
            body={"model":"neo","stream":False,"reasoning":{"effort":"high"},"input":[{"role":"system","content":"DO NOT FORWARD"},{"role":"user","id":"fixture_item_one","content":"first turn"}]}
            role="You are director. Your responsibility: 选择故事。"
            headers={"thread-id":CODEX,"x-neo-mvp-run":"a"*32,"x-neo-enforcement-context":role.encode().hex()}
            for invalid in ("xx","0","ff","00","3c746f702d696e737472756374696f6e733e"):
                bad=request(port,"/v1/responses",body,headers={**headers,"x-neo-enforcement-context":invalid})
                assert bad.status==400
            assert request(port,"/v1/responses",{**body,"enforcement_context":"conflict"},headers=headers).status==400
            with request(port,"/v1/responses",body,headers=headers) as r:
                assert r.status==202,r.read()
                ident=json.load(r)["id"]
            def wait_action(count):
                for _ in range(150):
                    if actions.exists():
                        rows=[json.loads(x) for x in actions.read_text().splitlines()]
                        if len(rows)>=count:return rows
                    time.sleep(.02)
                raise RuntimeError("WebHelm fixture action not called")
            rows=wait_action(1);assert rows[0]["action"]=="new-thread"
            assert rows[0]["config"]["message"]=="[USER]\nfirst turn\n[/USER]"
            assert ident in rows[0]["config"]["enforcement_context"]
            assert rows[0]["config"]["enforcement_context"].count("5 MINUTES")==2
            assert role in rows[0]["config"]["enforcement_context"]
            assert role not in rows[0]["config"]["message"]
            assert rows[0]["config"]["thinking_level"]=="high"
            publish(nats_port,"test.models.native",ident,"reply.text",{"seq":1,"text":"first report"})
            publish(nats_port,"test.models.native",ident,"reply.completed",{})
            for _ in range(100):
                result=json.load(request(port,"/v1/responses/"+ident))
                if result["status"]=="completed":break
                time.sleep(.03)
            assert result["output"][0]["content"][0]["text"]=="first report",result
            print("PASS real native NATS reply completion and URL-only pending Thread receipt recovery",flush=True)
            # A replay must not dispatch another browser action.
            replay=request(port,"/v1/responses",body,headers=headers)
            assert replay.status==200 and json.load(replay)["id"]==ident
            assert len(wait_action(1))==1
            # Stream second turn. SSE opening is delivered before terminal.
            body={"model":"neo","stream":True,"reasoning":{"effort":"medium"},"input":[{"role":"user","id":"fixture_item_two","content":"second turn"}]}
            with request(port,"/v1/responses",body,headers=headers) as stream:
                assert stream.status==200
                assert stream.readline().strip()==b"event: response.created"
                created=json.loads(stream.readline().decode()[6:]);second=created["response"]["id"]
                rows=wait_action(2);assert rows[1]["action"]=="new-turn"
                assert rows[1]["config"]["thread_id"]=="fixture_thread_123"
                assert rows[1]["config"]["thinking_level"]=="medium"
                assert role in rows[1]["config"]["enforcement_context"]
                assert rows[1]["config"]["enforcement_context"].count("5 MINUTES")==2
                assert rows[1]["config"]["message"]=="[USER]\nsecond turn\n[/USER]"
                publish(nats_port,"test.models.native",second,"reply.text",{"seq":1,"text":"one"})
                def next_delta():
                    while True:
                        line=stream.readline()
                        if not line:raise AssertionError("premature SSE EOF")
                        if line.startswith(b"data: "):
                            value=json.loads(line[6:])
                            if value["type"]=="response.output_text.delta":return value["delta"]
                assert next_delta()=="one"
                publish(nats_port,"test.models.native",second,"reply.text",{"seq":2,"text":"two"})
                assert next_delta()=="\ntwo"
                publish(nats_port,"test.models.native",second,"reply.completed",{})
                rest=stream.read().decode();assert "event: response.completed" in rest,rest
            print("PASS real HTTP streaming, two separate deltas and explicit terminal",flush=True)
            sessions=[json.loads(x.read_text()) for x in (state/"sessions").glob("*.json")]
            assert len(sessions)==1 and sessions[0]["codexThreadId"]==CODEX and sessions[0]["threadId"]=="fixture_thread_123"
            assert len(wait_action(2))==2
            bad=request(port,"/v1/responses",{"model":"neo","input":"wrong owner","previous_response_id":ident},headers={"thread-id":"22222222-2222-4222-8222-222222222222"})
            assert bad.status==400
            print("PASS exact persisted Thread identity and cross-owner rejection",flush=True)
            evpath="/internal/models/mvp-evidence"
            assert request(port,evpath,auth=False,headers=headers).status==401
            assert request(port,evpath).status==400
            assert json.load(request(port,evpath,headers={"x-neo-mvp-run":"b"*32}))["data"]==[]
            evidence=json.load(request(port,evpath,headers=headers))["data"]
            assert {r["id"] for r in evidence}=={ident,second}
            assert not (state/"responses").exists()

            # A proven pre-Send failure must terminate only its own response.
            def turn(item, text):
                return {"model":"neo","stream":False,"input":[{"role":"user","id":item,"content":text}]}
            def await_status(ident, status):
                for _ in range(150):
                    value=json.load(request(port,"/v1/responses/"+ident))
                    if value["status"]==status:return value
                    time.sleep(.03)
                raise AssertionError(value)
            failed_body=turn("fixture_item_failed","fail before Send")
            failed=json.load(request(port,"/v1/responses",failed_body,headers=headers))["id"]
            error=await_status(failed,"failed")
            assert "upload was not observed ready" in error["error"]["message"],error
            assert json.load(request(port,"/v1/responses",failed_body,headers=headers))["id"]==failed
            assert len(wait_action(3))==3
            # Two distinct turns are accepted even if another turn is in flight;
            # WebHelm (synthetic here) owns browser-side concurrency.
            third_body=turn("fixture_item_three","third turn")
            third=json.load(request(port,"/v1/responses",third_body,headers=headers))["id"]
            fourth_body=turn("fixture_item_four","fourth turn")
            fourth=json.load(request(port,"/v1/responses",fourth_body,headers=headers))["id"]
            assert len({failed,third,fourth})==3
            rows=wait_action(5)
            assert all(row["action"]=="new-turn" and row["config"]["thread_id"]=="fixture_thread_123" for row in rows[2:5])
            assert json.load(request(port,"/v1/responses",third_body,headers=headers))["id"]==third
            assert len(wait_action(5))==5
            publish(nats_port,"test.models.native",third,"reply.failed",{"error":"fixture turn failed"})
            publish(nats_port,"test.models.native",fourth,"reply.text",{"seq":1,"text":"independent turn succeeds"})
            publish(nats_port,"test.models.native",fourth,"reply.completed",{})
            await_status(third,"failed")
            await_status(fourth,"completed")
            assert json.load(request(port,"/v1/responses",{**body,"stream":False},headers=headers))["id"]==second
            print("PASS pre-Send failure, exact-item deduplication, independent turns and isolated reply failure",flush=True)
            detached_body=turn("fixture_item_detached","detached stream")
            with request(port,"/v1/responses",{**detached_body,"stream":True},headers=headers) as detached:
                assert detached.readline().strip()==b"event: response.created"
                detached_id=json.loads(detached.readline().decode()[6:])["response"]["id"]
            assert len(wait_action(6))==6
            assert json.load(request(port,"/v1/responses/"+detached_id))["status"]=="in_progress"
            assert json.load(request(port,"/v1/responses",detached_body,headers=headers))["id"]==detached_id
            publish(nats_port,"test.models.native",detached_id,"reply.text",{"seq":1,"text":"late actual progress"})
            publish(nats_port,"test.models.native",detached_id,"reply.completed",{})
            await_status(detached_id,"completed")
            assert len(wait_action(6))==6
            print("PASS disconnected SSE preserves exact response and accepts late explicit reply without resubmitting",flush=True)
            orphan=json.load(request(port,"/v1/responses",turn("fixture_item_orphan","interrupted turn"),headers=headers))["id"]
            assert len(wait_action(7))==7
            stop(server)
            server=subprocess.Popen([binary],env=env,stdout=slog,stderr=slog);stack.callback(stop,server);wait_port(port)
            assert request(port,"/v1/responses/"+second).status==404
            assert request(port,"/v1/responses/"+orphan).status==404
            assert not (state/"responses").exists()
            # A prior response ID is not required to exist after process restart.
            after=json.load(request(port,"/v1/responses",{**turn("fixture_item_after","after restart"),"previous_response_id":orphan},headers=headers))["id"]
            rows=wait_action(8)
            assert rows[7]["action"]=="new-turn" and rows[7]["config"]["thread_id"]=="fixture_thread_123"
            publish(nats_port,"test.models.native",after,"reply.text",{"seq":1,"text":"resume passed"})
            publish(nats_port,"test.models.native",after,"reply.completed",{})
            await_status(after,"completed")
            mappings=[json.loads(x.read_text()) for x in (state/"sessions").glob("*.json")]
            assert mappings==sessions and "status" not in mappings[0],mappings
            print("PASS response memory cleared; same thread reusable with expired previous_response_id",flush=True)
            # Bootstrap only the synthetic project/head, never the production one.
            stop(server)
            (state/"orchestrator"/"bootstrap-head.json").write_text(json.dumps({"projectId":"g-p-fixtureproject","threadId":"fixture_thread_123"}))
            server=subprocess.Popen([binary],env=env,stdout=slog,stderr=slog);stack.callback(stop,server);wait_port(port)
            health=json.load(request(port,"/orchestrator-chat/health"))
            assert health["ready"],health
            rid="fixture_mobile_request"
            attachment="fixture_attachment"
            data=b"native attachment fixture"
            chunk={"requestId":rid,"attachmentId":attachment,"name":"fixture.txt","sha256":hashlib.sha256(data).hexdigest(),"size":len(data),"chunkCount":1,"chunkIndex":0,"contentBase64":base64.b64encode(data).decode()}
            assert json.load(request(port,"/orchestrator-chat/attachments",chunk))["complete"]
            assert json.load(request(port,"/orchestrator-chat/attachments",chunk))["complete"]
            msg={"requestId":rid,"text":"mobile turn","attachments":[{"id":attachment,"name":"fixture.txt"}]}
            assert request(port,"/orchestrator-chat/messages",msg).status==400
            hdr={"Idempotency-Key":rid}
            assert request(port,"/orchestrator-chat/messages",msg,headers=hdr).status==202
            assert request(port,"/orchestrator-chat/messages",msg,headers=hdr).status==202
            assert request(port,"/orchestrator-chat/messages",{**msg,"text":"different"},headers=hdr).status==409
            assert request(port,"/orchestrator-chat/attachments",chunk).status==400
            # The mobile turn reaches the local Codex fixture with its staged
            # attachment and does not submit a WebHelm action or publish reply.*.
            for _ in range(100):
                if codex_actions.exists() and codex_actions.stat().st_size:break
                time.sleep(.05)
            params=json.loads(codex_actions.read_text().splitlines()[0])
            assert "mobile turn" in params["input"][0]["text"]
            attached=Path(params["input"][1]["path"])
            assert attached.read_bytes()==data
            assert len(wait_action(8))==8
            for _ in range(100):
                pending=json.load(request(port,"/orchestrator-chat/pending?requestId="+rid))
                item=pending["pending"][0]
                if item["status"]=="completed":break
                time.sleep(.05)
            assert item["status"]=="completed" and item["message"]["text"]=="mobile report",item
            assert pending["accepted"] and len(wait_action(8))==8
            print("PASS native Orchestrator queue, idempotency, verified attachments and isolated Codex transport",flush=True)
            with request(port,"/orchestrator-chat/events?cursor=0") as stream:
                names=[]
                while "event: message.completed" not in names:
                    line=stream.readline().decode().strip()
                    assert line or stream.status==200
                    if line.startswith("event: "):names.append(line)
                assert names==["event: message.accepted","event: message.processing","event: message.completed"],names
            assert request(port,"/orchestrator-chat/events?cursor=999999").status==400
            assert request(port,"/orchestrator-chat/ack",{"deliveryId":item["deliveryId"]}).status==200
            pending=json.load(request(port,"/orchestrator-chat/pending?requestId="+rid))
            assert pending["accepted"] and not pending["pending"],pending
            assert not attached.exists()
            assert request(port,"/v1/responses",{"model":"neo","input":"forged"},headers={"thread-id":CODEX,"x-neo-orchestrator-grant":"forged"}).status==403
            print("PASS native Orchestrator cursor replay, ACK privacy cleanup and forged grant rejection",flush=True)
            # A managed Resume is explicitly fenced by its exact Codex owner
            # and invocation nonce; ordinary new-turn requests stay unchanged.
            nonce="33333333-3333-4333-8333-333333333333"
            resumed_headers={**headers,"x-neo-resume-token":CODEX+":"+nonce}
            assert request(port,"/v1/responses",turn("wrong_resume","wrong owner"),
                headers={**resumed_headers,"thread-id":"44444444-4444-4444-8444-444444444444"}).status==400
            resumed_body=turn("resume_fixture_one","resume this execution")
            resumed=json.load(request(port,"/v1/responses",resumed_body,headers=resumed_headers))["id"]
            rows=wait_action(11)
            assert [r["action"] for r in rows[8:11]]==["get_thread_state","stop_conversation","new-turn"],rows[8:11]
            assert all(r["config"]["thread_id"]=="fixture_thread_123" for r in rows[8:11])
            assert "resume this execution" in rows[10]["config"]["message"]
            publish(nats_port,"test.models.native",resumed,"reply.text",{"seq":1,"text":"resume takeover verified"})
            publish(nats_port,"test.models.native",resumed,"reply.completed",{})
            await_status(resumed,"completed")
            assert json.load(request(port,"/v1/responses",resumed_body,headers=resumed_headers))["id"]==resumed
            next_id=json.load(request(port,"/v1/responses",turn("resume_fixture_two","next user turn"),headers=resumed_headers))["id"]
            assert wait_action(12)[11]["action"]=="new-turn"
            publish(nats_port,"test.models.native",next_id,"reply.text",{"seq":1,"text":"normal turn verified"})
            publish(nats_port,"test.models.native",next_id,"reply.completed",{})
            await_status(next_id,"completed")
            actions.with_suffix(".wrong-stop").touch()
            blocked_headers={**headers,"x-neo-resume-token":CODEX+":55555555-5555-4555-8555-555555555555"}
            # The event bus may complete before the prior CLI Send receipt.
            # Retry only an explicit pre-admission receipt fence, never an accepted Send.
            for _ in range(100):
                response=request(port,"/v1/responses",turn("resume_fixture_blocked","must not send"),headers=blocked_headers)
                value=json.load(response)
                if response.status==202:
                    blocked=value["id"];break
                assert response.status==400 and value["error"]["message"] in ("previous same-thread submission still awaiting receipt","same-thread recovery in progress; retry after receipt"),value
                time.sleep(.03)
            else: raise AssertionError("previous submission receipt never settled")
            failure=await_status(blocked,"failed")
            assert "stop outcome unverified" in failure["error"]["message"],failure
            assert [r["action"] for r in wait_action(14)[12:]]==["get_thread_state","stop_conversation"]
            assert request(port,"/v1/responses",turn("resume_fixture_no_repeat","must not resend"),headers=blocked_headers).status==400
            assert len(wait_action(14))==14
            print("PASS explicit Resume fence, Stop before Send, once per invocation, unverified Stop blocks delivery",flush=True)
            # The default model can change without replacing the durable thread.
            # No configured model means fall back to the Codex catalog default.
            stop(server)
            env["FIXTURE_DEFAULT_MODEL"]=""
            server=subprocess.Popen([binary],env=env,stdout=slog,stderr=slog);stack.callback(stop,server);wait_port(port)
            rid="fixture_model_resume_request"
            assert request(port,"/orchestrator-chat/messages",{"requestId":rid,"text":"resume with default model","source":"sprite"},headers={"Idempotency-Key":rid}).status==202
            for _ in range(100):
                item=json.load(request(port,"/orchestrator-chat/pending?requestId="+rid))["pending"][0]
                if item["status"]=="completed":break
                time.sleep(.05)
            assert item["status"]=="completed",item
            params=json.loads(codex_actions.read_text().splitlines()[-1])
            assert params["threadId"]=="22222222-2222-4222-8222-222222222222"
            assert params["model"]=="fixture-catalog-default" and params["effort"]=="none"
            print("PASS configured/catalog default models and instant effort on resumed Orchestrator thread",flush=True)



if __name__=="__main__":
    main(sys.argv[1])
