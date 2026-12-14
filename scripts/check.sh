#!/usr/bin/env bash
# Everything CI checks. Run it before pushing.
#
#   scripts/check.sh          format, lint, unit tests, end-to-end scenarios
#   scripts/check.sh --fast   without the end-to-end scenarios (no bd needed)
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
step() { printf '\n== %s\n' "$*"; }

step format
cargo fmt -- --check
step lint
cargo clippy --all-targets --quiet -- -D warnings
if command -v shellcheck >/dev/null; then
  shellcheck -x scripts/*.sh tests/e2e/*.sh src/sandbox/*.sh
else
  echo 'shellcheck not installed, shell scripts not linted'
fi
step 'unit tests'
cargo test --quiet
if [[ ${1:-} != --fast ]]; then
  step 'end-to-end scenarios'
  scripts/test-e2e.sh
fi
