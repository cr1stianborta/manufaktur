#!/usr/bin/env bash
# One ready item starts at most one execution.
source "$(dirname "$0")/lib.sh"

# 1. One ready item starts at most one execution.
for trial in 1 2 3 4 5 6 7 8; do
  ITEM=$(create_task "concurrent $trial" concurrent)
  for _ in 1 2 3; do
    mf run --work-item "$ITEM" --agent-command /bin/sh --agent-arg=-c --agent-arg='sleep 1' >/dev/null 2>&1 &
  done
  wait
  [[ $(executions_of "$ITEM" | wc -l) -eq 1 ]] || { fail "one item started $(executions_of "$ITEM" | wc -l) executions"; break; }
done

done_testing
