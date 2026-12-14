#!/usr/bin/env bash
# A rejected run can never be approved or applied.
source "$(dirname "$0")/lib.sh"

# A rejected run can never be approved or applied, whatever state it was in.
candidate audit-c.txt
reject "$EXEC" --reason 'no name' && fail 'rejected without a named reviewer'
reject "$EXEC" --reviewer e2e && fail 'rejected without a reason'
reject "$EXEC" --reviewer e2e --reason "$(printf 'x\ny')" && fail 'accepted a multi-line reason'
reject "$EXEC" --reviewer 'relay bot' --reason 'wrong file' || fail 'cannot reject a verified run'
[[ "$(record_status "$EXEC")" == rejected ]] || fail 'the run is not marked rejected'
journal "$EXEC" | grep -Fq 'rejected by relay bot: wrong file' || fail 'the journal does not record the rejection'
approve "$EXEC" --reviewer e2e && fail 'approved a rejected run'
verify_sh "$EXEC" true >/dev/null 2>&1 && fail 're-verified a rejected run'
apply "$EXEC" && fail 'applied a rejected run'
mf close --execution "$EXEC" --without-apply --reason no >/dev/null 2>&1 \
  && fail 'closed a rejected run'
is_ready "$ITEM" && fail 'rejecting released the item'
release "$EXEC" || fail 'cannot release a rejected run'
is_ready "$ITEM" || fail 'the item of a released rejected run is not ready'
reject "$EXEC" --reviewer e2e --reason again && fail 'rejected a released run'

# Approval can be withdrawn until the change is applied.
candidate audit-d.txt
approve "$EXEC" --reviewer e2e
reject "$EXEC" --reviewer e2e --reason 'second look' || fail 'cannot reject an approved run'
mf status --execution "$EXEC" | grep -Fq '"approval": null' || fail 'the approval survived rejection'
apply "$EXEC" && fail 'applied after the approval was withdrawn'

candidate audit-e.txt
approve "$EXEC" --reviewer e2e
apply "$EXEC" || fail 'cannot apply'
reject "$EXEC" --reviewer e2e --reason late && fail 'rejected a change that is on the branch'

done_testing
