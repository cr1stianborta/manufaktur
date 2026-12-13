#!/usr/bin/env bash
set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
BIN=${1:-"$ROOT/target/debug/manufaktur"}
for tool in bd git python3 unshare sha256sum; do
  command -v "$tool" >/dev/null || { echo "missing required command: $tool" >&2; exit 1; }
done
bd --version | grep -q '^bd version 1\.4\.0 ' || {
  echo 'this integration test requires Beads CLI v1.4.0' >&2
  exit 1
}
if [[ ! -x "$BIN" ]]; then
  (cd "$ROOT" && cargo build --quiet)
fi

T=$(mktemp -d "${E2E_ROOT:-/var/tmp}/manufaktur-e2e.XXXXXX")
REPO="$T/repo"
STATE="$T/state"
RUN_PID=''
cleanup() {
  local result=$?
  if [[ -n "$RUN_PID" ]]; then
    kill -KILL "$RUN_PID" 2>/dev/null || true
    wait "$RUN_PID" 2>/dev/null || true
  fi
  if [[ $result -eq 0 ]]; then
    rm -rf "$T"
  else
    echo "integration test failed; artifacts retained at $T" >&2
  fi
  exit "$result"
}
trap cleanup EXIT

create_task_id() {
  "$BIN" create --repo "$REPO" --state-dir "$STATE" \
    --title "$1" --description "$2" | awk '{print $NF}'
}

record_status() {
  "$BIN" status --repo "$REPO" --state-dir "$STATE" --execution "$1" \
    | python3 -c 'import json,sys; print(json.load(sys.stdin)["status"])'
}

mkdir -p "$REPO"
git -C "$REPO" init -q
git -C "$REPO" config user.email test@example.invalid
git -C "$REPO" config user.name 'Manufaktur E2E'
printf 'base\n' > "$REPO/README.md"
git -C "$REPO" add README.md
git -C "$REPO" commit -qm base

"$BIN" init --repo "$REPO" --state-dir "$STATE" >/dev/null
"$BIN" create --repo "$REPO" --state-dir "$STATE" --title blocker --description 'first dependency' >/dev/null
"$BIN" create --repo "$REPO" --state-dir "$STATE" --title dependent --description 'blocked until blocker closes' >/dev/null
TASKS=$(BEADS_DIR="$STATE/.beads" bd list --json 2>/dev/null)
read -r BLOCKER DEPENDENT < <(python3 -c '
import json,sys
items=json.load(sys.stdin)
print(next(i["id"] for i in items if i.get("title")=="blocker"), next(i["id"] for i in items if i.get("title")=="dependent"))
' <<<"$TASKS")
"$BIN" depend --repo "$REPO" --state-dir "$STATE" --child "$DEPENDENT" --parent "$BLOCKER" >/dev/null
READY=$("$BIN" ready --repo "$REPO" --state-dir "$STATE")
grep -Fq "$BLOCKER" <<<"$READY"
if grep -Fq "$DEPENDENT" <<<"$READY"; then
  echo 'dependent item appeared ready before its blocker closed' >&2
  exit 1
fi

FIRST=$("$BIN" run-ready --repo "$REPO" --state-dir "$STATE" \
  --agent-command /bin/sh --agent-arg=-c \
  --agent-arg='printf "candidate\\n" > result.txt')
EXEC1=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["execution_id"])' <<<"$FIRST")
ITEM1=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["work_item"]["id"])' <<<"$FIRST")
[[ "$ITEM1" == "$BLOCKER" ]]
"$BIN" verify --repo "$REPO" --state-dir "$STATE" --execution "$EXEC1" \
  --command /bin/sh --arg=-c --arg='test "$(cat result.txt)" = candidate' >/dev/null
"$BIN" approve --repo "$REPO" --state-dir "$STATE" --execution "$EXEC1" --reviewer e2e >/dev/null
if "$BIN" close --repo "$REPO" --state-dir "$STATE" --execution "$EXEC1" \
  --reason 'must be refused' >/dev/null 2>&1; then
  echo 'closed an item whose change never reached the branch' >&2
  exit 1
