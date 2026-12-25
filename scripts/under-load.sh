#!/bin/sh
# Runs a command while <burners> processes each keep a CPU busy, to see how a
# test behaves on a loaded host. The load ends with the command, however it
# ends (`kill -9` included): each burner watches the command's pid. So use this
# and not `yes &` with a trap: in zsh `trap 'kill $(jobs -p)' EXIT` kills
# nothing, and the `yes` stay for hours.
#
# usage: under-load.sh <burners> <command> [args...]
# exit: the command's own status; 126 or 127 when it cannot run, 2 on bad
# usage. A burner that cannot start ends the script before the command, with 1
# or the shell's own status (128 from macOS's `sh`).

usage='usage: under-load.sh <burners> <command> [args...]'
usage() {
    echo "$usage" >&2
    exit 2
}
case ${1-} in
    -h | --help)
        echo "$usage"
        exit 0
        ;;
esac
[ $# -ge 2 ] || usage
case $1 in 0* | *[!0-9]* | '') usage ;; esac

# burn <pid>: spins until the kernel says the pid is gone.
burn() {
    while :; do
        if ! kill -0 "$1" 2> /dev/null; then
            # A sandbox answers "not permitted" for a live one.
            case $(LC_ALL=C kill -0 "$1" 2>&1) in
                *'o such process'*) exit 0 ;;
            esac
        fi
        i=0
        while [ "$i" -lt 2000 ]; do i=$((i + 1)); done
    done
}

left=$1
while [ "$left" -gt 0 ]; do
    # In a subshell of its own: the command must not find a child it did not
    # start. The redirect is an `exec`: on the call itself, dash would keep
    # copies of the command's output open in the burner.
    (exec < /dev/null > /dev/null 2>&1; burn "$$" &) || {
        echo 'under-load: cannot start a burner' >&2
        exit 1
    }
    left=$((left - 1))
done
echo "under-load: $1 burners run until the command ends" >&2
shift
exec "$@" # keeps this pid, which the burners watch
