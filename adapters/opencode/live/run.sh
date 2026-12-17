#!/usr/bin/env bash
# Live test: a real `opencode serve`, driven headless by `opencode run --attach`, loads the borg
# plugin, with every home and config dir isolated in a temp dir and a local mock LLM (0 tokens).
# Never touches ~/.config/opencode. The first start installs @opencode-ai/plugin from npm into the
# temp config dir (opencode does this for any plugin); when npm hangs, the run times out.
#
#   cargo build -p borg-ai && adapters/opencode/live/run.sh
#
# Passes when the prompt, a successful and a failed tool call reached borg, a lesson waiting in the
# session's queue reached the LLM with the tool output (the tool call's context channel), the
# conscience's question went back into the session as one message of two parts, an ignored label
# (`borg: N questions on your last turn`, what the screen shows) and a synthetic full text (what the
# model reads): the mock LLM saw the text once and the label never, and deleting the session ended it.
# borg install lays the TUI plugin's directory out only on opencode 2.4.0 and later; this run places it
# beside borg.ts anyway, as a downgrade from 2.4+ would leave it, and opencode 1 must load nothing from it.
# A server of its own: when its `opencode serve` does not start (the port is taken), the run fails rather
# than drive whatever listens there.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../.." && pwd)
tmp=$(mktemp -d)
port=${PORT:-18231} sport=${SERVER_PORT:-18232}
# shellcheck source-path=SCRIPTDIR source=server.sh
. "$here/server.sh"
trap 'kill ${mock:-} 2>/dev/null; stop_server 3' EXIT

export HOME=$tmp/home XDG_CONFIG_HOME=$tmp/config XDG_DATA_HOME=$tmp/data XDG_CACHE_HOME=$tmp/cache XDG_STATE_HOME=$tmp/state
borg=${BORG_BIN:-$repo/target/debug/borg}
export BORG_BIN=$tmp/borg-logged BORG_HOME=$tmp/borg BORG_STATE=$tmp/borg/state BORG_LEARN=off BORG_UPDATE_CHECK=off BORG_OPENCODE_LOG=$tmp/adapter.log
# Never the engineer's collectives config, and word matching at Stop (no consequence-model call).
export BORG_CONFIG=$tmp/no-collectives.json BORG_MATCH=bm25
unset OPENCODE_CONFIG OPENCODE_CONFIG_DIR OPENCODE_CONFIG_CONTENT
# Less network: no models.dev fetch, updates, LSP downloads or default (auth) plugins.
export OPENCODE_DISABLE_MODELS_FETCH=1 OPENCODE_DISABLE_AUTOUPDATE=1 OPENCODE_DISABLE_LSP_DOWNLOAD=1 OPENCODE_DISABLE_DEFAULT_PLUGINS=1
mkdir -p "$HOME" "$XDG_CONFIG_HOME/opencode/plugins" "$BORG_HOME" "$tmp/work"
# borg behind a wrapper that logs each hook event and its canonical JSON.
# At the first successful tool call the wrapper also leaves the lesson `drain` in the session's queue,
# as a stop's hand-over would (a real check needs the consequence model; crates/borg/tests/select_cli.rs
# runs one on a fake): borg hands it over with that call, and the next LLM request must carry it.
cat > "$BORG_BIN" <<EOF
#!/bin/sh
in=\$(cat)
printf "%s %s\n" "\$3" "\$in" >> "$tmp/events.log"
if [ "\$3" = post_tool ] && [ ! -e "$tmp/seeded" ]; then
  sid=\$(printf '%s' "\$in" | sed -n 's/.*"session_id":"\([^"]*\)".*/\1/p' | tr -cd 'A-Za-z0-9-')
  mkdir -p "$BORG_STATE" && echo "drain" > "$BORG_STATE/\$sid.queued" && touch "$tmp/seeded"
fi
printf '%s' "\$in" | exec "$borg" "\$@"
EOF
chmod +x "$BORG_BIN"
cp "$here/../borg.ts" "$XDG_CONFIG_HOME/opencode/plugins/borg.ts"
# The TUI plugin's directory as borg install lays it out on opencode 2.4.0 and later (as a downgrade
# leaves it here), which opencode 1 must load nothing from.
mkdir -p "$XDG_CONFIG_HOME/opencode/plugins/borg-tui" && cp "$here/../tui/tui.tsx" "$XDG_CONFIG_HOME/opencode/plugins/borg-tui/tui.tsx"
cat > "$XDG_CONFIG_HOME/opencode/opencode.json" <<EOF
{
  "\$schema": "https://opencode.ai/config.json",
  "autoupdate": false,
  "share": "disabled",
  "model": "mock/m",
  "small_model": "mock/m",
  "provider": {
    "mock": {
      "npm": "@ai-sdk/openai-compatible",
      "name": "mock",
      "options": { "baseURL": "http://127.0.0.1:$port/v1", "apiKey": "none" },
      "models": { "m": { "name": "m", "tool_call": true } }
    }
  }
}
EOF
printf '%s\n' '{"id":"toctou","origin_ms":1,"question":"Is any check-then-act on an AtomicBoolean flag TOCTOU-safe across threads?"}' \
  '{"id":"drain","origin_ms":1,"question":"Does every reader see the published head before it is reused?"}' > "$BORG_HOME/lessons.jsonl"

