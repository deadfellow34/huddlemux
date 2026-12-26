#!/usr/bin/env python3
"""Test-only line-oriented peer. Never connects to a model."""
import json
import os
from pathlib import Path
import sys
import time

name = Path(sys.argv[0]).name
home = Path(os.environ["HOME"])
cwd = os.getcwd()
case = os.getenv("HUDDLEMUX_CASE", os.getenv("ORTAK_CASE", "ok"))
assert not any(key in os.environ for key in ["OPENAI_API_KEY", "ANTHROPIC_API_KEY", "GOOGLE_API_KEY", "GEMINI_API_KEY", "ANTHROPIC_AUTH_TOKEN"])
if sys.argv[1:] == ["--version"]:
    print("agy 1.5.22" if case in ("quota","agents") and name=="agy" else "test-1")
    sys.exit()
if name=="agy" and case in ("quota","agents") and sys.argv[1:]==["usage","--help"]:
    print("usage --json")
    sys.exit()
if name=="agy" and case in ("quota","agents") and sys.argv[1:]==["usage","--json"]:
    print(json.dumps(dict(groups=[dict(name="Ortak havuz",limits=[dict(remainingFraction=.64, period="Haftalık",resetsAt=int(time.time())+28800),dict(period="Kısa dönem",remainingCount=12)])])))
    sys.exit()
if "--help" in sys.argv:
    print("agy acp" if case != "old" else "legacy", file=sys.stderr)
    sys.exit()
if name == "claude":
    assert "--include-partial-messages" in sys.argv
    assert json.loads(sys.argv[sys.argv.index("--settings") + 1]) == {"showThinkingSummaries": True}
else:
    assert sys.argv[1:] == {"agy": ["acp"], "copilot": ["--acp", "--stdio"], "opencode": ["acp"], "codex": ["app-server", "--listen", "stdio://"]}[name]
sid = "opaque/../konuşma +?①"
capture = home / "capture"
def record(**row):
    with capture.open("a") as f:
        print(json.dumps(dict(peer=name, pid=os.getpid(), **row)), file=f)

def send(**payload):
    data = (json.dumps(dict(jsonrpc="2.0", **payload), ensure_ascii=False) + "\n").encode()
    i = data.find("ş".encode()) + 1
    if i:
        sys.stdout.buffer.write(data[:i])
        sys.stdout.buffer.flush()
        time.sleep(.002)
    sys.stdout.buffer.write(data[i:])
    sys.stdout.buffer.flush()

def words(turn):
    # Pictures stand before the text.
    return next(part["text"] for part in turn["input"] if part["type"] == "text")

def update(event_kind, **fields):
    send(method="session/update", params=dict(sessionId=sid, update=dict(sessionUpdate=event_kind, **fields)))

def settings(model="pro"):
    def option(key, values):
        return dict(id=key, type="select", name=key, currentValue=values[0],
                    options=[dict(value=v, name=v) for v in values])
    return [option("model", [model, "flash"] if model == "pro" else ["flash", "pro"]), option("mode", ["default", "plan"])] + ([option("thought_level", ["medium", "high"])] if model == "pro" else [])

thread_id="demo"
def event(kind, **params):
    send(method=kind, params=dict(threadId=thread_id, turnId="t", **params))

def wait_for(go):
    """Until the desktop has written this file into HOME, or 12 seconds."""
    go, deadline = home / go, time.time() + 12
    while not go.exists() and time.time() < deadline:
        time.sleep(.05)

def hold():
    """Keep a turn open while its summary is on the screen. The desktop's
    summaries case says when it has looked, however slow the machine is."""
    if case == "summaries":
        wait_for(f"summaries-go-{name}")
    else:
        time.sleep(1.7)

