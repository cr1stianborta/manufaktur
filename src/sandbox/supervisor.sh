#!/bin/sh
# Runs outside the sandbox, where the sandboxed program cannot signal it.
# It is told when the operator process dies and then kills the sandbox.
# Arguments: operator PID, then the sandbox command.
operator="$1"; shift
job='' stopped=''
stop() { stopped=1; [ -z "$job" ] || kill -KILL "$job" 2>/dev/null; }
trap stop HUP INT QUIT TERM
# The operator may have died before the death signal was armed.
[ "$PPID" = "$operator" ] || exit 1
"$@" </dev/null &
job=$!
[ -z "$stopped" ] || kill -KILL "$job" 2>/dev/null
while :; do
  wait "$job"; status=$?
  kill -0 "$job" 2>/dev/null || exit "$status"
done
