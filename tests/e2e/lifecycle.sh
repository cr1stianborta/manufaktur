#!/usr/bin/env bash
# Dependency gating, verify, approve, apply, close and tamper rejection.
source "$(dirname "$0")/lib.sh"

BLOCKER=$(create_task blocker 'first dependency')
DEPENDENT=$(create_task dependent 'blocked until blocker closes')
mf depend --child "$DEPENDENT" --parent "$BLOCKER" >/dev/null
is_ready "$BLOCKER"
is_ready "$DEPENDENT" && fail 'dependent item appeared ready before its blocker closed'

FIRST=$(mf run-ready \
  --agent-command /bin/sh --agent-arg=-c \
  --agent-arg='printf "candidate\\n" > result.txt')
EXEC1=$(field execution_id <<<"$FIRST")
ITEM1=$(field work_item.id <<<"$FIRST")
[[ "$ITEM1" == "$BLOCKER" ]]
mf verify --execution "$EXEC1" \
  --command /bin/sh --arg=-c --arg='test "$(cat result.txt)" = candidate' >/dev/null
mf approve --execution "$EXEC1" --reviewer e2e >/dev/null
if mf close --execution "$EXEC1" \
  --reason 'must be refused' >/dev/null 2>&1; then
  echo 'closed an item whose change never reached the branch' >&2
  exit 1
fi
if grep -Fq "$DEPENDENT" <<<"$(mf ready)"; then
  echo 'a refused close released the dependent item' >&2
  exit 1
fi
mf apply --execution "$EXEC1" >/dev/null
[[ "$(git -C "$REPO" show HEAD:result.txt)" == candidate ]]
mf close --execution "$EXEC1" \
  --reason 'integration test passed' >/dev/null
READY=$(mf ready)
grep -Fq "$DEPENDENT" <<<"$READY"

SECOND=$(mf run-ready \
  --agent-command /bin/sh --agent-arg=-c \
  --agent-arg='printf "dependent\\n" > result.txt')
EXEC2=$(field execution_id <<<"$SECOND")
ITEM2=$(field work_item.id <<<"$SECOND")
[[ "$ITEM2" == "$DEPENDENT" ]]
mf verify --execution "$EXEC2" \
  --command /bin/sh --arg=-c --arg='test "$(cat result.txt)" = dependent' >/dev/null
mf approve --execution "$EXEC2" --reviewer e2e >/dev/null
printf 'tampered\n' > "$STATE/worktrees/$EXEC2/result.txt"
if mf close --execution "$EXEC2" \
  --without-apply --reason 'must be refused' >/dev/null 2>&1; then
  echo 'tampered artifact was incorrectly closed' >&2
  exit 1
fi
STATUS=$(mf status --execution "$EXEC2" \
  | field status)
[[ "$STATUS" == 'awaiting_verification' ]]

done_testing
