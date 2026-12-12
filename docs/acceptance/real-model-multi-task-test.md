# Real-model multi-task acceptance test

**Status:** test design agreed; model provider and VM sizing are deferred. No model calls are made by this plan.

## Purpose and limits

This test will exercise one realistic Manufaktur workflow: a real coding model receives Beads tasks, changes a local web app, and produces a chain of individually verified and approved patches. It will cover task creation, dependencies, agent execution, durable records, artifact capture, verification, approval, explicit closure, and recovery evidence.

A passing run is evidence that this scenario works with the selected model, agent, VM, and broker configuration. It is not proof that every task or model will work, and it does not validate multi-user service behavior. The task repository will be synthetic and disposable. No production source code will be sent to the model.

## Run structure

Each acceptance run creates a temporary Git repository, a temporary Beads database, and a run-specific log directory. It starts a local-only todo web app and creates eight Beads tasks connected in dependency order.

For each task, Manufaktur starts the configured agent in its sandbox. The model broker is the only permitted path to inference; the agent itself has no general network access and receives no provider credential. Manufaktur captures the patch and digest. A separate verifier runs against that exact candidate. The test operator then explicitly approves it. The harness applies only that approved patch to a temporary local acceptance branch, commits it there, and then closes the Beads item. The next task starts from the newly committed local `HEAD`.

The acceptance branch is never pushed. A failed verification, approval, patch application, or closure stops the chain. The temporary Git repository and Beads database remain available in the run directory for diagnosis.

## Todo app task sequence

Each item is one small Beads task. The tasks are ordered so later work starts from the previous task's approved result.

1. **Scaffold the app:** create a local web page with a clear title, a todo input, a list area, and a documented local run command. It must not require an external service.
2. **Create and list todos:** allow a user to add a todo and see it in the list. Reject blank or whitespace-only titles.
3. **Complete and reopen todos:** let a user toggle an item between active and completed states, with a visible completed state.
4. **Edit a todo:** allow changing a title and preserve the existing completion state. Reject an empty replacement title.
5. **Delete a todo:** allow removing an item and update the list immediately.
6. **Persist todos:** keep todos across a page reload and a local app restart. The storage mechanism is intentionally not fixed in this test plan.
7. **Filter and summarize:** provide all, active, and completed views plus a correct remaining-item count. Empty and no-match states must be understandable.
8. **Polish and regression checks:** make core controls usable from the keyboard, add or complete automated checks, and fix defects exposed by the independent verifier.

The app should remain local-only. It should not require sign-in, third-party APIs, analytics, or network access beyond serving the local page.

## Verification and acceptance rules

The agent's own report or tests are not enough to pass a task. A harness-owned verifier must check the required behavior against the current candidate. The verifier must be able to run offline using preinstalled tools. The exact browser/test runner and installation method remain open until the VM resources and supported operating system are known.

A task passes only when all of the following hold:

- Beads reports the intended item as ready before it runs and blocked items remain unavailable.
- The execution reaches the expected lifecycle state and produces a patch tied to a digest.
- Independent checks pass against the saved worktree and do not modify the candidate artifact.
- The test operator approves that exact artifact through Manufaktur.
- The artifact patch applies cleanly to the temporary acceptance branch and the resulting app checks pass there.
- Explicit Beads closure succeeds only after approval.
- The next dependent task sees the previous approved commit.

The complete run passes only when all eight tasks meet these rules, the final app passes the whole acceptance suite, and the event log is complete. The run must stop on rate limits or broker errors rather than silently switching to a paid model or allowing direct agent network access.

## Logging

Retain logs for successful and failed runs under a run-specific directory such as `test-results/real-model/<run-id>/`. Do not commit this directory. Keep the directory until an operator explicitly archives or removes it.

For each task, record the Beads ID and task text; execution ID and lifecycle transitions; model/provider and agent versions once selected; sanitized model request and visible response; broker request metadata and usage; agent command and arguments; tool calls and results; stdout and stderr; candidate patch and digest; verifier command and output; approval and closure events; timestamps, durations, and errors; and patch-application or commit results.

Redact API keys, credentials, authorization headers, and secret environment values before writing logs. Do not attempt to capture hidden model reasoning. The todo app and task text are synthetic, but the logs still need protection because they contain model inputs and generated source code.

## Decisions needed before implementation and execution

- VM CPU, RAM, disk, and GPU availability. These determine whether local inference is practical.
- Model source and exact model ID. Keep this open until VM specs are known. If using a free hosted model, pin only a free model variant and configure no paid fallback.
- Coding-agent CLI or adapter and its broker protocol. The current configurable child-process interface does not yet provide the model-broker connection.
- The isolated transport from the agent sandbox to the broker. It must expose inference only and must not create a general network path.
- The offline browser-verification tool and required system packages.

Until these decisions are made, the existing fake-agent end-to-end suite remains the executable regression test. The real-model suite described here is a specification, not an implemented or passing test.