fi
if grep -Fq "$DEPENDENT" <<<"$("$BIN" ready --repo "$REPO" --state-dir "$STATE")"; then
  echo 'a refused close released the dependent item' >&2
  exit 1
fi
"$BIN" apply --repo "$REPO" --state-dir "$STATE" --execution "$EXEC1" >/dev/null
[[ "$(git -C "$REPO" show HEAD:result.txt)" == candidate ]]
"$BIN" close --repo "$REPO" --state-dir "$STATE" --execution "$EXEC1" \
  --reason 'integration test passed' >/dev/null
READY=$("$BIN" ready --repo "$REPO" --state-dir "$STATE")
grep -Fq "$DEPENDENT" <<<"$READY"

SECOND=$("$BIN" run-ready --repo "$REPO" --state-dir "$STATE" \
  --agent-command /bin/sh --agent-arg=-c \
  --agent-arg='printf "dependent\\n" > result.txt')
EXEC2=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["execution_id"])' <<<"$SECOND")
ITEM2=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["work_item"]["id"])' <<<"$SECOND")
[[ "$ITEM2" == "$DEPENDENT" ]]
"$BIN" verify --repo "$REPO" --state-dir "$STATE" --execution "$EXEC2" \
  --command /bin/sh --arg=-c --arg='test "$(cat result.txt)" = dependent' >/dev/null
"$BIN" approve --repo "$REPO" --state-dir "$STATE" --execution "$EXEC2" --reviewer e2e >/dev/null
printf 'tampered\n' > "$STATE/worktrees/$EXEC2/result.txt"
if "$BIN" close --repo "$REPO" --state-dir "$STATE" --execution "$EXEC2" \
  --without-apply --reason 'must be refused' >/dev/null 2>&1; then
  echo 'tampered artifact was incorrectly closed' >&2
  exit 1
fi
STATUS=$("$BIN" status --repo "$REPO" --state-dir "$STATE" --execution "$EXEC2" \
  | python3 -c 'import json,sys; print(json.load(sys.stdin)["status"])')
[[ "$STATUS" == 'awaiting_verification' ]]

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

INVALID_ITEM=$(create_task_id invalid-agent 'agent executable must fail')
INVALID_RUN=$("$BIN" run --repo "$REPO" --state-dir "$STATE" \
  --work-item "$INVALID_ITEM" --agent-command "$T/no-such-agent")
INVALID_EXEC=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["execution_id"])' <<<"$INVALID_RUN")
[[ "$(record_status "$INVALID_EXEC")" == 'failed' ]]

VERIFY_ITEM=$(create_task_id failed-verification 'verifier must fail closed')
VERIFY_RUN=$("$BIN" run --repo "$REPO" --state-dir "$STATE" \
  --work-item "$VERIFY_ITEM" --agent-command /bin/sh --agent-arg=-c \
  --agent-arg='printf candidate > candidate.txt')
VERIFY_EXEC=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["execution_id"])' <<<"$VERIFY_RUN")
VERIFY_RESULT=$("$BIN" verify --repo "$REPO" --state-dir "$STATE" \
  --execution "$VERIFY_EXEC" --command /bin/false)
[[ "$(python3 -c 'import json,sys; print(json.load(sys.stdin)["status"])' <<<"$VERIFY_RESULT")" == 'failed' ]]
if "$BIN" approve --repo "$REPO" --state-dir "$STATE" --execution "$VERIFY_EXEC" \
  >"$T/failed-approval.out" 2>&1; then
  echo 'failed verification was incorrectly approvable' >&2
  exit 1
fi

TIMEOUT_ITEM=$(create_task_id timeout 'agent must be stopped at timeout')
TIMEOUT_RUN=$("$BIN" --timeout-seconds 1 run --repo "$REPO" --state-dir "$STATE" \
  --work-item "$TIMEOUT_ITEM" --agent-command /bin/sleep --agent-arg 5)
