# shellcheck shell=bash
# Shared setup for the end-to-end scenarios. Source it at the top of each one.
#
# Every scenario gets its own Git repository ($REPO) and state directory
# ($STATE) under $T. A scenario ends with `done_testing`, and passes if it gets
# there without a failed command or a call to `fail`. On failure $T is kept.
set -Eeuo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
BIN=${MANUFAKTUR_BIN:-"$ROOT/target/debug/manufaktur"}
SCENARIO=$(basename "$0" .sh)
FAILED=0
DONE=0

# Under /var/tmp because the sandbox hides /tmp, /home, /root and /run: an
# isolation check against a canary there would pass without proving anything.
T=$(mktemp -d "${E2E_ROOT:-/var/tmp}/manufaktur-e2e.XXXXXX")
case "$T" in /tmp/*|/home/*|/root/*|/run/*) echo 'set E2E_ROOT outside hidden directories' >&2; exit 1 ;; esac
REPO="$T/repo"
STATE="$T/state"
MF=(--repo "$REPO" --state-dir "$STATE")
RUN_PID=''

finish() {
  local result=$?
  if [[ -n "$RUN_PID" ]]; then
    kill -KILL "$RUN_PID" 2>/dev/null || true
    wait "$RUN_PID" 2>/dev/null || true
  fi
  if [[ $result -eq 0 && $DONE -eq 0 ]]; then
    echo "$SCENARIO: ended without done_testing" >&2
    result=1
  fi
  if [[ $result -eq 0 ]]; then
    rm -rf "$T"
  else
    echo "$SCENARIO: files kept at $T" >&2
  fi
  exit "$result"
}
trap finish EXIT
trap 'echo "$SCENARIO: ${BASH_SOURCE[0]##*/} line $LINENO: $BASH_COMMAND" >&2' ERR

# Record a failed expectation and carry on.
fail() { echo "$SCENARIO: $*" >&2; FAILED=1; }

# The last line of every scenario.
done_testing() { DONE=1; exit "$FAILED"; }

# manufaktur against this scenario's repository and state.
mf() { "$BIN" "$@" "${MF[@]}"; }

# Read a field, such as `status` or `work_item.id`, from JSON on stdin.
field() {
  python3 -c 'import json,sys
value = json.load(sys.stdin)
for key in sys.argv[1].split("."):
    value = value[key]
print(value)' "$1"
}

create_task() { # title, description -> work item ID
  mf create --title "$1" --description "$2" | awk '{print $NF}'
}
is_ready() { mf ready | grep -Fq "$1"; }
record_status() { mf status --execution "$1" | field status; }
record_field() { field "$2" < "$STATE/executions/$1.json"; }
executions_of() { # work item ID -> its execution IDs
  { grep -l "\"id\": \"$1\"" "$STATE"/executions/*.json 2>/dev/null || true; } | sed 's#.*/##; s#\.json$##'
}
journal() { # execution ID -> its journal lines
  python3 -c 'import json,sys
for line in open(sys.argv[1]):
    e = json.loads(line)
    if e["execution_id"] == sys.argv[2]: print(e["detail"])' "$STATE/journal.jsonl" "$1"
}

agent_run() { # title, shell script -> execution record
  local item
  item=$(create_task "$1" "$1")
  mf run --work-item "$item" --agent-command /bin/sh --agent-arg=-c --agent-arg="$2"
}
verify_sh() { # execution ID, shell script -> resulting status
  mf verify --execution "$1" --command /bin/sh --arg=-c --arg="$2" | field status
}
approve() { mf approve --execution "$1" "${@:2}" >/dev/null 2>&1; }
apply() { mf apply --execution "$1" >/dev/null 2>&1; }
reject() { mf reject --execution "$1" "${@:2}" >/dev/null 2>&1; }
release() { mf release --execution "$1" >/dev/null 2>&1; }

# A run that has passed verification with a verifier kept outside the checkout.
candidate() { # file name -> sets ITEM and EXEC
  printf 'test -f "$1"\n' > "$T/verifier.sh"
  ITEM=$(create_task "audit $1" audit)
  EXEC=$(mf run --work-item "$ITEM" --agent-command /bin/sh --agent-arg=-c \
    --agent-arg="echo audited > $1" | field execution_id)
  [[ "$(mf verify --execution "$EXEC" --command /bin/sh \
    --arg="$T/verifier.sh" --arg="$1" | field status)" == verified ]] || fail 'candidate did not verify'
}

mkdir -p "$REPO"
git -C "$REPO" init -q
git -C "$REPO" config user.email test@example.invalid
git -C "$REPO" config user.name 'Manufaktur E2E'
printf 'base\n' > "$REPO/README.md"
git -C "$REPO" add README.md
git -C "$REPO" commit -qm base
mf init >/dev/null