# The queued lesson reached the LLM in the request after a tool call, in or after its tool message, and
# before the stop's questions (whose block may name it too).
live_after_tool() {
  python3 -I -c '
import json, sys
for line in open(sys.argv[1]):
    msgs = json.loads(line)["body"].get("messages", [])
    hit = [i for i, m in enumerate(msgs) if "published head before it is reused" in json.dumps(m)]
    if hit:
        tools = [i for i, m in enumerate(msgs) if m.get("role") == "tool"]
        sys.exit(0 if tools and hit[0] >= tools[0] and "TOCTOU-safe" not in json.dumps(msgs) else 1)
sys.exit(1)' "$tmp/llm.jsonl"
}

# The stop's questions went in as one message: an ignored label of their count and their synthetic text,
# both marked as borg's; the text, never the label, reached the LLM.
labelled() {
  python3 -I -c '
import json, re, sys
rows = []
for m in json.load(open(sys.argv[1])):
    parts = m.get("parts", [])
    text = [p for p in parts if p.get("synthetic") and "TOCTOU-safe" in p.get("text", "")]
    if text:
        rows.append((text[0], [p for p in parts if p.get("ignored")]))
if len(rows) != 1:
    sys.exit("%d messages carry the questions, not 1" % len(rows))
text, labels = rows[0]
# One per distinct lesson id in the brackets of the numbered lines, as the adapter counts (a disagreement names two).
n = len({i for m in re.finditer(r"^\d+\. \[([^\]\n]+)\] ", text["text"], re.M) for i in m.group(1).split(", ")})
want = "borg: %d question%s on your last turn" % (n, "" if n == 1 else "s")
got = [(p.get("text"), p.get("metadata")) for p in labels]
if got != [(want, {"borg": True})] or text.get("metadata") != {"borg": True}:
    sys.exit("labels %r, text metadata %r, not %r" % (got, text.get("metadata"), want))
if "on your last turn" in open(sys.argv[2]).read():
    sys.exit("the label reached the LLM")' "$tmp/messages.json" "$tmp/llm.jsonl"
}

python3 "$here/mock_llm.py" "$port" "$tmp/llm.jsonl" "$tmp/work" &
mock=$!
sleep 0.5

oc=${OPENCODE:-opencode}
cd "$tmp/work" && git init -q . && echo "fn deliver() {}" > relay.rs
# A long-lived server, as under the TUI: plain `opencode run` exits at the first idle, before the
# turn that answers borg's questions. `run --attach` drives it headless.
serve "$tmp/serve.out" "$oc" serve --port "$sport"
for _ in $(seq 100); do grep -q listening "$tmp/serve.out" && break; sleep 0.2; done
grep -q listening "$tmp/serve.out" || { cat "$tmp/serve.out"; echo "server did not start"; exit 1; }
timeout 120 "$oc" run --attach "http://127.0.0.1:$sport" --dir "$tmp/work" "Fix the AtomicBoolean race in relay.rs" > "$tmp/run.out" 2>&1 || echo "opencode run exited $?"
# The questions go back in after the idle; wait for the follow-up turn to reach the LLM.
for _ in $(seq 50); do grep -q "TOCTOU-safe" "$tmp/llm.jsonl" 2>/dev/null && break; sleep 0.2; done
sleep 1
# Deleting the session ends it: session.deleted -> end.
sid=$(grep -o "ses_[A-Za-z0-9]*" "$tmp/adapter.log" | head -1)
curl -sf --max-time 10 "http://127.0.0.1:$sport/session/$sid/message?directory=$tmp/work" > "$tmp/messages.json" || echo "[]" > "$tmp/messages.json"
curl -sf --max-time 10 -X DELETE "http://127.0.0.1:$sport/session/$sid?directory=$tmp/work" > /dev/null || echo "delete failed"
sleep 1
stop_server 3

echo "--- hook events:"; cut -c1-300 "$tmp/events.log"
echo "--- adapter log:"; cat "$tmp/adapter.log" || true
echo "--- borg state ($BORG_STATE)"
cat "$BORG_STATE"/*.ctx || true
echo "--- requests the mock LLM saw that carry the conscience's question: $(grep -c 'TOCTOU-safe' "$tmp/llm.jsonl" || true)"
echo "--- temp dir: $tmp"
grep -q "Fix the AtomicBoolean race in relay.rs" "$BORG_STATE"/*.ctx
grep -Eq '^#borg-asked (.*[, ])?toctou([, ]|$)' "$BORG_STATE"/*.ctx
[ "$(grep -c 'TOCTOU-safe' "$tmp/llm.jsonl")" = 1 ] || { echo "FAIL: the mock LLM did not see the questions exactly once"; exit 1; }
labelled || { echo "FAIL: the questions' message is not an ignored label and its synthetic text, or the label reached the LLM"; exit 1; }
grep -q "^end " "$tmp/events.log"
grep -q "^post_tool " "$tmp/events.log"
grep -q "^post_tool_failure " "$tmp/events.log"
grep -q "relay.rs" "$BORG_STATE"/*.ctx
# The echo of our questions came back carrying the borg metadata marker.
if grep -q "taken as its echo" "$tmp/adapter.log"; then echo "FAIL: the questions' echo came back without the borg marker"; exit 1; fi
live_after_tool || { echo "FAIL: the queued lesson did not reach the LLM after a tool call"; exit 1; }
echo PASS
