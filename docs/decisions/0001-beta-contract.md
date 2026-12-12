# Beta contract decisions

**Status:** Partially decided; execution placement remains open.

## Confirmed

- **Deployment target:** a team-managed Linux VM, with Rocky Linux as the intended operating-system family.
- **Initial cohort:** one small team.
- **Repository provider:** GitHub only for the first beta slice.
- **Application sign-in:** a single shared account labelled `dev@root` is acceptable for the beta. Corporate identity is a later direction, not an implementation choice for this slice.
- **Product boundary:** Beads remains the work graph. Manufaktur owns execution, recovery, artifact identity, verification, approval, and explicit closure. No automatic merge or deployment.

The `dev@root` label refers to the requested shared application account. It does not decide the Linux service account and does not authorize running the service or agents as the operating-system root user.

## Accepted audit limitation

A shared login cannot identify which teammate initiated a run, reviewed a patch, or approved an artifact. The system can record the shared principal, execution ID, timestamps, artifact digest, and action history, but not reliably attribute actions to an individual. This limitation is accepted for the initial small-team beta. Revisit it before expanding beyond this team or relying on person-level accountability.

## Still open

- Run agents and verifiers on the control VM, or on separate worker VM(s).
- Choose the shared-state store and the backup/restore procedure.
- Decide how GitHub access is granted without exposing credentials to agents.
- Pin a supported Rocky Linux release and define installation and upgrade procedures.
- Define service interface and deployment packaging. No server framework or database has been selected.

Resolve execution placement and shared-state ownership before implementing the service execution layer. The single-user reliability work in Milestone 1 can proceed independently.
