+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a Ctrl-C of a slow fetch from a real SSH remote leaves no lock

## Question


Filed from the answer of [keen-silo](keen-silo-programme-load-and-stranded-git-calls-sigkilled.md) (greenlift PR #1858, merged as e4ba9769b5), the unix reviewer's check. The new tests hold only the local ref update with a `reference-transaction` hook.

## Look at

- A slow `git fetch` from a real SSH remote, interrupted with Ctrl-C through `greenlift programme stranded`.

## Answer looks like

After the Ctrl-C, no `*.lock` remains in the repository and the next `git fetch` succeeds; a failure is named with the lock path.

## Resolution

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/zen-knoll-a-ctrl-c-of-a-slow-fetch-from-a-real-ssh-remote.md.
gist: a Ctrl-C during the board fetch's ref writes can leave a 0-byte ref lock that fails the next fetch; plain git does the same

Checked 2027-01-01 (git 2.56.1, OpenSSH 10.2p1, macOS): `greenlift programme
stranded --yes`, built at 694122572b, in a fresh repository whose origin is
`git@github.com:greenharness/greenlift.git`, over the real ssh, slowed by a
`ProxyCommand` relay. `^C` was typed on a pseudo-terminal. Every run exited 130
within 0.4 s and left no process.

| `^C` typed during | runs | `*.lock` left | next `git fetch origin --prune` |
|---|---|---|---|
| the ssh connection | 1 | none | succeeded |
| the pack transfer (1 MB and 19 MB in) | 2 | none | succeeded |
| ref locks held by a `reference-transaction` hook | 2 | none | succeeded |
| the ref writes, no hook | 23 | 1 in 7 runs | failed in those 7 |

The failure, by its lock path: one empty
`.git/refs/remotes/origin/<branch>.lock`, for example
`.git/refs/remotes/origin/docs/phase8-t07-fold-2.lock`, and the next fetch says
`cannot lock ref … File exists`. It stays until someone removes the file. A
fetch interrupted in the pack transfer also leaves its
`.git/objects/pack/tmp_pack_*`, which did not trouble the next fetch.

greenlift is not the cause, and its 1 s grace did not run out. Plain `git
fetch` from a local bare origin, signalled at its first lock with no greenlift
and no ssh, left one empty lock in 17 of 50 runs with SIGTERM and in 20 of 50
with SIGINT. git 2.56.1 `tempfile.c` creates the lock file with `open()` and
only then adds it to the list its signal handler removes; a signal handled
between the two leaves the file. That this is where the signal lands is read
from the source, not traced.

The hook tests of
`docs/plans/2026-12-31-stranded-fetch-stops-gracefully.md` cannot show this: the
hook runs after every lock is registered. The rate above is for a signal aimed
at the first lock of about 1780 new refs; a fetch with few new refs spends far
less time there.