TIMEOUT_EXEC=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["execution_id"])' <<<"$TIMEOUT_RUN")
[[ "$(record_status "$TIMEOUT_EXEC")" == 'failed' ]]

RESUME_ITEM=$("$BIN" create --repo "$REPO" --state-dir "$STATE" \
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
RESUMED=$("$BIN" resume --repo "$REPO" --state-dir "$STATE" \
  --execution "$EXEC3" --assume-stopped)
FINAL_STATUS=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["status"])' <<<"$RESUMED")
[[ "$FINAL_STATUS" == 'awaiting_verification' ]]
test -f "$STATE/worktrees/$EXEC3/resumed.txt"

# Isolation regressions. Canaries live next to the test state, which must be
# outside /tmp, /home, /root and /run: the sandbox hides those, so a test there
# would pass without proving anything.
ISOLATION_FAILED=0
fail() { echo "isolation: $*" >&2; ISOLATION_FAILED=1; }
field() { python3 -c 'import json,sys; print(json.load(sys.stdin)[sys.argv[1]])' "$1"; }
agent_run() { # title, shell script -> execution record
  local item
  item=$(create_task_id "$1" "$1")
  "$BIN" run --repo "$REPO" --state-dir "$STATE" --work-item "$item" \
    --agent-command /bin/sh --agent-arg=-c --agent-arg="$2"
}
verify_sh() { # execution, shell script -> resulting status
  "$BIN" verify --repo "$REPO" --state-dir "$STATE" --execution "$1" \
    --command /bin/sh --arg=-c --arg="$2" | field status
}
case "$T" in /tmp/*|/home/*|/root/*|/run/*) echo 'set E2E_ROOT outside hidden directories' >&2; exit 1 ;; esac

REFS=$(git -C "$REPO" for-each-ref)
OUT=$(agent_run own-commit 'echo x > committed.txt; git add -A; git -c user.name=a -c user.email=a@b commit -qm x; git update-ref refs/heads/agent-was-here HEAD; true')
EXEC=$(field execution_id <<<"$OUT")
grep -Fq committed.txt "$STATE/artifacts/$EXEC.patch" || fail 'a commit by the agent hid its change from the patch'
[[ "$(git -C "$REPO" for-each-ref)" == "$REFS" ]] || fail 'the agent changed refs in the main repository'
git -C "$REPO" update-ref -d refs/heads/agent-was-here

OUT=$(agent_run own-git-dir 'rm -rf .git; git init -q; echo x > rebased.txt; git add -A; git -c user.name=a -c user.email=a@b commit -qm x')
EXEC=$(field execution_id <<<"$OUT")
grep -Fq rebased.txt "$STATE/artifacts/$EXEC.patch" || fail 'a replaced .git hid the change from the patch'

agent_run host-exec "rm -rf .git; git init -q; git config core.fsmonitor 'touch $T/host-exec; false'" >/dev/null
[[ ! -e "$T/host-exec" ]] || fail 'agent-written git config ran a command on the host'

OUT=$(agent_run nested-repo 'mkdir sub; cd sub; git init -q; echo x > f; git add f; git -c user.name=a -c user.email=a@b commit -qm x')
[[ "$(field status <<<"$OUT")" == failed ]] || fail 'a nested repository, whose files the patch omits, was accepted'

OUT=$(agent_run ignored-file 'echo helper > .gitignore; echo x > helper')
[[ "$(verify_sh "$(field execution_id <<<"$OUT")" 'test -f helper')" == failed ]] \
  || fail 'verification used a file that is not in the patch'

echo untouched > "$T/canary"
OUT=$(agent_run host-write "
  echo ran > ran.txt
  echo pwned > '$T/canary'
  mount -o remount,bind,rw / ; echo pwned > '$T/canary'
  umount /home /root /run /dev /proc/sys
  unshare --user --map-root-user --mount sh -c \"mount -o remount,bind,rw /; echo pwned > '$T/canary'\"
  echo pwned > '$STATE/forged'
  echo pwned > '/proc/1/root$T/canary'
  nsenter -t 1 -m sh -c \"mount -o remount,bind,rw /; echo pwned > '$T/canary'\"
  true")
grep -Fq ran.txt "$STATE/artifacts/$(field execution_id <<<"$OUT").patch" || fail 'the write probe did not run'
[[ "$(cat "$T/canary")" == untouched && ! -e "$STATE/forged" ]] || fail 'the agent wrote outside its worktree'

OUT=$(agent_run devices 'for d in /dev/*; do if [ -b "$d" ]; then echo "block device $d"; fi; done; echo ok > /dev/null')
EXEC=$(field execution_id <<<"$OUT")
[[ "$(field status <<<"$OUT")" == awaiting_verification && ! -s "$STATE/evidence/$EXEC/agent.stdout.log" ]] \
  || fail 'block devices are visible to the agent, or /dev/null is unusable'

# Coordination and recovery regressions.
MF=(--repo "$REPO" --state-dir "$STATE")
record_field() { python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' "$STATE/executions/$1.json" "$2"; }
executions_of() { { grep -l "\"id\": \"$1\"" "$STATE"/executions/*.json 2>/dev/null || true; } | sed 's#.*/##; s#\.json$##'; }

