# shellcheck shell=bash
# Sourced by run.sh and run-v2.sh: the `opencode serve` a live run starts, and its stop. The server runs
# in a process group of its own, since opencode's npm launcher runs the binary as its child, and a stop
# signals the whole group, as a terminal's Ctrl+C would. opencode 1 ignores SIGTERM while it bootstraps,
# so a stop escalates: a server left behind holds the fixed port and fails the next run ("server did
# not start").

# Runs the server's command (the arguments after the first) in the background, its output to the first;
# sets `$server`, the pid and process group of it.
serve() {
  local out=$1
  shift
  set -m
  "$@" > "$out" 2>&1 &
  server=$!
  set +m
}

# Whether a process of the server's group still runs (one that exited and is not yet reaped does not).
serving() {
  [ -n "${server:-}" ] && ps -e -o pgid=,stat= | awk -v g="$server" '$1 == g && $2 !~ /^Z/ { f = 1 } END { exit !f }'
}

# Stops the server: SIGTERM to its group, then SIGKILL to what still runs after `$1` seconds (3 by
# default). Does nothing when no server runs, so the EXIT trap may call it again.
stop_server() {
  local grace=${1:-3}
  [ -n "${server:-}" ] || return 0
  kill -TERM -- "-$server" 2>/dev/null || true
  for _ in $(seq $((grace * 10))); do serving || break; sleep 0.1; done
  if serving; then
    echo "server still up $grace s after SIGTERM, killing"
    kill -KILL -- "-$server" 2>/dev/null || true
  fi
  wait "$server" 2>/dev/null || true
  server=
}
