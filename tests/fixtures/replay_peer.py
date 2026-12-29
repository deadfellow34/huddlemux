#!/usr/bin/env python3
"""Test-only peer: the handshake of a provider, then the lines one test gave it.
Never connects to a model."""
import json
import os
from pathlib import Path
import sys

name = Path(sys.argv[0]).name
home = Path(os.environ["HOME"])
if sys.argv[1:] == ["--version"]:
    print("2.1.356 (Claude Code)")
    sys.exit()
with (home / "argv").open("a") as f:
    f.write(json.dumps(sys.argv[1:]) + "\n")

def send(**row):
    print(json.dumps(row, ensure_ascii=False), flush=True)

def read():
    line = sys.stdin.readline()
    if not line:
        sys.exit()
    with (home / "wire").open("a") as f:
        f.write(line)
    return json.loads(line)

# What the client asks by itself beside a turn. It is no answer to a request of a scene.
ASIDE = {"get_settings", "mcp_status", "mcpServerStatus/list"}

def heard():
    while True:
        row = read()
        asks = row.get("request")
        kind = asks.get("subtype") if isinstance(asks, dict) else row.get("method")
        if kind not in ASIDE:
            return

def replay(answer=lambda: None):
    # A line with only "?" waits for what the client answers, "!" ends the process,
    # and what follows "=" comes after the answer to the prompt.
    for line in lines:
        if line.strip() == "?":
            heard()
        elif line.strip() == "!":
            sys.exit()
        elif line.strip() == "=":
            answer()
            answer = lambda: None
        elif line.strip():
            print(line.strip(), flush=True)
    answer()
    (home / "replayed").touch()

codex = {
    "account/read": dict(account=dict(type="chatgpt")),
    "thread/start": dict(thread=dict(id="demo")),
    "turn/start": dict(turn=dict(id="t")),
}
# A first line that begins with "can" tells what the ACP agent can do.
lines = (home / "lines").read_text().splitlines()
can = json.loads(lines.pop(0)[3:]) if lines and lines[0].startswith("can") else {}
acp = {
    "initialize": dict(protocolVersion=1, agentCapabilities=can, agentInfo=dict(version="1.0")),
    "session/new": dict(sessionId="demo"),
}
while True:
    req = read()
    method, rid = req.get("method"), req.get("id")
    if name == "claude":
        if req["type"] == "control_request" and req["request"]["subtype"] == "initialize":
            reply = dict(account=dict(apiProvider="firstParty", subscriptionType="pro"),
                         commands=[dict(name="review", description="Bir isteği incele", argumentHint="[no]")])
            send(type="control_response", response=dict(request_id="huddlemux", response=reply))
        elif req["type"] == "user":
            replay()
    elif rid is not None and method:
        if name != "codex" and method == "session/prompt":
            replay(lambda: send(jsonrpc="2.0", id=rid, result=dict(stopReason="end_turn")))
            continue
        send(jsonrpc="2.0", id=rid, result=(codex if name == "codex" else acp).get(method, {}))
        if method == "turn/start":
            replay()
