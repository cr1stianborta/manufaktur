#!/usr/bin/env bash
# What an agent can and cannot touch, and what the patch contains.
source "$(dirname "$0")/lib.sh"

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

OUT=$(agent_run proc-sys 'for p in /proc/sys /proc/sysrq-trigger; do
  [ ! -e $p ] || awk -v p=$p '"'"'$5 == p { options = $6 } END { if (options !~ /^ro/) print p " is writable" }'"'"' /proc/self/mountinfo
done')
[[ "$(field status <<<"$OUT")" == awaiting_verification && ! -s "$STATE/evidence/$(field execution_id <<<"$OUT")/agent.stdout.log" ]] \
  || fail '/proc/sys or /proc/sysrq-trigger is not read-only'

done_testing