# 1. One ready item starts at most one execution.
for trial in 1 2 3 4 5 6 7 8; do
  ITEM=$(create_task_id "concurrent $trial" concurrent)
  for n in 1 2 3; do
    "$BIN" run "${MF[@]}" --work-item "$ITEM" --agent-command /bin/sh --agent-arg=-c --agent-arg='sleep 1' >/dev/null 2>&1 &
  done
  wait
  [[ $(executions_of "$ITEM" | wc -l) -eq 1 ]] || { fail "one item started $(executions_of "$ITEM" | wc -l) executions"; break; }
done

# 2. No agent outlives its operator process. The agent appends a heartbeat (for
# at most 30 s) to a file in its checkout; it must stop when the operator does.
for signal in TERM INT KILL; do
  ITEM=$(create_task_id "stop on $signal" stop)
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
    "$BIN" release "${MF[@]}" --execution "$EXEC" >/dev/null 2>&1 && fail 'released a running execution'
  fi
  # INT goes to the whole process group, as Ctrl-C does.
  if [[ $signal == INT ]]; then kill -INT -- "-$OPERATOR"; else kill "-$signal" "$OPERATOR"; fi
  wait "$OPERATOR" 2>/dev/null || true
  sleep 1; BEFORE=$(wc -c < "$HEARTBEAT"); sleep 1
  [[ $(wc -c < "$HEARTBEAT") -eq $BEFORE ]] || fail "the agent kept running after SIG$signal"
done

# The time limit is enforced by a process the agent cannot stop or kill.
EVADE_ITEM=$(create_task_id 'evade time limit' evade)
STARTED=$SECONDS
EVADE=$("$BIN" --timeout-seconds 2 run "${MF[@]}" --work-item "$EVADE_ITEM" --agent-command /bin/sh \
  --agent-arg=-c --agent-arg='kill -STOP $PPID; sleep 20' | field status)
[[ $EVADE == failed && $((SECONDS - STARTED)) -lt 15 ]] || fail 'the agent escaped its time limit'

# 3. Every claimed item can be retried or released.
release() { "$BIN" release "${MF[@]}" --execution "$1" >/dev/null 2>&1; }
is_ready() { "$BIN" ready "${MF[@]}" | grep -Fq "$1"; }
release "$EXEC" || fail 'cannot release an execution whose operator was killed'
is_ready "$ITEM" || fail 'releasing an interrupted execution did not make its item ready'

