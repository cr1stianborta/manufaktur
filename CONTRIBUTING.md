# Contributing

## Set up

Linux only. See the [requirements](README.md#requirements), then:

```sh
scripts/install-bd.sh      # the pinned Beads CLI
scripts/check.sh           # everything CI runs; lints shell too if shellcheck is installed
```

On Ubuntu 24.04 and later the sandbox also needs
`sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0`.

## Where things are

See [the source layout](ARCHITECTURE.md#components). Start at `src/main.rs`: each command is one call into `runtime/`.

## CI

CI does not run on its own. Start it for a branch from the Actions tab, or:

```sh
gh workflow run ci.yml --ref <branch>
```

It runs `scripts/check.sh` on Ubuntu and in a Rocky 9 container. Run one or the other before merging to `main`.

## Tests

- `cargo test`: unit tests.
- `scripts/test-e2e.sh`: every scenario in `tests/e2e/`.
- `scripts/test-e2e.sh reject audit`: only those.

A failed scenario keeps its repository and state directory and prints the path.

A new scenario is a file that sources `lib.sh`, uses `mf` to call the binary and ends with `done_testing`:

```bash
#!/usr/bin/env bash
# One line on what this proves.
source "$(dirname "$0")/lib.sh"

ITEM=$(create_task greet 'write a file')
EXEC=$(mf run --work-item "$ITEM" --agent-command /bin/true | field execution_id)
[[ "$(verify_sh "$EXEC" false)" == failed ]] || fail 'a failing verifier passed'

done_testing
```

## Changing behavior

- Keep the [invariants](ARCHITECTURE.md#invariants). A new one gets a row there and a scenario.
- Write the test first and watch it fail.
- To add a command: declare it in `cli.rs`, implement it in the `runtime/` module for its stage, call it from `main.rs`, and add it to the README table.
