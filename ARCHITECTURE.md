# Architecture

One process per command, one host, files on disk. There is no server or daemon.

## Invariants

The design is these rules. The scenarios in `tests/e2e/` cover them, except the per-execution lock, which has no direct test.

| Rule | Enforced by |
|---|---|
| A ready task starts at most one run | A file lock around "check ready, then claim" |
| Only one process changes a run at a time | A per-execution file lock |
| An agent ends when its `manufaktur` process ends | A supervisor outside the sandbox |
| An agent writes only its checkout | Read-only mounts it cannot undo |
| The patch is everything the agent changed, relative to the start commit | Diff computed without the checkout's Git metadata |
| What is verified is what can be applied | Verification in a fresh checkout of start commit plus patch |
| A task closes only with its change on the branch, unless the operator passes `--without-apply` | An ancestry check at `close` |
| A rejected run is never approved or applied | `rejected` leads only to `cancelled` |
| Approval is for one exact patch | SHA-256 digest, checked again at `approve`, `apply` and `close` |

The claim lock covers one state directory. Claims and closures made with `bd` directly bypass these rules. The ancestry check happens at `close`; resetting or switching the branch afterwards is not detected.

## Components

```text
src/
  main.rs       runs one command and prints the result
  cli.rs        command-line arguments
  runtime/      the lifecycle, one module per stage
    execute.rs    run, run-ready
    review.rs     verify, approve, reject
    deliver.rs    apply, close
    recover.rs    resume, release
    artifact.rs   the patch: capture, digest, rebuild a checkout
  state/        records and legal status changes (record.rs); files, journal, locks (store.rs)
  sandbox/      launcher (mod.rs) and the two shell scripts it runs
  beads.rs      adapter for the bd CLI
  git.rs        wrappers over the git command
tests/e2e/      one scenario per file, shared setup in lib.sh
```

Beads is authoritative for tasks and dependencies. Manufaktur is authoritative for runs, verification and approval. A closed task is not proof that its run was verified.

## Lifecycle

```mermaid
stateDiagram-v2
    [*] --> created
    created --> prepared: checkout added
    prepared --> running: task claimed
    running --> awaiting_verification: agent exits 0
    running --> failed: agent fails
    running --> interrupted: resume --assume-stopped
    interrupted --> running
    awaiting_verification --> verified: verify passes
    awaiting_verification --> failed: verify fails
    verified --> approved: approve
    verified --> awaiting_verification: patch changed or re-verify
    approved --> awaiting_verification: patch changed or re-verify
    failed --> cancelled: release
    awaiting_verification --> rejected: reject
    verified --> rejected: reject
    approved --> rejected: reject
    rejected --> cancelled: release
```

`release` also cancels any other run that is not yet applied or closed. `apply` and `close` leave the status at `approved` and add a commit or closure to the record, which then becomes final.

## State directory

```text
.beads/                  Beads database (embedded Dolt)
executions/<id>.json     one record per run
journal.jsonl            appended on every change
artifacts/<id>.patch     captured patch
evidence/<id>/           agent and verifier output
worktrees/<id>/          agent checkouts, kept after the run
locks/                   claim and execution locks
```

## Sandbox

Agents and verifiers run in new user, mount, PID and network namespaces.

- The host is mounted read-only. `/tmp`, `/home`, `/root` and `/run` are replaced by private temporary filesystems.
- `/dev` holds only basic character devices.
- A nested user namespace locks the mounts.
- The environment is cleared and there is no network.
- `timeout` is PID 1 of the sandbox and enforces the time limit.

**Not protected:** kernel exploits; reading host files outside the hidden directories; use of CPU, memory and disk.

## Audit

Commits made by `apply` carry `Work-Item`, `Execution`, `Patch-SHA256`, `Verified-With` and `Approved-By` trailers. `Verified-With` hashes the verifier command and files passed as arguments, not files those load.

Reviewer names are declared, not authenticated. Records are plain files: anyone with write access to the state directory can change them.
