#!/usr/bin/env python3
"""Test-only peer for chats of several messages: answers what Ortak sets between
them and plays one scene of the test for each. Never connects to a model."""
import json
import os
from pathlib import Path
import queue
import sys
import threading
import time

name = Path(sys.argv[0]).name
home = Path(os.environ["HOME"])
play = json.loads((home / "play").read_text())
argv = sys.argv[1:]

def log(file, text):
    with (home / file).open("a") as f:
        f.write(text + "\n")

def flag(option):
    return argv[argv.index(option) + 1] if option in argv else None

if argv == ["--version"]:
    print(play.get("version", "2.1.356 (Claude Code)"))
    sys.exit()
log("argv", json.dumps(argv, ensure_ascii=False))
log("env", os.environ.get("CLAUDE_CODE_DISABLE_ATTACHMENTS", "-"))
if play.get("refuses") in argv:
    sys.exit(1)
said = queue.Queue()
closed = threading.Event()

def listen():
    for line in sys.stdin:
        said.put(line)
    closed.set()
    said.put(None)

threading.Thread(target=listen, daemon=True).start()

def send(row):
    print(json.dumps(row, ensure_ascii=False), flush=True)

codex = {
    "account/read": dict(account=dict(type="chatgpt")),
    "thread/start": dict(thread=dict(id="demo")),
    "thread/resume": dict(thread=dict(id="demo")),
    "thread/fork": dict(thread=dict(id="copy")),
}
claude = {
    "initialize": dict(account=dict(apiProvider="firstParty", subscriptionType="pro"), commands=[]),
}
# What a placeholder in a scene stands for: the turn, the message, the one sent after it.
names = {"$turn": "", "$message": "", "$steer": "", "$session": "copy" if "--fork-session" in argv else flag("--resume") or "demo"}
# Claude Code takes up the mode a session ended with, unless it is started with one.
FULL = "bypassPermissions"
own = play.get("own", "default")
stored = home / "stored"
kept = stored.read_text() if "--resume" in argv and stored.exists() else ""
mode = flag("--permission-mode") or (kept if kept != FULL else "") or own
free = "--allow-dangerously-skip-permissions" in argv or FULL == (flag("--permission-mode") or own)
settings = dict(permissions=dict(defaultMode=own))
MODELS = dict(default="claude-opus-5-6", sonnet="claude-sonnet-5-6")
applied = dict(model=MODELS["default"], effort=flag("--effort") or "medium", ultracode='"ultracode":true' in (flag("--settings") or ""))
claude["get_settings"] = dict(effective=settings, sources=[dict(source="userSettings", settings=settings)], applied=applied)

def rule(what):
    """How this request is answered: the next rule of the test for it, or the last."""
    rules = play.get("answers", {}).get(what)
    if rules is None:
        return {}
    path = home / ("answered-" + what.replace("/", "-"))
    count = len(path.read_text()) if path.exists() else 0
    path.write_text("x" * (count + 1))
    return rules[min(count, len(rules) - 1)]

