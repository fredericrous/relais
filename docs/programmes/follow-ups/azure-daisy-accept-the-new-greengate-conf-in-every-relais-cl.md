+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Accept the new greengate.conf in every relais clone

## Question

Filed from f192's final answer (PR #1292). Changing `greengate.conf` leaves a
clone's copy untrusted until `greengate trust` accepts it. The laptop is trusted.
Every other relais clone on this host needs the same. Run `greengate trust` in
each clone under ~/Developer that holds this repository, after checking that
the clone's `greengate.conf` matches origin/main. Name any clone on another host
as not reached.

## Look at

- `git -C <clone> status` and the clone's `greengate.conf` in each clone.
- `greengate trust --help` for its exact command.

## Answer looks like

Each clone on this host reports trusted, and the clones on other hosts are named
as not reached.

## Resolution

gist: the one relais clone on this host already trusts origin/main's `greengate.conf`; no clone on another host was reached.

Checked on 2026-12-24, with origin/main at c3a3145bb.

- **Clones on this host.** A search of every `.git` directory under `~/Developer`
  for a `relais` remote found one clone, `~/Developer/Perso/relais`. Its
  linked worktrees share its git config, where the trust is recorded.
- **Trusted.** In a worktree at origin/main, `greengate.conf` is blob
  `02e034a4`, the same as `origin/main:greengate.conf`, and
  `greengate trust --show` reports `trusted here` (exit 0). `greengate trust`
  had nothing left to accept and was not run.
- **Main checkout.** It is detached behind origin/main, so its own
  `greengate.conf` (blob `ca99bd63`) is older than origin/main's. That blob is
  in the clone's `greengate.trusted` list too. The checkout was left as it was.
- **Other hosts.** Not reached. No clone on another host is on record in this
  ticket or in f192, and none was probed.
