# Minimal OpenAI-compatible chat endpoint for the live test: logs every request as JSONL and
# answers with a fixed plan, so a real `opencode run` exercises the plugin for 0 tokens.
# The first turn of a task calls tools first: a read that works and one of a missing file (fails).
# The read's argument is named after the tool's schema: filePath (opencode 1) or path (opencode 2).
# A turn that answers borg's questions ends with one declaration line per question (the first
# `applies`, the rest `skip`), inside a ```borg fence when the questions ask for one (or MOCK_FENCE=1),
# as a drone that follows them writes it.
# usage: python3 mock_llm.py <port> <log.jsonl> <workdir>
import json
import os
import re
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

LOG = sys.argv[2]
WORK = sys.argv[3]
REPLY = "Plan: I check closed.get() on the AtomicBoolean before deliver() in relay.rs."


QUESTION = re.compile(r"^\d+\. \[([^\]]+)\] ", re.M)


def text_of(m):
    """A message's text: its content string, or its text parts joined."""
    c = m.get("content")
    if isinstance(c, str):
        return c
    return "\n".join(p.get("text", "") for p in c or [] if isinstance(p, dict))


def reply(msgs):
    """The plan, then the declarations of the questions borg asked in the last user message, if any."""
    last = next((text_of(m) for m in reversed(msgs) if m.get("role") == "user"), "")
    ids = [i.strip() for group in QUESTION.findall(last) for i in group.split(",")]
    if not ids:
        return REPLY
    lines = "\n".join(f"{i}: {'applies' if n == 0 else 'skip'}" for n, i in enumerate(ids))
    fenced = "fenced ```borg" in last or os.environ.get("MOCK_FENCE") == "1"
    return f"{REPLY}\n\n" + (f"```borg\n{lines}\n```" if fenced else lines)


def read_arg(tools):
    """The read tool's path argument: "path" when its schema has one, else "filePath"."""
    for t in tools:
        fn = t.get("function", t)
        if fn.get("name") == "read" and "path" in (fn.get("parameters") or {}).get("properties", {}):
            return "path"
    return "filePath"


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        self.send_response(404)
        self.end_headers()

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers.get("content-length", 0))) or b"{}")
        with open(LOG, "a") as f:
            f.write(json.dumps({"path": self.path, "body": body}) + "\n")
        msgs = body.get("messages", [])
        calls = None
        if body.get("tools") and not any(m.get("role") == "tool" for m in msgs):
            key = read_arg(body["tools"])
            calls = [{"index": i, "id": f"call_{i}", "type": "function",
                      "function": {"name": "read", "arguments": json.dumps({key: f"{WORK}/{f}"})}}
                     for i, f in enumerate(["relay.rs", "missing.rs"])]
        base = {"id": "mock", "created": int(time.time()), "model": body.get("model", "m")}
        usage = {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
        if not body.get("stream"):
            data = json.dumps({**base, "object": "chat.completion", "usage": usage, "choices": [
                {"index": 0, "message": {"role": "assistant", "content": reply(msgs)}, "finish_reason": "stop"}]}).encode()
            self.send_response(200)
            self.send_header("content-type", "application/json")
            self.send_header("content-length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            return
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.end_headers()
        chunk = {**base, "object": "chat.completion.chunk"}
        delta = {"role": "assistant", "tool_calls": calls} if calls else {"role": "assistant", "content": reply(msgs)}
        for c in ({**chunk, "choices": [{"index": 0, "delta": delta, "finish_reason": None}]},
                  {**chunk, "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls" if calls else "stop"}], "usage": usage}):
            self.wfile.write(b"data: " + json.dumps(c).encode() + b"\n\n")
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()


ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