def busy_line():
    """HUDDLEMUX_CASE=busy-line: a long answer with tokens, a running test command,
    then a wait for the desktop's go-file and one command approval."""
    usage = dict(inputTokens=600, outputTokens=2400, totalTokens=3000)
    event("thread/tokenUsage/updated", tokenUsage=dict(last=usage, total=usage, modelContextWindow=258400))
    event("item/reasoning/summaryTextDelta", delta="Test sonuçlarını inceliyorum.")
    event("item/started", item={"id": "x", "type": "commandExecution", "command": "cargo test --locked"})
    line = "Uzun yanıt Türkçe metinle sürüyor; kaydırırken durum satırı görünür kalmalı. "
    for i in range(60):
        event("item/agentMessage/delta", delta=f"Paragraf {i + 1}. " + line * 4 + "\n\n")
    event("item/agentMessage/delta", delta="SON-PARAGRAF")
    wait_for("busy-line-go")
    send(id=999, method="item/commandExecution/requestApproval",
         params=dict(threadId=thread_id, turnId="t", itemId="x", command="cargo test --locked", cwd=cwd))
    for raw in sys.stdin:
        msg = json.loads(raw)
        if msg.get("id") == 999 and "result" in msg:
            record(decision=msg["result"]["decision"])
            break
        record(method=msg.get("method", ""), data=msg)
        if msg.get("method") and msg.get("id") is not None:
            send(id=msg["id"], result={})
    event("item/completed", item=dict(id="x", type="commandExecution", exitCode=0, durationMs=10))
    event("turn/completed", turn=dict(id="t", status="completed"))

