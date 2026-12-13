# Manufaktur

A Rust prototype for the [Beads](https://github.com/gastownhall/beads) work graph and an independently controlled agent runtime. Beads tracks work; Manufaktur records and controls execution, artifact identity, verification, and explicit approval.

The project follows the prototype plan's boundaries: one local runtime, Beads through its supported `bd` CLI, a separate runtime journal, a restricted execution target, exact-artifact verification, and human approval. A closed Beads item is not treated as verified or approved.

## MVP vertical slice

The implementation demonstrates a repository-change task: initialize persistent Beads state, inspect and select ready items, launch a configurable external agent in an isolated checkout, persist state for restart without conversation history, capture a patch, run an independent verification command against that patch, and bind approval to its digest. It does not merge or publish automatically.

The agent interface is a child process. A fake agent is used for deterministic tests; no particular coding agent or model is built into Manufaktur.

## Prerequisites

- Rust toolchain 1.89 or newer.
- Beads CLI **v1.4.0** (`bd`). The adapter is pinned and tested against this release; verify changes before upgrading it.
- Git, `sha256sum`, Bash, and Python 3.
- `setpriv` (util-linux) and `env --default-signal` (coreutils 8.31 or newer).
- Linux `unshare` with unprivileged user, mount, PID, and network namespaces enabled.

Beads v1.4.0 uses embedded Dolt storage by default. Install Beads from its official release and verify the release checksum; then initialize state in a persistent control directory:

```sh
cargo build
cargo run -- init --repo . --state-dir "$HOME/.local/state/manufaktur"
cargo run -- ready --repo . --state-dir "$HOME/.local/state/manufaktur"
```

The runtime stores Beads data under `<state-dir>/.beads`, execution records and an append-only transition journal under `<state-dir>/`, and task worktrees under `<state-dir>/worktrees/`. Keep this directory persistent across agent restarts and outside disposable workspaces.

## Testing

Run formatting, compilation, and unit tests with:

```sh
cargo fmt -- --check
cargo check
cargo test
```

Run the Beads lifecycle integration test on Linux with Beads v1.4.0, Git, and user namespaces enabled:

```sh
scripts/test-e2e.sh
```

The script creates a temporary Git repository and Beads database. It checks dependency gating, verification, approval, explicit closure, tamper rejection, interruption/resume, unsupported Beads versions, invalid agent commands, failed verification, and timeouts. It uses a fake shell agent. Temporary test state is removed on success and retained on failure.

## Intended operator flow

```sh
# Create a Beads task (or create it with bd directly)
cargo run -- create --repo . --state-dir "$HOME/.local/state/manufaktur" \
  --title "Fix a small bug" --description "Describe the expected behavior and tests."

# Connect dependent work, then inspect ready items
cargo run -- depend --repo . --state-dir "$HOME/.local/state/manufaktur" \
  --child <dependent-id> --parent <blocker-id>
cargo run -- ready --repo . --state-dir "$HOME/.local/state/manufaktur"
cargo run -- run-ready --repo . --state-dir "$HOME/.local/state/manufaktur" \
  --agent-command /usr/bin/my-agent \
  --agent-arg '{prompt}' --agent-arg '{workdir}'

# Verify the exact artifact, then explicitly approve it
cargo run -- verify --state-dir "$HOME/.local/state/manufaktur" \
  --execution <execution-id> --command ./run-tests.sh
cargo run -- approve --state-dir "$HOME/.local/state/manufaktur" \
  --execution <execution-id> --reviewer "<your name>"
# Commit the approved patch on the checked-out branch
cargo run -- apply --state-dir "$HOME/.local/state/manufaktur" \
  --execution <execution-id>
# Close the Beads item only after explicit approval
cargo run -- close --state-dir "$HOME/.local/state/manufaktur" \
  --execution <execution-id> --reason "verified and approved"
```

The CLI supports initialization, ready-item inspection and selection, task creation and dependencies, execution, resume, verification, approval, apply, status, release, and explicit Beads closure. Consult `cargo run -- --help` and each subcommand's `--help` for flags. Agent arguments are passed as argv elements, not interpolated through a shell. The `{prompt}`, `{workdir}`, `{task_id}`, and `{execution_id}` placeholders are expanded by the runtime; task details are also supplied through `MANUFAKTUR_TASK_PROMPT` and `MANUFAKTUR_TASK_ID`.

## Audit trail

The journal records each approval with the declared reviewer and each closure. The reviewer name is not authenticated, and the records are plain files that anyone with write access to the state directory can change.

Verification records the SHA-256 of the command and of each argument that names a file; files those load are not covered. `apply` commits the approved patch with `Work-Item`, `Execution`, `Patch-SHA256`, `Verified-With` and `Approved-By` trailers. It refuses if the branch has moved since the run started, so parallel runs from one commit must be applied one at a time and the others rerun. A change committed by other means carries none of this.

## Recovery

One ready item starts at most one execution per state directory. The sandboxed program is killed when the `manufaktur` process that started it ends, however it ends.

A failed, interrupted, or unwanted execution keeps its Beads item claimed. `release --execution <id>` cancels it and makes the item ready again; its logs and checkout are kept. Release is refused while the execution is in use, when a newer execution holds the item, and when the item is closed. To continue an interrupted execution instead, use `resume`.

## Prototype sandbox boundary

The initial Linux target uses `unshare` user, mount, PID, and network namespaces, an isolated task checkout, a temporary sandbox home/root, and a cleared environment (no inherited host credentials). The network namespace is disabled by default. The sandboxed process can write only its checkout and private temporary filesystems; the rest of the host, including the main repository and runtime state, is mounted read-only, `/dev` holds only basic character devices, and a nested user namespace prevents the process from undoing those mounts. It therefore cannot commit inside its checkout.

The artifact is the difference between the commit the run started from and the files in the checkout, computed without reading the checkout's Git metadata. Verification runs in a fresh checkout of that commit with the patch applied, so ignored and other uncaptured files are not available to the verifier. Candidates containing new or changed nested Git repositories are refused.

This is prototype-grade isolation, **not** a hardened boundary against kernel exploits. The sandbox can still **read** host files outside `/home`, `/root`, `/run`, and `/tmp`, including other executions' state if the state directory is elsewhere. The current approach also means an agent executable and any required runtime files must be available outside the hidden host home directory; passing credentials or permitting model-provider network access requires explicit, separately designed grants.

## Current non-goals

No custom issue tracker or workflow DSL, distributed scheduler/consensus, multi-agent swarm, custom agent/model, IDE integration, automatic merge, hosted control plane, or claim that Beads completion proves correctness. Stronger isolation (gVisor/microVM), broader capability mediation, and formal Lean modelling follow only after the local execution/recovery/assurance loop works.
- Git and `sha256sum`.
- Bash and Python 3 for the end-to-end test script.