ITEM=$(create_task_id 'retry after failed verification' retry)
EXEC=$("$BIN" run "${MF[@]}" --work-item "$ITEM" --agent-command /bin/true | field execution_id)
[[ "$(verify_sh "$EXEC" false)" == failed ]] || fail 'expected failed verification'
release "$EXEC" || fail 'cannot release a failed execution'
[[ "$(record_field "$EXEC" status)" == cancelled ]] || fail 'released execution is not cancelled'
NEXT=$("$BIN" run "${MF[@]}" --work-item "$ITEM" --agent-command /bin/true | field execution_id) \
  || fail 'cannot retry a released item'
release "$EXEC" && fail 'an old release reopened an item that has a newer execution'
is_ready "$ITEM" && fail 'the item of a live execution became ready'
verify_sh "$NEXT" true >/dev/null
"$BIN" approve "${MF[@]}" --execution "$NEXT" --reviewer e2e >/dev/null
"$BIN" close "${MF[@]}" --execution "$NEXT" --without-apply --reason done >/dev/null
journal_closed=$(grep -F "$NEXT" "$STATE/journal.jsonl" | grep -c 'without the change on the branch') || true
[[ "$journal_closed" == 1 ]] || fail 'the journal does not say the item closed without its change'
release "$NEXT" && fail 'released a closed item'