turn = 0
prompts = {}
for line in sys.stdin:
    req = json.loads(line)
    method = req.get("method", "")
    p = req.get("params", {})
    rid = req.get("id")
    if name == "claude":
        record(method=req["type"], data=req)
        if req["type"] == "control_request":
            account = dict(apiProvider="firstParty", subscriptionType="pro")
            send(type="control_response", response=dict(subtype="success", request_id=req["request_id"], response=dict(account=account)))
        elif req["type"] == "user":
            model = "claude-sonnet-4-6"
            send(type="system", subtype="init", session_id="test-cc", model=model)
            send(type="stream_event", event=dict(type="message_start", message=dict(model=model)))
            send(type="stream_event", event=dict(type="content_block_start", index=0, content_block=dict(type="thinking")))
            for part in ["Önce arşivdeki ", "Türkçe karakterleri kontrol ediyorum."]:
                send(type="stream_event", event=dict(type="content_block_delta", index=0, delta=dict(type="thinking_delta", thinking=part)))
            send(type="stream_event", event=dict(type="content_block_stop", index=0))
            send(type="stream_event", event=dict(type="content_block_start", index=1, content_block=dict(type="redacted_thinking", data="PRIVATE")))
            if case=="agents" and (os.getenv("HUDDLEMUX_PROOF") or os.getenv("ORTAK_PROOF")) and Path("demo.rs").read_text()=="ilk\nikinci\n":
                path = Path("demo.rs").resolve()
                send(type="assistant", message=dict(content=[dict(type="tool_use",id="edit1",name="Edit",input=dict(file_path=str(path)))]))
                path.write_text("ilk\nikinci\nyeni\n")
                send(type="user", message=dict(content=[dict(type="tool_result",tool_use_id="edit1",content="PRIVATE")]),
                     tool_use_result=dict(filePath=str(path),structuredPatch=[dict(oldStart=1,oldLines=2,newStart=1,newLines=3,lines=[" ilk"," ikinci","+yeni"])]))
            if case=="agents":
                for i,title in enumerate(["Arşiv okuması", "Bağlantı yönetimi", "Terminal çizimi", "Terminal çizimi", "Kota kontrolü"]):
                    tool, task=f"spawn-{i}", f"child-{i}"
                    send(type="assistant", message=dict(content=[dict(type="tool_use", id=tool, name="Agent",input=dict(description=title,subagent_type="Explore",run_in_background=True,prompt="PRIVATE"))]))
                    send(type="system",subtype="task_started",tool_use_id=tool,task_id=task,task_type="local_agent",description=title,is_backgrounded=True)
                    send(type="system",subtype="task_progress",task_id=task,usage=dict(total_tokens=812+i,tool_uses=i,duration_ms=1200),summary="Dosya listesi okundu.")
                send(type="stream_event",parent_tool_use_id="spawn-0",event=dict(delta=dict(type="text_delta",text="PRIVATE")))
                send(type="system",subtype="task_started",task_type="local_bash",task_id="not-agent",description="PRIVATE")
                for i in range(3):
                    send(type="system",subtype="task_notification",task_id=f"child-{i}",status="completed" if i<2 else "failed")
                for i in range(23):
                    name1=["Bash","Read","Bash"][i%3]
                    send(type="assistant",message=dict(content=[dict(type="tool_use",id=f"a{i}",name=name1,input=dict(command="git status --short" if i%3==0 else "cargo test --locked --offline",file_path="src/progress.rs"))]))
                    if i<21:
                        send(type="user",message=dict(content=[dict(type="tool_result",tool_use_id=f"a{i}",content="PRIVATE")]))
                time.sleep(3.0)
                send(type="result",subtype="success",session_id="test-cc",result="İnceleme tamamlandı.",
                     modelUsage={model:dict(contextWindow=258400), "child":dict(contextWindow=1000000)},
                     usage=dict(input_tokens=468000,output_tokens=100),
                     context_window=dict(current_usage=dict(input_tokens=100000,cache_read_input_tokens=6000,
                                                           cache_creation_input_tokens=296),context_window_size=258400,used_percentage=55))
                time.sleep(.35)
                send(type="system",subtype="task_notification",task_id="child-3",status="completed")
                continue
            hold()
            send(type="assistant", message=dict(model=model, content=[
                dict(type="thinking", thinking="Önce arşivdeki Türkçe karakterleri kontrol ediyorum.", signature="PRIVATE"),
                dict(type="tool_use", id="read", name="Read", input=dict(file_path="PRIVATE"))]))
            send(type="user", message=dict(content=[dict(type="tool_result", tool_use_id="read", content="PRIVATE")]))
            send(type="tool_use_summary", summary="Arşiv okuyucusu incelendi.")
            send(type="result", subtype="success", session_id="test-cc", result="Türkçe başlık korunuyor.")
        continue
    record(method=method, data=req)
    if name == "codex":
        if rid is None:
            continue
        if case == "ssh" and method == "thread/resume":
            thread_id = p["threadId"]
        if method=="thread/start" and (p.get("sandbox")=="read-only" or case in ("cycle","stress","ssh")):
            thread_id=f"worker-{os.getpid()}"
        result = {"account/read": {"account": {"type": "chatgpt"}},
                  "thread/start": {"thread": {"id": thread_id}},
                  "thread/resume": {"thread": {"id": thread_id}},
                  "turn/start": {"turn": {"id": "t"}}}.get(method, {})
        if case.startswith("steer") or (case=="ssh" and (method in ("initialize","turn/steer") or (method=="turn/start" and words(p)=="yönlendir"))):
            if method == "initialize":
                result = dict(userAgent="huddlemux/0.200.0 (Test)", capabilities={"methods":["turn/steer"]})
            if method == "turn/start":
                send(id=rid, result=result)
                event("item/agentMessage/delta", delta="Yönlendirme bekliyorum")
                continue
            if method == "turn/steer":
                assert p["expectedTurnId"] == "t" and p["threadId"] == thread_id
                assert words(p) == "İlk bulgu"
                if case == "steer-lost":
                    sys.exit(0)
                send(id=rid, result=dict(turnId="t"))
                event("item/agentMessage/delta", delta="Tamamlandı")
                event("turn/completed",turn=dict(id="t",status="completed"))
                continue
        if method=="account/rateLimits/read" and case in ("quota","agents","ssh"):
            entry=dict(limitId="codex",planType="pro",secondary=dict(windowDurationMins=300,usedPercent=0,resetsAt=int(time.time())+1800),primary=dict(windowDurationMins=10080,usedPercent=87,resetsAt=int(time.time())+522000))
            result=dict(rateLimits=entry,rateLimitsByLimitId={"codex":entry})
        send(id=rid, result=result)
        if method == "turn/start":
            if case == "busy-line":
                busy_line()
                continue
            if case in ("failure", "partial") and "retry-ok" not in str(p.get("model")):
                event("item/reasoning/summaryTextDelta", delta="Erişim seçenekleri inceleniyor.")
                if case=="partial":
                    for i in range(12):
                        event("item/agentMessage/delta", delta=f"Parça {i+1} ")
                event("turn/completed",turn=dict(id="t",status="failed",error=dict(code="model_access_denied",message="private sk-test-secret")))
                continue
            if case == "ssh":
                event("thread/tokenUsage/updated",tokenUsage=dict(last=dict(totalTokens=106296),total=dict(totalTokens=400000),modelContextWindow=258400))
                event("account/rateLimits/updated", rateLimits=dict(limitId="codex", primary=dict(usedPercent=87,windowDurationMins=10080,resetsAt=int(time.time())+36000)))
                event("item/completed", item=dict(type="collabAgentToolCall",id="spawn",tool="spawnAgent",senderThreadId=thread_id,receiverThreadIds=["child"],agentsStates={"child":{"status":"running"}}))
                event("item/started",item=dict(type="agentMessage",id="cm",phase="commentary"))
                event("item/agentMessage/delta",itemId="cm",delta="Yalnız ilerlemede")
                event("item/completed",item=dict(type="agentMessage",id="cm",phase="commentary",text="Yalnız ilerlemede"))
            if case == "seed":
                store = home / ".codex" / "sessions"
                store.mkdir(parents=True, exist_ok=True)
                # Fixed provider times (10:40 and 10:41 on 20 Aralık 2026 at UTC+03),
                # so the desktop's history clocks and day heading are reproducible.
                records = [dict(timestamp="2026-12-20T07:39:58.000Z", type="session_meta", payload=dict(cwd=cwd, id="demo")),
                           dict(timestamp="2026-12-20T07:40:00.000Z", type="event_msg", payload=dict(type="user_message", message="Önceki mesaj")),
                           dict(timestamp="2026-12-20T07:41:12.000Z", type="event_msg", payload=dict(type="agent_message", message="Geçmiş yüklendi."))]
                (store / "demo.jsonl").write_text("".join(json.dumps(r)+"\n" for r in records))
            event("item/reasoning/summaryTextDelta", delta="Sınır koşullarını inceliyorum.")
            if case == "touched":
                # One file changes, one goes and one is new.
                Path("liste.txt").write_text("bir\niki buçuk\nüç\n")
                Path("eski/not.txt").unlink()
                Path("yeni dosya.txt").write_text("merhaba\n")
            if case == "summaries":
                event("item/reasoning/textDelta", delta="PRIVATE")
                event("item/reasoning/summaryTextDelta", delta="İlk adım arşiv başlığını kontrol etmek.", summaryIndex=1)
                hold()
                event("item/completed", item=dict(type="reasoning", summary=["Sınır koşullarını inceliyorum.", "İlk adım arşiv başlığını kontrol etmek."], content=["PRIVATE"]))
            event("item/started", item={"id": "x", "type": "commandExecution", "command": "cargo test"})
            event("item/agentMessage/delta", delta="## Değişiklik özeti\n\nİki sınır durumu var. **Türkçe metin** ve boş satırları ayrı test ettim.\n\n")
            event("item/agentMessage/delta", delta="| Kapsam | Beklenen | Sonuç |\n|---|---|---|\n| Arşiv | Başlık korunur | Geçti |\n| İzin | Tek işlem | Geçti |\n\n```rust\nlet ad = \"İstanbul\";\nassert!(!ad.is_empty());\n```\n")
            if case == "stress":
                for _ in range(1500):
                    event("item/agentMessage/delta", delta="Akış. ")
                    time.sleep(.022)
            if case=="ssh":
                prompt = words(p)
                assert Path(cwd).is_relative_to(home/"test")
                if "izin" in prompt:
                    send(id=999, method="item/commandExecution/requestApproval", params=dict(threadId=thread_id, turnId="t", itemId="x", command="cargo test", cwd=cwd))
                    reply = json.loads(next(sys.stdin))
                    assert reply["id"] == 999
                    record(decision=reply["result"]["decision"])
                time.sleep(2 if "bekle" in prompt else .55)
                store = home / ".codex" / "sessions" / (thread_id+".jsonl")
                is_new = not store.exists()
                with store.open("a") as f:
                    if is_new:
                        print(json.dumps(dict(type="session_meta",payload=dict(cwd=cwd,id=thread_id))),file=f)
                    for ty, msg in [("user_message",prompt),("agent_message","Kayıtlı yanıt")]:
                        print(json.dumps(dict(type="event_msg",payload=dict(type=ty,message=msg))),file=f)
                Path("yalnız-uzakta.txt").write_text(prompt)
            if case=="remote":
                assert p["threadId"]=="demo"
                store = home / ".codex" / "sessions" / "demo.jsonl"
                with store.open("a") as f:
                    for ty, msg in [("user_message",words(p)),("agent_message","Kayıtlı yanıt")]:
                        print(json.dumps(dict(type="event_msg",payload=dict(type=ty,message=msg))),file=f)
            if case in ("visual","remote"):
                time.sleep(4 if "Git farkı" in str(req) else 1.4)
            if case == "ssh":
                event("item/completed", item=dict(type="subAgentActivity",agentThreadId="child",kind="completed"))
            event("item/completed", item=dict(id="x", type="commandExecution", exitCode=0, durationMs=10))
            event("turn/completed", turn=dict(id="t", status="completed"))
        continue
    if method == "initialize":
        assert p["protocolVersion"] == 1 and p["clientCapabilities"] == {"subagents": {}}
        if case == "bad":
            print("{broken", flush=True)
            break
        if case == "eof":
            break
        if case == "large":
            print("x" * (16 * 1024 * 1024 + 1), flush=True)
            break
        if case == "timeout":
            time.sleep(30)
            break
        if case == "stderr":
            sys.stderr.write("SENSITIVE" * 300000)
        caps = dict(loadSession=case not in ("resume", "none"), sessionCapabilities={"list": {}, "resume": {}, "close": {}})
        if case == "none":
            caps["sessionCapabilities"] = {}
        send(id=rid, result=dict(protocolVersion=2 if case == "v2" else 1, agentCapabilities=caps, agentInfo=dict(version="1.0")))
    elif method == "session/list":
        assert p.get("cwd") in (None, cwd)
        send(id=rid, result=dict(sessions=[dict(sessionId=sid if "cursor" not in p else "next", cwd=cwd, updatedAt="2026-12-20T10:00:00Z", title=None if "cursor" in p else "Arşiv\n düzeni"), dict(sessionId="wrong", cwd=str(home / "other")), dict(sessionId="missing")], nextCursor="cursor"))
    elif method in ["session/new", "session/load", "session/resume"]:
        assert p["cwd"] == cwd and p["mcpServers"] == []
        if case in ("login", "missing"):
            send(id=rid, error=dict(code=-32000 if case == "login" else -32002, message="PRIVATE"))
            continue
        if method != "session/new":
            assert p["sessionId"] == sid
        if method == "session/load":
            update("user_message_chunk", content=dict(type="text", text="Arşivdeki soru"))
            update("agent_message_chunk", content=dict(type="text", text="Geçmiş yanıt"))
            update("usage_update", used=111, size=222, totalTokens=990000)
        send(id=rid, result=dict(sessionId=sid, configOptions=settings()))
    elif method == "session/set_config_option":
        send(id=rid, result=dict(configOptions=settings(p["value"] if p["configId"] == "model" else "pro")))
    elif method == "session/prompt":
        assert p["sessionId"] == sid and p["prompt"][0]["type"] == "text"
        turn += 1
        update("agent_thought_chunk", content=dict(type="text", text="PRIVATE"))
        if case == "summaries":
            update("plan", entries=[dict(status="completed", content="Proje yapısını incele"),
                                    dict(status="in_progress", content="Türkçe başlıkları karşılaştır")])
            hold()
        update("agent_message_chunk", content=dict(type="text", text="Akış başladı. "))
        update("agent_message_chunk", content=dict(type="text", text="İkinci parça.\n"))
        update("usage_update", used=119, size=1000, inputTokens=10, outputTokens=6, totalTokens=16)
        update("usage_update", used=120, size=1000, inputTokens=10, outputTokens=7, totalTokens=17)
        tool = dict(toolCallId=str(turn), kind="edit", title="src/lib.rs dosyasını güncelle")
        update("tool_call", **tool, status="in_progress")
        update("tool_call_update", toolCallId=str(turn), content=[dict(type="diff", path="src/lib.rs", oldText="let dosya = yol.unwrap();", newText="let dosya = yol?;\nprintln!(\"{}\", dosya.display());")])
        if case == "cancel":
            cancel_id = rid
        opts = [dict(kind=k, optionId=oid, name=k) for k, oid in [("allow_always", "X"), ("reject_once", "no"), ("allow_once", "yes")]]
        if turn % 2 == 0:
            opts.reverse()
        if case=="bad-patch":
            tool["content"]=[dict(type="diff",path="src/lib.rs",newText="ok"),dict(type="diff",path="broken")]
        if case=="duplicate-choice":
            opts.append(dict(kind="allow_once", optionId="wrong",name="duplicate"))
        if case == "permanent":
            opts = opts[:1]
        if case == "oversize":
            tool["title"] = "x" * 8200
        for key in ([rid, "second"] if case == "double" else [rid if turn % 2 else str(rid)]):
            if case=="stale": key="repeat"
            prompts[key] = rid
            send(method="session/request_permission", id=key, params=dict(sessionId="other" if case == "wrong" else sid, toolCall=tool, options=opts))
    elif method == "session/cancel":
        send(id=cancel_id, result=dict(stopReason="cancelled"))
    elif method == "session/close":
        send(id=rid, result={})
        break
    elif "result" in req:
        prompt = prompts.pop(rid)
        if not prompts and case != "cancel":
            update("tool_call_update", toolCallId=str(turn), status="completed")
            result = dict(stopReason="end_turn")
            if case=="final": result["usage"]=dict(inputTokens=12,outputTokens=8,totalTokens=20)
            send(id=prompt, result=result)
