#!/bin/sh
# Runs as root of new user, mount and PID namespaces, with the checkout as the
# working directory. Arguments: time limit in seconds, program, program args.
set -eu
time_limit="$1"
shift
program="$1"
shift
# `--options-source=mtab`: changing an existing mount must not consult
# /etc/fstab, whose UUID= entries cannot be resolved in here.
mount --options-source=mtab --make-rprivate /
mount -t tmpfs -o size=1g tmpfs /tmp
mkdir -p /tmp/manufaktur /tmp/manufaktur/workspace
mount --bind /proc/self/cwd /tmp/manufaktur/workspace
mount -t tmpfs tmpfs /home
mount -t tmpfs tmpfs /root
mount -t tmpfs tmpfs /run
mkdir -p /home/agent

# A private /dev: the host's block devices must not be reachable.
mkdir /tmp/dev
# Mode 755: in a sticky directory, `> /dev/null` fails for a non-root operator.
mount -t tmpfs -o mode=755 tmpfs /tmp/dev
for node in null zero full random urandom tty; do
  : > "/tmp/dev/$node"
  mount --bind "/dev/$node" "/tmp/dev/$node"
done
mkdir /tmp/dev/shm
ln -s /proc/self/fd /tmp/dev/fd
ln -s /proc/self/fd/0 /tmp/dev/stdin
ln -s /proc/self/fd/1 /tmp/dev/stdout
ln -s /proc/self/fd/2 /tmp/dev/stderr
mount --rbind /tmp/dev /dev
umount -R /tmp/dev

# Everything else is read-only, apart from the private tmpfs mounts and the
# workspace.
for path in /proc/sys /proc/sysrq-trigger; do
  [ ! -e "$path" ] || mount --bind "$path" "$path"
done
# mountinfo escapes blanks, so splitting on words is safe, and its escapes are
# what printf decodes.
# shellcheck disable=SC2013,SC2059
for escaped in $(awk '{print $5}' /proc/self/mountinfo); do
  point=$(printf "$(printf '%s' "$escaped" | sed 's/%/%%/g')")
  case "$point" in
    # Ours, bound just above from the new /proc.
    /proc/sys|/proc/sysrq-trigger) ;;
    # The rest are private or writable on purpose, or are host mounts that the
    # new /dev and /proc cover: unreachable, and `mount` cannot remount them.
    /dev/*|/proc|/proc/*|/tmp|/tmp/*|/home|/home/*|/root|/root/*|/run|/run/*) continue ;;
  esac
  mount --options-source=mtab -o remount,bind,ro "$point"
done
mount -t tmpfs tmpfs /dev/shm

cd /tmp/manufaktur/workspace
export HOME=/home/agent
export TMPDIR=/tmp
export PATH=/usr/local/bin:/usr/bin:/bin
# Whoever built these mounts can also undo them. A nested user namespace locks
# them, so the program cannot make anything writable or uncover hidden paths.
# `timeout` stays PID 1: the program cannot stop or kill it, and it must not
# change user namespace itself, which would clear the signal that ends the
# sandbox together with its parent. The supervisor starts us in the background,
# so SIGINT and SIGQUIT are restored for the program.
exec timeout --signal=TERM --kill-after=5s "${time_limit}s" \
  unshare --user --map-root-user --mount --net -- \
  env --default-signal=INT,QUIT "$program" "$@"
