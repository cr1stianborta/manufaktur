# Beta roadmap

## Beta target

Deliver an invite-only beta for one small engineering team to coordinate repository-change work through Beads and run configurable agents under Manufaktur's control. The initial deployment target is a team-managed Linux VM, with Rocky Linux as the intended OS family. The first slice uses GitHub and a shared application account labelled `dev@root`.

The beta keeps the current product boundary: Beads remains the work graph; Manufaktur owns execution lifecycle, constrained agent authority, durable recovery, artifact identity, verification, and human approval. Work is not merged or deployed automatically. The beta is for learning with a small team, not a general hosted service or a hardened security product.

The current repository is a single-machine Rust CLI prototype. It already supports Beads v1.4.0, a configurable child-process agent, Linux namespace isolation, durable execution records, resume, artifact-digest verification and approval, and explicit Beads closure. Its sandbox is prototype-grade. Its local state and filesystem worktrees do not yet provide shared multi-user coordination.

## Confirmed decisions and open questions

The initial target is one team on a team-managed Linux VM, Rocky Linux family, with GitHub as the only repository provider. The shared application account `dev@root` is accepted for the beta. It records activity only at account level, not which teammate acted. This label does not mean the service or agents should run as Linux root. Corporate identity remains a later direction. See [the beta contract decision record](docs/decisions/0001-beta-contract.md).

The agent and verifier placement is undecided: they may run on the control VM or on separate worker VM(s). Shared-state ownership and backup, GitHub credential handling, supported Rocky Linux release, and packaging also remain open. Resolve these before building the service execution layer. Milestone 1 can proceed independently.

Do not build multiple deployment modes, multiple identity providers, or general-purpose credential brokering for the first beta.

## Milestones and exit gates

### 0. Agree on the beta contract

**Deliver:** a short architecture decision record for deployment and state ownership; a team/user/role model; supported repository and Linux assumptions; and a beta threat model that names what the namespace sandbox does and does not protect against.

**Exit gate:** the team can explain where state lives, who can start and approve work, what code and credentials an agent can access, and how to stop a compromised or stuck execution. Any decision that changes the current local-first CLI should be explicit before implementation.

### 1. Make the single-user execution loop reliable

**Deliver:** repeatable automated tests for init, dependency gating, claim, run, verify, approval, close, tamper invalidation, and interrupted-run recovery. Add tests for Beads CLI/version incompatibility, invalid agent commands, timeout, failed verification, and persistence across process restart. Make execution transitions and failure reasons easy to inspect. Add safe handling for stale work claims and cleanup of abandoned worktrees.

**Progress:** `scripts/test-e2e.sh` covers dependency gating, run-ready selection, verification, approval, explicit closure, tamper rejection, interruption/resume, unsupported Beads versions, invalid agent commands, failed verification, and timeouts. CI integration and further failure-path cases remain open.

**Exit gate:** CI runs formatting, build, unit tests, and an isolated Beads end-to-end suite. A failed or interrupted operation leaves a recoverable record and never silently marks work complete. Approval and closure continue to be rejected if the artifact digest changes.

### 2. Add a shared team workspace and coordination

**Deliver:** one team-scoped workspace; shared `dev@root` sign-in; GitHub and Beads configuration for that workspace; and durable coordination so concurrent operators cannot start duplicate executions for the same ready item. Record the shared principal and each action, while making clear that the system cannot attribute an action to an individual teammate.

Start with one team and one supported deployment model. Keep access checks on the service-side execution path, not only in the CLI. Fine-grained per-person roles depend on distinct accounts and are outside the shared-account beta.

**Exit gate:** at least two team operators can work concurrently through the shared account. Workspace data is inaccessible outside the team deployment. Conflicting claims are handled deterministically and recorded. Audit entries identify `dev@root`, not the individual operator.

### 3. Run agents as isolated, recoverable executions

**Deliver:** a service-managed execution lifecycle with per-run working copies, bounded CPU/memory/disk/time, process-tree termination, safe restart recovery, and durable logs. Keep the network disabled by default. Mediate any repository fetch or other permitted network access outside the agent's unrestricted authority. Pin and report supported agent/runtime versions.

