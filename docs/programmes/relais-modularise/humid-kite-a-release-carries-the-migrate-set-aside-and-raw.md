+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a release carries the migrate set-aside and raw-fabric says so

## Question

Filed by the fold of
[deep-prism](deep-prism-find-what-writes-greenlift-state-before-the-migr.md)
from its leftovers.

deep-prism (greenharness/greenlift#1598, merge `32a8e02`) made `greenlift
migrate` set aside a stray `~/.local/state/greenlift` that holds only empty,
unheld drive locks and a schema-only ledger. No release carries it yet (latest
v0.128.0 predates it). Cut a release that carries #1598 (the `tag-release`
skill), then update
[raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md): point 3 of
"Checked on this machine, 2026-12-27", its `mv ~/.local/state/greenlift …`
line, and its "waits first on … deep-prism" line should say that `greenlift
migrate` (from that release on) sets the stray directory aside itself, as
`~/.local/state/greenlift.before-migrate[-n]`. Change nothing on this machine.

## Look at

- deep-prism's Resolution; `crates/greenlift/src/migrate`.
- raw-fabric's "Checked on this machine, 2026-12-27" and its `held:` line.

## Answer looks like

- A greenlift release tag containing `32a8e02`, its artifact published.
- raw-fabric's runbook names that release and no longer moves the directory
  by hand.

## Resolution

gist: greenlift v0.129.0 carries #1598, so `greenlift migrate` sets the stray state aside itself; raw-fabric's runbook relies on it.

- Release: tag `v0.129.0` on `f1673c8`, the merge commit of
  [#1606](https://github.com/greenharness/greenlift/pull/1606), which contains
  `32a8e02`. The release run
  [52514793577](https://github.com/greenharness/greenlift/actions/runs/52514793577)
  concluded `success`, with the brew install job included. The GitHub release has
  six archives and `SHA256SUMS`, and `fredericrous/homebrew-tap`'s
  `Formula/greenlift.rb` reads `version "0.129.0"`. `CHANGELOG.md`'s `## v0.129.0`
  describes the set-aside, which #1598 had no fragment for.
- raw-fabric: the stray directory is no longer one of the things that block the
  switch. Its runbook says that from v0.129.0 `greenlift migrate` renames the
  directory to `~/.local/state/greenlift.before-migrate[-n]`, and that a held
  lock, unreadable state or other content still refuses. The `mv
  ~/.local/state/greenlift …` line is gone. `greenlift --version` must read
  0.129.0 or later. The dry run, the migrate and the rest of the switch are
  separate blocks, each gated on `exit 0`. Its `held:` line names v0.129.0
  instead of waiting on deep-prism.
- Nothing changed on this machine.
- Plan: [2026-12-29-release-carries-migrate-set-aside](../../plans/2026-12-29-release-carries-migrate-set-aside.md).
