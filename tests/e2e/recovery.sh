#!/usr/bin/env bash
# No agent outlives its operator, and every claimed item can be retried or released.
source "$(dirname "$0")/lib.sh"

# 2. No agent outlives its operator process. The agent appends a heartbeat (for
# at most 30 s) to a file in its checkout; it must stop when the operator does.
for signal in TERM INT KILL; do
  ITEM=$(create_task "stop on $signal" stop)
  python3 -c 'import os,signal,sys
signal.signal(signal.SIGINT, signal.SIG_DFL); os.setsid(); os.execv(sys.argv[1], sys.argv[1:])' \
    "$BIN" run "${MF[@]}" --work-item "$ITEM" --agent-command /bin/sh --agent-arg=-c \
    --agent-arg='i=0; while [ $i -lt 150 ]; do echo . >> heartbeat; sleep 0.2; i=$((i+1)); done' >/dev/null 2>&1 &
  OPERATOR=$!
  HEARTBEAT=
  for attempt in $(seq 100); do
    EXEC=$(executions_of "$ITEM")
    [[ -n $EXEC && -s "$STATE/worktrees/$EXEC/heartbeat" ]] && { HEARTBEAT="$STATE/worktrees/$EXEC/heartbeat"; break; }
    sleep 0.1
  done
  [[ -n $HEARTBEAT ]] || { fail 'the heartbeat agent did not start'; break; }
  if [[ $signal == KILL ]]; then
    # While the operator is alive, its execution cannot be released.
    mf release --execution "$EXEC" >/dev/null 2>&1 && fail 'released a running execution'
  fi
  # INT goes to the whole process group, as Ctrl-C does.
  if [[ $signal == INT ]]; then kill -INT -- "-$OPERATOR"; else kill "-$signal" "$OPERATOR"; fi
  wait "$OPERATOR" 2>/dev/null || true
  sleep 1; BEFORE=$(wc -c < "$HEARTBEAT"); sleep 1
  [[ $(wc -c < "$HEARTBEAT") -eq $BEFORE ]] || fail "the agent kept running after SIG$signal"
done

# 3. Every claimed item can be retried or released.
release "$EXEC" || fail 'cannot release an execution whose operator was killed'
is_ready "$ITEM" || fail 'releasing an interrupted execution did not make its item ready'

ITEM=$(create_task 'retry after failed verification' retry)
EXEC=$(mf run --work-item "$ITEM" --agent-command /bin/true | field execution_id)
[[ "$(verify_sh "$EXEC" false)" == failed ]] || fail 'expected failed verification'
release "$EXEC" || fail 'cannot release a failed execution'
[[ "$(record_field "$EXEC" status)" == cancelled ]] || fail 'released execution is not cancelled'
NEXT=$(mf run --work-item "$ITEM" --agent-command /bin/true | field execution_id) \
  || fail 'cannot retry a released item'
release "$EXEC" && fail 'an old release reopened an item that has a newer execution'
is_ready "$ITEM" && fail 'the item of a live execution became ready'
verify_sh "$NEXT" true >/dev/null
mf approve --execution "$NEXT" --reviewer e2e >/dev/null
mf close --execution "$NEXT" --without-apply --reason done >/dev/null
journal_closed=$(grep -F "$NEXT" "$STATE/journal.jsonl" | grep -c 'without the change on the branch') || true
[[ "$journal_closed" == 1 ]] || fail 'the journal does not say the item closed without its change'
release "$NEXT" && fail 'released a closed item'

done_testing
