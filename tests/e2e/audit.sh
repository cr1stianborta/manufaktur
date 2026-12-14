#!/usr/bin/env bash
# The journal states what happened, and a commit traces to its task, patch and verifier.
source "$(dirname "$0")/lib.sh"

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
mf close --execution "$EXEC" --reason accepted >/dev/null 2>&1 \
  && fail 'closed an item whose commit left the branch'
git -C "$REPO" reset -q --hard "$APPLIED"
release "$EXEC" && fail 'released an item whose change is on the branch'
mf close --execution "$EXEC" --reason accepted >/dev/null
journal "$EXEC" | grep -Fq 'Beads item closed: accepted' || fail 'closure is not in the journal'
mf close --execution "$EXEC" --reason again >/dev/null 2>&1 && fail 'closed twice'
[[ "$(git -C "$REPO" rev-parse HEAD)" == "$APPLIED" ]] || fail 'the branch moved after apply'

# The branch must still be where verification started from.
candidate audit-b.txt
approve "$EXEC" --reviewer e2e
git -C "$REPO" commit -q --allow-empty -m 'someone else'
MOVED=$(git -C "$REPO" rev-parse HEAD)
apply "$EXEC" && fail 'applied onto a branch that moved after verification'
[[ "$(git -C "$REPO" rev-parse HEAD)" == "$MOVED" && ! -e "$REPO/audit-b.txt" ]] \
  || fail 'a refused apply changed the branch'

done_testing
