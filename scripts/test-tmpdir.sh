#!/bin/sh
# Cargo's test runner on unix (`.cargo/config.toml`, `[target.'cfg(unix)']`):
# gives each test binary a TMPDIR of its own and removes it when the binary
# ends, whether it passed, failed or was killed. So a test needs no cleanup of
# its own, and a directory that cannot be removed fails the run.
#
# The same file is in greenbelay, greenlift, greengate, greenspotter and
# greenrack: change one, copy it to the others.
#
# usage: test-tmpdir.sh <binary> [args...]

if [ $# -eq 0 ]; then
    echo 'usage: test-tmpdir.sh <binary> [args...]' >&2
    exit 2
fi
case $1 in
    */deps/* | */rustdoctest*) ;;
    *) exec "$@" ;; # `cargo run`: not a test
esac

root=${TMPDIR:-/tmp}
root=${root%/}
# A unix socket path has a limit of 104 bytes on macOS, and the per-user
# default takes half of it. A TMPDIR someone chose is kept: it can name the
# volume the tests need.
case $root in
    /var/folders/* | /private/var/folders/*) root=/tmp ;;
esac

# Named by host and pid: containers can share a volume and not see each
# other's processes. 15 bytes at most, for the same socket limit.
host=$(($(uname -n | cksum | cut -d' ' -f1) % 100000))
own=$root/c$host.$$

# remove <dir> <pause>...: one try per pause, whatever the permissions inside.
remove() {
    dir=$1
    shift
    for pause; do
        sleep "$pause"
        rm -rf "$dir" 2> /dev/null
        [ -e "$dir" ] || return 0
        [ "$pause" != 0.2 ] || echo "test-tmpdir: still removing $dir" >&2
        chmod -R u+rwx "$dir" 2> /dev/null
    done
    return 1
}

# What a run killed together with this script left.
for old in "$root/c$host".*; do
    pid=${old##*.}
    case $pid in '' | *[!0-9]*) continue ;; esac
    # Only when the kernel says the pid is gone: a sandbox answers "not
    # permitted" for a live one.
    case $(LC_ALL=C kill -0 "$pid" 2>&1) in
        *'o such process'*) remove "$old" 0 0 || echo "test-tmpdir: cannot remove $old, left by a killed run" >&2 ;;
    esac
done

if ! { remove "$own" 0 0 && mkdir -m 700 "$own"; }; then
    echo "test-tmpdir: cannot create $own; check that $root exists and is writable" >&2
    exit 1
fi

# A signal sent to the process group ends the binary, and this script stays to
# clean up. One sent to this script alone is not passed on.
trap : HUP INT TERM
TMPDIR=$own "$@"
rc=$?

# Retried: a process the tests left running may still be writing there.
if ! remove "$own" 0 0.2 1 3; then
    echo "test-tmpdir: the tests exited $rc, but $own cannot be removed." >&2
    echo "test-tmpdir: \`lsof +D $own\` shows what holds it. It contains:" >&2
    find "$own" 2> /dev/null | head -n 10 >&2
    [ "$rc" -ne 0 ] || rc=1
fi
exit "$rc"
