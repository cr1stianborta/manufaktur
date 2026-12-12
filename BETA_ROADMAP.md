# Beta roadmap

## Beta target

Deliver an invite-only beta for one small engineering team to coordinate repository-change work through Beads and run configurable agents under Manufaktur's control. Team members should share work visibility and audit history while retaining separate identities, permissions, and approval decisions.

The beta keeps the current product boundary: Beads remains the work graph; Manufaktur owns execution lifecycle, constrained agent authority, durable recovery, artifact identity, verification, and human approval. Work is not merged or deployed automatically. The beta is for learning with a small team, not a general hosted service or a hardened security product.

The current repository is a single-machine Rust CLI prototype. It already supports Beads v1.4.0, a configurable child-process agent, Linux namespace isolation, durable execution records, resume, artifact-digest verification and approval, and explicit Beads closure. Its sandbox is prototype-grade. Its local state and filesystem worktrees do not yet provide shared multi-user coordination.

## Product decisions to settle before team implementation

Resolve these as short design records before building the corresponding phase. The roadmap does not assume a hosting model or identity provider.

- **Deployment:** team-operated service on team infrastructure, or a hosted service. Pick one beta operating model first.
- **Shared state:** define the authoritative location and backup/recovery plan for Beads data, Manufaktur records, logs, and artifacts.
- **Identity:** choose how team members authenticate and how user identity is linked to actions. Do not use an ambient machine username as the approval identity.
- **Team boundaries:** decide how workspaces map to teams, repositories, and permissions. Prevent one team's identity or execution data from being used in another team's workspace.
- **Repository access:** define how the service receives repository access without exposing credentials to agents. The current network-disabled sandbox cannot fetch or push code on its own.
- **Execution placement:** decide which machine runs the agent and verifier, how approved agent binaries are installed, and which Linux environments are supported.
- **Beads ownership and concurrency:** define whether a team has one shared Beads database and how claim leases, stale workers, and concurrent operators are handled.

Do not build multiple deployment modes, multiple identity providers, or general-purpose credential brokering for the first beta.

## Milestones and exit gates

### 0. Agree on the beta contract

**Deliver:** a short architecture decision record for deployment and state ownership; a team/user/role model; supported repository and Linux assumptions; and a beta threat model that names what the namespace sandbox does and does not protect against.

**Exit gate:** the team can explain where state lives, who can start and approve work, what code and credentials an agent can access, and how to stop a compromised or stuck execution. Any decision that changes the current local-first CLI should be explicit before implementation.

### 1. Make the single-user execution loop reliable

**Deliver:** repeatable automated tests for init, dependency gating, claim, run, verify, approval, close, tamper invalidation, and interrupted-run recovery. Add tests for Beads CLI/version incompatibility, invalid agent commands, timeout, failed verification, and persistence across process restart. Make execution transitions and failure reasons easy to inspect. Add safe handling for stale work claims and cleanup of abandoned worktrees.

**Exit gate:** CI runs formatting, build, unit tests, and an isolated Beads end-to-end suite. A failed or interrupted operation leaves a recoverable record and never silently marks work complete. Approval and closure continue to be rejected if the artifact digest changes.

### 2. Add team identity and shared workspaces

**Deliver:** authenticated users; team-scoped workspaces; repository and Beads configuration per workspace; role checks for starting, reviewing, approving, and closing work; actor identity on every state transition; and auditable membership changes. Use a durable coordination mechanism for claims so two users cannot start duplicate executions for the same ready item.

Start with one team and one supported deployment model. Use the smallest role set that separates operators from reviewers and administrators. Keep authorization checks on the server-side execution path, not only in the CLI.

**Exit gate:** at least two distinct users can work in the same workspace concurrently. A user from outside the team cannot list, inspect, or alter its work, records, logs, or artifacts. Conflicting claims are handled deterministically and recorded.

### 3. Run agents as isolated, recoverable executions

**Deliver:** a service-managed execution lifecycle with per-run working copies, bounded CPU/memory/disk/time, process-tree termination, safe restart recovery, and durable logs. Keep the network disabled by default. Mediate any repository fetch or other permitted network access outside the agent's unrestricted authority. Pin and report supported agent/runtime versions.

Treat the current Linux namespace runner as a prototype boundary, not as sufficient isolation for arbitrary untrusted agents on a shared host. Before inviting external teams, select and implement an isolation level appropriate to the stated threat model, or limit beta agents and infrastructure to trusted, controlled use. Do not pass host credentials into the sandbox.

**Exit gate:** parallel executions cannot write outside their own worktrees or access another team's data. Operators can stop an execution, identify its owner and state, recover or abandon it safely, and account for its resource use. Sandbox escape and cross-workspace access tests pass for the chosen beta boundary.

### 4. Make verification and approval team-grade

**Deliver:** verifiers run against the exact saved candidate artifact in a controlled environment; evidence records the command, result, time, and artifact digest; reviewers see the diff and evidence before approval; approval records the authenticated reviewer and scope; and any artifact change invalidates verification and approval. Make the approval policy configurable per workspace, with a safe default requiring a person distinct from the agent process to review.

Keep Beads closure explicit and downstream of approval. Record who requested closure and the result. Do not add automatic merge or deployment to the beta.

**Exit gate:** two different users can perform an execution and review its candidate. The system refuses approval or closure when evidence is missing, stale, or for a different artifact. The audit trail is sufficient to reconstruct the decision without agent conversation history.

### 5. Operate a small-team beta

**Deliver:** installation and upgrade instructions for the chosen deployment model; workspace setup and teardown; tested backup and restore; health and capacity indicators; searchable execution logs; version and migration policy; and a clear incident, vulnerability-reporting, and support process. Add alerts for failed executions, exhausted capacity, stale claims, and backup failures.

Invite one small design-partner team first. Keep onboarding controlled and review access before adding another team. Collect task completion rate, time to recover interrupted work, verification failure rate, duplicate-claim incidents, and operator-reported friction. Avoid collecting agent prompts or source code for product analytics unless the team explicitly opts in.

**Exit gate:** the team completes a representative week of work without data loss or unresolved authorization failures. A restore exercise succeeds. Every execution has an accountable owner and a complete artifact/verification/approval history. Known limits and a rollback path are documented.

## Beta acceptance checklist

- Multiple authenticated users share one team workspace, while team data remains isolated.
- Beads remains the source of task/dependency state; Manufaktur remains authoritative for execution and approval state.
- Ready work cannot be claimed twice by concurrent operators.
- Every run has a durable owner, lifecycle state, bounded authority, resource/time limits, logs, and a recoverable worktree.
- Verification is independent of agent success and is tied to an immutable artifact digest.
- Human approval is attributable to a team member and is invalidated by any artifact change.
- Beads closure happens only after the configured approval gate and an explicit closure action.
- Backup, restore, upgrade, stop, and incident procedures have been exercised.
- The beta threat model and known sandbox limitations are visible to every participant.

## Keep out of the first beta

Do not add a general agent marketplace, arbitrary agent-to-agent delegation, automatic merge or deploy, broad provider credential access, multi-region scheduling, custom issue tracking, or multiple hosting modes. Revisit these only after the team beta demonstrates that shared coordination, safe execution, recovery, and artifact-level approval work in practice.

## How to schedule the work

Treat the milestones as ordered gates, not calendar promises. Estimate each milestone after the deployment, identity, and execution-placement decisions are made. The riskiest work is the transition from a local CLI and local files to shared identity, durable coordination, and a service-controlled execution boundary. Validate that design with a small team before broadening the beta.
