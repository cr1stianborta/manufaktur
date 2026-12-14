#!/usr/bin/env bash
# Run the end-to-end scenarios in tests/e2e.
#
#   scripts/test-e2e.sh              all of them
#   scripts/test-e2e.sh reject audit only these
#
# MANUFAKTUR_BIN selects a binary; by default the debug build is used.
set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
for tool in bd git python3 unshare setpriv sha256sum; do
  command -v "$tool" >/dev/null || { echo "missing required command: $tool" >&2; exit 1; }
done
bd --version | grep -q '^bd version 1\.4\.0 ' || {
  echo 'these tests require Beads CLI v1.4.0 (scripts/install-bd.sh)' >&2
  exit 1
}
[[ -n "${MANUFAKTUR_BIN:-}" ]] || (cd "$ROOT" && cargo build --quiet)
# cargo may place the build outside the checkout.
export MANUFAKTUR_BIN=${MANUFAKTUR_BIN:-"${CARGO_TARGET_DIR:-$ROOT/target}/debug/manufaktur"}
[[ -x "$MANUFAKTUR_BIN" ]] || { echo "no binary at $MANUFAKTUR_BIN" >&2; exit 1; }

scenarios=("$@")
if [[ ${#scenarios[@]} -eq 0 ]]; then
  for file in "$ROOT"/tests/e2e/*.sh; do
    [[ ${file##*/} == lib.sh ]] || scenarios+=("$(basename "$file" .sh)")
  done
fi

failed=()
for name in "${scenarios[@]}"; do
  script="$ROOT/tests/e2e/$name.sh"
  [[ -f $script && $name != lib ]] || { echo "no scenario named $name" >&2; exit 2; }
  started=$SECONDS
  if "$script"; then result=ok; else result=FAILED; failed+=("$name"); fi
  printf '%-10s %s (%ss)\n' "$name" "$result" $((SECONDS - started))
done

if [[ ${#failed[@]} -ne 0 ]]; then
  echo "failed: ${failed[*]}" >&2
  exit 1
fi
echo "PASS: ${#scenarios[@]} scenarios"
