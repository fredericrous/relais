+++
type = "task"
mode = "afk"
status = "open"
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

## Handoff

Release prepared on `prog/relais-modularise/humid-kite-a-release-carries-the-migrate-set-aside-and-raw`:
v0.129.0's version bump and `CHANGELOG.md` section (with the set-aside entry
for #1598), and raw-fabric's runbook naming v0.129.0. Left: tag `v0.129.0` on
the merge commit, verify the release and the tap, then close this ticket in a
documentation follow-up
([plan](../../plans/2026-12-29-release-carries-migrate-set-aside.md), Phase 2).
