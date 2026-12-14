#!/usr/bin/env bash
# Run scripts/check.sh on Rocky Linux userland, as an unprivileged user. CI runs
# this as root inside a throwaway privileged container; do not run it elsewhere.
#
# The kernel is the container host's, so this says nothing about Rocky's kernel
# or SELinux.
set -euo pipefail

[[ -f /.dockerenv || -f /run/.containerenv ]] || { echo 'run this only in a throwaway container' >&2; exit 1; }

# The base image already has curl (curl-minimal) and coreutils.
dnf install -y -q diffutils findutils gawk gcc git python3 sed tar gzip util-linux shadow-utils
grep PRETTY_NAME /etc/os-release
unshare --version
env --version | head -1
git --version

useradd --create-home ci
cp -a /src /home/ci/src
chown -R ci: /home/ci/src
exec setpriv --reuid=ci --regid=ci --init-groups env HOME=/home/ci bash -euc '
  cd /home/ci/src
  curl -fsSL https://sh.rustup.rs | sh -s -- -y -q --profile minimal --component rustfmt,clippy
  export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"
  scripts/install-bd.sh
  scripts/check.sh
'