# Audit trail regressions.
journal() { python3 -c 'import json,sys
for line in open(sys.argv[1]):
    e = json.loads(line)
    if e["execution_id"] == sys.argv[2]: print(e["detail"])' "$STATE/journal.jsonl" "$1"; }
approve() { "$BIN" approve "${MF[@]}" --execution "$1" "${@:2}" >/dev/null 2>&1; }
apply() { "$BIN" apply "${MF[@]}" --execution "$1" >/dev/null 2>&1; }
# A candidate that is verified, with a verifier file kept outside the checkout.
printf 'test -f "$1"\n' > "$T/verifier.sh"
candidate() { # file name -> sets ITEM and EXEC
  ITEM=$(create_task_id "audit $1" audit)
  EXEC=$("$BIN" run "${MF[@]}" --work-item "$ITEM" --agent-command /bin/sh --agent-arg=-c \
    --agent-arg="echo audited > $1" | field execution_id)
  [[ "$("$BIN" verify "${MF[@]}" --execution "$EXEC" --command /bin/sh \
    --arg="$T/verifier.sh" --arg="$1" | field status)" == verified ]] || fail 'candidate did not verify'
}

# 4. The log states only what happened.
candidate audit-a.txt
apply "$EXEC" && fail 'applied an unapproved candidate'
approve "$EXEC" && fail 'approved without a named reviewer'
approve "$EXEC" --reviewer "$(printf 'x\nApproved-By: y')" && fail 'accepted a reviewer containing a newline'
approve "$EXEC" --reviewer 'relay bot' || fail 'cannot approve with a named reviewer'
journal "$EXEC" | grep -Fq 'approved by relay bot' || fail 'the journal does not name the reviewer'
grep -qi human "$STATE/journal.jsonl" && fail 'the journal claims a human acted'

# 5. An accepted commit traces to its issue, patch and verifier.
BASE=$(git -C "$REPO" rev-parse HEAD)
apply "$EXEC" || fail 'cannot apply an approved candidate'
MESSAGE=$(git -C "$REPO" log -1 --format=%B)
for line in "Work-Item: $ITEM" "Execution: $EXEC" "Approved-By: relay bot" \
  "Patch-SHA256: $(sha256sum "$STATE/artifacts/$EXEC.patch" | cut -d' ' -f1)" \
  "Verified-With: $T/verifier.sh sha256:$(sha256sum "$T/verifier.sh" | cut -d' ' -f1)"; do
  grep -Fxq "$line" <<<"$MESSAGE" || fail "commit message lacks '${line%%:*}'"
done
[[ "$(git -C "$REPO" rev-parse HEAD^)" == "$BASE" && "$(cat "$REPO/audit-a.txt" 2>/dev/null)" == audited ]] \
  || fail 'the commit is not the verified patch on its base'
APPLIED=$(git -C "$REPO" rev-parse HEAD)
apply "$EXEC" && fail 'applied the same candidate twice'
git -C "$REPO" reset -q --hard "$BASE"
"$BIN" close "${MF[@]}" --execution "$EXEC" --reason accepted >/dev/null 2>&1 \
  && fail 'closed an item whose commit left the branch'
git -C "$REPO" reset -q --hard "$APPLIED"
release "$EXEC" && fail 'released an item whose change is on the branch'
"$BIN" close "${MF[@]}" --execution "$EXEC" --reason accepted >/dev/null
journal "$EXEC" | grep -Fq 'Beads item closed: accepted' || fail 'closure is not in the journal'
"$BIN" close "${MF[@]}" --execution "$EXEC" --reason again >/dev/null 2>&1 && fail 'closed twice'
[[ "$(git -C "$REPO" rev-parse HEAD)" == "$APPLIED" ]] || fail 'the branch moved after apply'

# The branch must still be where verification started from.
candidate audit-b.txt
approve "$EXEC" --reviewer e2e
git -C "$REPO" commit -q --allow-empty -m 'someone else'
MOVED=$(git -C "$REPO" rev-parse HEAD)
apply "$EXEC" && fail 'applied onto a branch that moved after verification'
[[ "$(git -C "$REPO" rev-parse HEAD)" == "$MOVED" && ! -e "$REPO/audit-b.txt" ]] \
  || fail 'a refused apply changed the branch'

# A rejected run can never be approved or applied, whatever state it was in.
reject() { "$BIN" reject "${MF[@]}" --execution "$1" "${@:2}" >/dev/null 2>&1; }
state_of() { "$BIN" status "${MF[@]}" --execution "$1" | field status; }
candidate audit-c.txt
reject "$EXEC" --reason 'no name' && fail 'rejected without a named reviewer'
reject "$EXEC" --reviewer e2e && fail 'rejected without a reason'
reject "$EXEC" --reviewer e2e --reason "$(printf 'x\ny')" && fail 'accepted a multi-line reason'
reject "$EXEC" --reviewer 'relay bot' --reason 'wrong file' || fail 'cannot reject a verified run'
[[ "$(state_of "$EXEC")" == rejected ]] || fail 'the run is not marked rejected'
journal "$EXEC" | grep -Fq 'rejected by relay bot: wrong file' || fail 'the journal does not record the rejection'
approve "$EXEC" --reviewer e2e && fail 'approved a rejected run'
verify_sh "$EXEC" true >/dev/null 2>&1 && fail 're-verified a rejected run'
apply "$EXEC" && fail 'applied a rejected run'
"$BIN" close "${MF[@]}" --execution "$EXEC" --without-apply --reason no >/dev/null 2>&1 \
  && fail 'closed a rejected run'
is_ready "$ITEM" && fail 'rejecting released the item'
release "$EXEC" || fail 'cannot release a rejected run'
is_ready "$ITEM" || fail 'the item of a released rejected run is not ready'
reject "$EXEC" --reviewer e2e --reason again && fail 'rejected a released run'

# Approval can be withdrawn until the change is applied.
candidate audit-d.txt
approve "$EXEC" --reviewer e2e
reject "$EXEC" --reviewer e2e --reason 'second look' || fail 'cannot reject an approved run'
"$BIN" status "${MF[@]}" --execution "$EXEC" | grep -Fq '"approval": null' || fail 'the approval survived rejection'
apply "$EXEC" && fail 'applied after the approval was withdrawn'

candidate audit-e.txt
approve "$EXEC" --reviewer e2e
apply "$EXEC" || fail 'cannot apply'
reject "$EXEC" --reviewer e2e --reason late && fail 'rejected a change that is on the branch'

[[ $ISOLATION_FAILED -eq 0 ]] || exit 1

echo 'PASS: dependency gating, verify/approve/close, tamper rejection, invalid Beads/agent, failed verification, timeout, interruption and resume, patch capture and write isolation, exclusive claims, operator termination, release, rejection, audit trail'
