#!/usr/bin/env bash
# Install the Beads CLI version that Manufaktur is tested against (Linux x86-64).
#
#   scripts/install-bd.sh [directory]    default: ~/.local/bin
set -euo pipefail

VERSION=1.4.0
SHA256=aa15ed0645ad56ccccfb152d636c88877a3b8715c5c0c4a517da72dab0b81c5d
dir=${1:-"$HOME/.local/bin"}

[[ $(uname -sm) == 'Linux x86_64' ]] || { echo 'only Linux x86-64 is handled here' >&2; exit 1; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
archive="beads_${VERSION}_linux_amd64.tar.gz"
curl -fsSL -o "$tmp/$archive" \
  "https://github.com/gastownhall/beads/releases/download/v${VERSION}/$archive"
echo "$SHA256  $tmp/$archive" | sha256sum --check --quiet
tar -xzf "$tmp/$archive" -C "$tmp" bd
mkdir -p "$dir"
install -m 755 "$tmp/bd" "$dir/bd"
echo "installed $("$dir/bd" --version) to $dir/bd"
