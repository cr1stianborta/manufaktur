# Manufaktur

Manufaktur runs a coding agent on one task at a time, in a sandbox, and lets nothing reach your branch until the change has been verified and approved.

Tasks and their dependencies live in [Beads](https://github.com/gastownhall/beads). Manufaktur records each run, its patch, its verification and its approval.

**Status: prototype, not ready for a beta.** It works for one operator on one Linux host. Agents have no network access and there is no model connection yet, so a hosted-model agent cannot run. See the [roadmap](BETA_ROADMAP.md).

- [How it works](ARCHITECTURE.md)
- [What is left](BETA_ROADMAP.md)

## Requirements

Linux with unprivileged user namespaces, and:

- Rust 1.89 or newer
- Beads CLI **v1.4.0** (`bd`); `scripts/install-bd.sh` installs it and checks the checksum
- `git`, `sha256sum`, `bash`
- `unshare` and `setpriv` (util-linux), `env` from coreutils 8.31 or newer
- `python3` for the end-to-end tests

## Try it

This uses a shell command as the agent, so no model is needed.

```sh
cargo build --release
export PATH="$PWD/target/release:$PATH"

# A throwaway repository with its own state directory
git init ~/manufaktur-demo && cd ~/manufaktur-demo
git commit --allow-empty -m base
m() { manufaktur "$@" --state-dir ~/manufaktur-demo-state; }

m init
m create --title "Add a greeting" --description "Write hello.txt"
m run-ready --agent-command /bin/sh --agent-arg=-c --agent-arg='echo hello > hello.txt'
```

The last command prints the execution record. Copy its `execution_id`:

```sh
ID=<execution_id>
m verify  --execution $ID --command /bin/sh --arg=-c --arg='grep -qx hello hello.txt'
m approve --execution $ID --reviewer "Your Name"
m apply   --execution $ID     # commits the patch on your branch
m close   --execution $ID --reason done
git log -1                    # the commit names the task, patch, verifier and approver
```

Read the patch before approving: it is at `<state-dir>/artifacts/<execution_id>.patch`.

Closing releases dependent tasks, so `close` requires the applied commit to be on the current branch. To close a task whose change you do not want there, or that you committed yourself, pass `--without-apply`.

## Commands

| Command | What it does |
|---|---|
| `init` | Create the Beads database and runtime state |
| `create`, `depend` | Add a task; make one task wait for another |
| `ready` | List tasks that can start |
| `run`, `run-ready` | Run an agent on a chosen task, or on the first ready one |
| `status` | Show an execution record |
| `verify` | Run your check against a fresh checkout with the patch applied |
| `approve` | Approve the verified patch under a reviewer name |
| `reject` | Refuse a patch for good, under a reviewer name and reason |
| `apply` | Commit the approved patch and fast-forward the current branch |
| `close` | Close the Beads task once its change is on the branch |
| `resume` | Restart an interrupted run in its existing checkout |
| `release` | Cancel a run and make its task ready again |

Common options:

| Option | Default |
|---|---|
| `--repo <path>` | current directory |
| `--state-dir <path>` | `~/.local/state/manufaktur` |
| `--timeout-seconds <n>` | 1800, for agents and verifiers |
| `--bd <path>` | `bd` |

Use one state directory per repository. Keep it persistent, and under `/home` or `/root` so that agents cannot read it.

## Writing an agent or a verifier

Both are ordinary programs that run in the sandbox, with the checkout as the working directory.

- **Arguments** are passed as given, without a shell. In agent arguments, `{prompt}`, `{workdir}`, `{task_id}` and `{execution_id}` are replaced.
- **Environment:** `MANUFAKTUR_TASK_PROMPT`, `MANUFAKTUR_TASK_ID`, `MANUFAKTUR_EXECUTION_ID`, `MANUFAKTUR_WORKDIR`. Nothing is inherited from your shell.
- **Location:** programs and their runtime files must be outside `/home`, `/root`, `/run` and `/tmp`, which the sandbox hides. Files inside the checkout are fine.
- **No network.** Even loopback is down; a check that starts a local server must bring `lo` up first.
- **No commits.** The repository is read-only. Just change files; the runtime captures them.
- **A verifier passes by exiting 0** and must leave no new or changed files behind.

## When something goes wrong

| Situation | What to do |
|---|---|
| Agent or verification failed | Read `<state-dir>/evidence/<execution_id>/`, then `release` and run again |
| `manufaktur` was stopped mid-run | The agent is stopped with it. `resume --assume-stopped`, or `release` |
| You do not want the change | `reject`, then `release` to make the task ready again |
| `apply` says the branch has moved | `release` and run again from the new head |

## Testing

```sh
scripts/check.sh          # format, lint, unit tests, end-to-end scenarios
scripts/check.sh --fast   # without the scenarios
```

The scenarios need `bd` v1.4.0 (`scripts/install-bd.sh`) and use shell agents. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Security

The sandbox is prototype-grade and is **not** a boundary against hostile code on a shared host. Agents can read host files outside the hidden directories. See [the sandbox section](ARCHITECTURE.md#sandbox).
