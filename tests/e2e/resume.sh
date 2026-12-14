#!/usr/bin/env bash
# An interrupted run resumes in its existing checkout.
source "$(dirname "$0")/lib.sh"

RESUME_ITEM=$(mf create \
  --title resume-check --description 'exercise interruption' | awk '{print $NF}')
RESUME_CMD='if [ -f .resume_started ]; then printf resumed > resumed.txt; else touch .resume_started; sleep 30; fi'
"$BIN" --timeout-seconds 60 run --repo "$REPO" --state-dir "$STATE" \
  --work-item "$RESUME_ITEM" --agent-command /bin/sh --agent-arg=-c \
  --agent-arg="$RESUME_CMD" >"$T/run.out" 2>"$T/run.err" &
RUN_PID=$!
RUNNING=''
for _ in $(seq 1 100); do
  RUNNING=$(python3 - "$STATE/executions" <<'PY'
import glob,json,sys
for path in glob.glob(sys.argv[1]+'/*.json'):
    with open(path) as f:
        if json.load(f).get('status') == 'running':
            print(path)
            break
PY
)
  [[ -n "$RUNNING" ]] && break
  sleep 0.1
done
if [[ -z "$RUNNING" ]]; then
  cat "$T/run.err" >&2
  echo 'failed to observe durable running state' >&2
  exit 1
fi
EXEC3=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["execution_id"])' "$RUNNING")
# Wait for the agent itself: it is killed together with the operator.
for _ in $(seq 1 100); do
  [[ -e "$STATE/worktrees/$EXEC3/.resume_started" ]] && break
  sleep 0.1
done
kill -KILL "$RUN_PID" 2>/dev/null || true
wait "$RUN_PID" 2>/dev/null || true
RUN_PID=''
sleep 1
RESUMED=$(mf resume \
  --execution "$EXEC3" --assume-stopped)
FINAL_STATUS=$(field status <<<"$RESUMED")
[[ "$FINAL_STATUS" == 'awaiting_verification' ]]
test -f "$STATE/worktrees/$EXEC3/resumed.txt"

done_testing