Treat the current Linux namespace runner as a prototype boundary, not as sufficient isolation for arbitrary untrusted agents on a shared host. Before inviting external teams, select and implement an isolation level appropriate to the stated threat model, or limit beta agents and infrastructure to trusted, controlled use. Do not pass host credentials into the sandbox.

**Exit gate:** parallel executions cannot write outside their own worktrees or access another team's data. Operators can stop an execution, identify its shared-account actor and state, recover or abandon it safely, and account for its resource use. Sandbox escape and cross-workspace access tests pass for the chosen beta boundary.

### 4. Make verification and approval team-grade

**Deliver:** verifiers run against the exact saved candidate artifact in a controlled environment; evidence records the command, result, time, and artifact digest; reviewers see the diff and evidence before approval; and approval records the shared `dev@root` principal and scope. Any artifact change invalidates verification and approval. Keep approval human-triggered, while recognizing that a shared login cannot prove which teammate approved.

Keep Beads closure explicit and downstream of approval. Record the shared principal that requested closure and the result. Do not add automatic merge or deployment to the beta.

An eight-task real-model acceptance-test design is drafted in `docs/acceptance/real-model-multi-task-test.md`. It exercises cumulative local web-app work through Beads, the narrow model broker, per-task verification and approval, and retained redacted run logs. The run itself remains gated on target VM specifications and the corresponding model/broker/agent choices; no provider or app stack is assumed by the design.

**Exit gate:** one team operator can execute and another can review through the shared account. The system refuses approval or closure when evidence is missing, stale, or for a different artifact. The audit trail reconstructs the decision and its artifact, but attributes it only to `dev@root`.

### 5. Operate a small-team beta

**Deliver:** installation and upgrade instructions for the chosen deployment model; workspace setup and teardown; tested backup and restore; health and capacity indicators; searchable execution logs; version and migration policy; and a clear incident, vulnerability-reporting, and support process. Add alerts for failed executions, exhausted capacity, stale claims, and backup failures.

Invite one small design-partner team first. Keep onboarding controlled and review access before adding another team. Collect task completion rate, time to recover interrupted work, verification failure rate, duplicate-claim incidents, and operator-reported friction. Avoid collecting agent prompts or source code for product analytics unless the team explicitly opts in.

**Exit gate:** the team completes a representative week of work without data loss or unresolved authorization failures. A restore exercise succeeds. Every execution has an execution ID and a complete artifact, verification, and approval history under the shared principal. Known limits and a rollback path are documented.

## Beta acceptance checklist

- Multiple team operators can use the shared `dev@root` account to access one team workspace; data remains inside the team-managed deployment.
- Beads remains the source of task/dependency state; Manufaktur remains authoritative for execution and approval state.
- Ready work cannot be claimed twice by concurrent operators.
- Every run has a durable execution ID, shared-account actor, lifecycle state, bounded authority, resource/time limits, logs, and a recoverable worktree.
- Verification is independent of agent success and is tied to an immutable artifact digest.
- Human approval is recorded under `dev@root` and is invalidated by any artifact change; individual attribution is not available in this beta.
- Beads closure happens only after the configured approval gate and an explicit closure action.
- Backup, restore, upgrade, stop, and incident procedures have been exercised.
- The beta threat model and known sandbox limitations are visible to every participant.

## Keep out of the first beta

Do not add a general agent marketplace, arbitrary agent-to-agent delegation, automatic merge or deploy, broad provider credential access, multi-region scheduling, custom issue tracking, or multiple hosting modes. Revisit these only after the team beta demonstrates that shared coordination, safe execution, recovery, and artifact-level approval work in practice.

## How to schedule the work

Treat the milestones as ordered gates, not calendar promises. Estimate after the worker placement, shared-state ownership, and GitHub access decisions are made. The riskiest work is the transition from a local CLI and local files to shared coordination and a service-controlled execution boundary. Validate that design with the small team before broadening the beta.
