#!/usr/bin/env bash
# Unsupported Beads, a broken agent, failed verification and time limits.
source "$(dirname "$0")/lib.sh"

BAD_BD="$T/bad-bd"
cat > "$BAD_BD" <<'SH'
#!/bin/sh
if [ "${1:-}" = "--version" ]; then
  echo 'bd version 9.9.9 (test stub)'
  exit 0
fi
echo 'unexpected Beads command' >&2
exit 2
SH
chmod +x "$BAD_BD"
if "$BIN" init --repo "$REPO" --state-dir "$T/bad-state" --bd "$BAD_BD" \
  >"$T/bad-bd.out" 2>&1; then
  echo 'unsupported Beads version was incorrectly accepted' >&2
  exit 1
fi
grep -Fq 'unsupported Beads CLI version' "$T/bad-bd.out"

INVALID_ITEM=$(create_task invalid-agent 'agent executable must fail')
INVALID_RUN=$(mf run \
  --work-item "$INVALID_ITEM" --agent-command "$T/no-such-agent")
INVALID_EXEC=$(field execution_id <<<"$INVALID_RUN")
[[ "$(record_status "$INVALID_EXEC")" == 'failed' ]]

VERIFY_ITEM=$(create_task failed-verification 'verifier must fail closed')
VERIFY_RUN=$(mf run \
  --work-item "$VERIFY_ITEM" --agent-command /bin/sh --agent-arg=-c \
  --agent-arg='printf candidate > candidate.txt')
VERIFY_EXEC=$(field execution_id <<<"$VERIFY_RUN")
VERIFY_RESULT=$(mf verify \
  --execution "$VERIFY_EXEC" --command /bin/false)
[[ "$(field status <<<"$VERIFY_RESULT")" == 'failed' ]]
if mf approve --execution "$VERIFY_EXEC" --reviewer e2e \
  >"$T/failed-approval.out" 2>&1; then
  echo 'failed verification was incorrectly approvable' >&2
  exit 1
fi

TIMEOUT_ITEM=$(create_task timeout 'agent must be stopped at timeout')
TIMEOUT_RUN=$(mf --timeout-seconds 1 run \
  --work-item "$TIMEOUT_ITEM" --agent-command /bin/sleep --agent-arg 5)
TIMEOUT_EXEC=$(field execution_id <<<"$TIMEOUT_RUN")
[[ "$(record_status "$TIMEOUT_EXEC")" == 'failed' ]]

# The time limit is enforced by a process the agent cannot stop or kill.
EVADE_ITEM=$(create_task 'evade time limit' evade)
STARTED=$SECONDS
EVADE=$(mf --timeout-seconds 2 run --work-item "$EVADE_ITEM" --agent-command /bin/sh \
  --agent-arg=-c --agent-arg='kill -STOP $PPID; sleep 20' | field status)
[[ $EVADE == failed && $((SECONDS - STARTED)) -lt 15 ]] || fail 'the agent escaped its time limit'

done_testing
