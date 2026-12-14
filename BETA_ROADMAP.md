# Beta roadmap

_Assessed 2026-12-13._

## Target

An invite-only beta for one small, trusted engineering team: Beads tasks, configurable agents under Manufaktur's control, on a team-managed Linux VM of the Rocky family, with GitHub as the repository provider. Nothing is merged or deployed automatically. It is for learning, not a hosted service or a hardened security product.

## Where it stands

**Not ready.** One operator can take a task from ready to a traceable commit with a scripted agent. **No real agent has run**, because the sandbox has no path to a model.

| Invariant the beta needs | State |
|---|---|
| A ready task starts at most one run | Holds, within one state directory |
| No agent outlives its operator process | Holds |
| An agent writes only its checkout | Holds |
| What is verified is what is applied | Holds |
| Every claimed task can be retried or released | Holds |
| An applied commit traces to task, patch, verifier and approver | Holds for `apply`; names are not authenticated |
| A dependent task starts only after its blocker's change is on the branch | Holds at `close`, unless overridden with `--without-apply`; not if `bd` is used directly |
| A reviewer can reject | Holds: `reject` is final for that run; names are not authenticated |
| An agent can reach a model and nothing else | **Missing** |
| The gates run on every change, on the target OS | CI on Ubuntu and on Rocky 9 userland; **not yet on a Rocky kernel with SELinux** |
| A run cannot exhaust the host | **Missing:** only a time limit |
| State can be backed up and restored | **Missing** |

Evidence so far: the end-to-end suite passes as root and non-root on Ubuntu 24.04. A relay rehearsal of the eight-task scenario passed, with code written outside Manufaktur and replayed into the sandbox. It predates `apply` and is not the acceptance test.

## Path

Small steps, in order. Each ends with a check that can fail.

### 1. Guard what exists

- Done: CI runs format, lint, unit tests and the end-to-end scenarios on every push. Requiring it to pass before a merge is a repository setting.
- Done: CI runs the checks in a Rocky 9.9 container as an unprivileged user.
- Run `scripts/check.sh` on the target VM, for its kernel and SELinux. It needs coreutils 8.31, so Rocky 8's stock tools are too old.

**Done when:** a change that breaks an invariant cannot be merged unnoticed, and the suite passes on the target VM.

### 2. Close the chain

- Done: `close` requires the patch to be on the branch, unless `--without-apply` is passed.
- Done: `reject --reviewer <name> --reason <text>`.

**Done when:** tests show a dependent task cannot start without its blocker's change (done), and a rejected run cannot be approved or applied (done).

### 3. Run a real agent

- A model broker that carries inference requests only and keeps the credential outside the sandbox.
- One pinned agent adapter and model.
- Log requests, responses and usage, redacted.
- Add UI selectors to the [acceptance test](docs/acceptance/real-model-multi-task-test.md), then implement its harness and verifiers.

**Done when:** all eight tasks pass with a real model, and a test shows the agent can reach nothing but the broker.

### 4. Make it operable

- `list`, `stop` and worktree cleanup.
- CPU, memory and disk limits.
- Hide the state directory and other secrets from the sandbox wherever they are.
- Install, upgrade, backup and restore, with a restore actually exercised.
- Decide whether `bd` telemetry must be disabled.
- Written threat model and a licence file.

**Done when:** someone who did not build it can install, run, recover and restore it from the docs.

### 5. Pilot

One design-partner team, one representative week. Collect completion rate, verification failures, recovery time and reported friction, not source code or prompts.

**Done when:** the week ends without lost data or an unexplained approval.

## Decision needed before step 4

**Question:** should the first beta be the command line on one shared VM, with no service?

**Objections:** the [beta contract](docs/decisions/0001-beta-contract.md) accepts a shared `dev@root` application sign-in, which implies a service with access checks. Without one, anyone with a shell on the service account can edit records. Building the service later is rework.

**Answer (proposed, not decided):** yes, for a trusted team. One unprivileged service account on one VM; agents and verifiers on the same VM; state in files and embedded Beads. `dev@root` then means access to that account. This drops the service, shared database and worker VMs from the beta. Participants must be told the audit trail is not tamper-evident.

If the answer is no, a service, a shared state store, sign-in and worker placement go between steps 3 and 4, and the contract's open decisions must be settled first.

Also open: how GitHub credentials are granted without exposing them to agents, and which Rocky release is supported. Steps 1 to 3 depend on neither the service question nor these, except that step 1 needs the release.

## Not in the first beta

Agent marketplace, agent-to-agent delegation, automatic merge or deploy, broad credential brokering, multi-region scheduling, custom issue tracking, multiple hosting modes.

## Ready to invite the team

- Every invariant in the table above holds, or its gap is written down and accepted.
- The acceptance test passes with a real model on the target VM.
- A restore has been exercised.
- Participants have read the threat model and the sandbox limits.