def answer(req):
    """Answers a request between two scenes or in one. Gives its name."""
    global mode
    if name == "codex":
        what, rid = req.get("method"), req.get("id")
        if what is None or rid is None:
            return what or "reply"
        result = codex.get(what, {}) | (play.get("thread", {}) if what in ("thread/start", "thread/resume", "thread/read", "thread/fork") else {})
        if what in ("turn/start", "thread/compact/start"):
            names["$turn"] = "t%d" % (int(names["$turn"][1:] or 0) + 1)
            result = dict(turn=dict(id=names["$turn"], startedAt=1)) if what == "turn/start" else {}
            (home / "asked").touch()
        how = rule(what)
        if how == "silent":
            return what
        if how == "late":
            time.sleep(0.4)
            how = {}
        if "error" in how:
            send(dict(id=rid, error=how["error"]))
            return what + " refused"
        # What is still said about an earlier turn.
        for row in how.get("before", []):
            send(row)
        send(dict(id=rid, result=result | how))
        return what
    if req["type"] == "user":
        return "user"
    if req["type"] != "control_request":
        return req["type"]
    ask = req["request"]
    what = ask["subtype"]
    how = rule(what)
    if how == "silent":
        return what
    if what == "set_permission_mode" and ask["mode"] == FULL and not free:
        how = dict(error="the session was not launched with --dangerously-skip-permissions")
    if "error" in how:
        send(dict(type="control_response", response=dict(subtype="error", request_id=req["request_id"], error=how["error"])))
        return what
    result = claude.get(what, {}) | how
    if what == "apply_flag_settings":
        # A value it does not know is left out without a word.
        level = ask["settings"].get("effortLevel", applied["effort"])
        level = applied["effort"] if level == play.get("ignores") else level
        # Another level alone turns ultracode off.
        ultra = applied["ultracode"] and level == applied["effort"]
        applied.update(effort=level, ultracode=ask["settings"].get("ultracode", ultra))
    if what == "set_permission_mode":
        mode = how.get("mode", ask["mode"])
        result = dict(mode=mode)
        send(dict(type="system", subtype="status", status=None, session_id=names["$session"], permissionMode=mode))
    send(dict(type="control_response", response=dict(subtype="success", request_id=req["request_id"], response=result)))
    return what

def typed(text):
    """Claude Code does these two by itself when they come as a message."""
    word, _, value = text.partition(" ")
    if word == "/model" and value:
        applied["model"] = MODELS.get(value, value)
    elif word == "/effort" and value:
        applied["effort"] = "medium" if value == "auto" else value

def hear():
    line = said.get()
    if line is None:
        log("ended", name)
        sys.exit()
    log("wire", line.rstrip("\n"))
    return json.loads(line)

def scene():
    global mode
    path = home / "scenes"
    count = len(path.read_text()) if path.exists() else 0
    path.write_text("x" * (count + 1))
    if count >= len(play["scenes"]):
        log("wire", "nobody expected this message")
        sys.exit()
    for row in play["scenes"][count]:
        text = json.dumps(row, ensure_ascii=False)
        for key, value in names.items():
            text = text.replace(key, value)
        row = json.loads(text)
        if "wait" in row:
            while True:
                req = hear()
                what = answer(req)
                if what == "user":
                    names["$steer"] = req.get("uuid", "")
                if what == row["wait"]:
                    break
        elif "until" in row:
            # The test says when it goes on. Until then it can say one thing over and over.
            while not (home / row["until"]).exists():
                # Nobody is there any more, as when a test has ended.
                if not home.exists():
                    sys.exit()
                if closed.is_set():
                    log("ended", name)
                    sys.exit()
                if "again" in row:
                    send(row["again"])
                time.sleep(0.01)
        elif "touch" in row:
            # The test learns that all before this was said.
            (home / row["touch"]).touch()
        elif "exit" in row:
            sys.exit(row["exit"])
        elif "init" in row:
            stored.write_text(mode)
            send(dict(type="system", subtype="init", session_id=names["$session"], permissionMode=mode) | row["init"])
        elif "mode" in row:
            mode = row["mode"]
            send(dict(type="system", subtype="status", status=None, session_id=names["$session"], permissionMode=mode))
        elif "peek" in row:
            # What another process would find in the lock files now.
            locks = sorted((home / ".huddlemux/locks").glob("*.lock"))
            (home / row["peek"]).write_text(" ".join(lock.read_text() for lock in locks))
        else:
            send(row)
    (home / "played").touch()

while True:
    req = hear()
    what = answer(req)
    if what == "user":
        names["$message"] = req.get("uuid", "")
        said_text = req["message"]["content"]
        typed(said_text if isinstance(said_text, str) else "")
    if what in ("user", "turn/start", "thread/compact/start"):
        scene()
