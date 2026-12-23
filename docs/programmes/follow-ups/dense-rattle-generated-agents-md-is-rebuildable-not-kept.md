+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Generated AGENTS.md is rebuildable, not kept

## Question

The dry run showed 13 checkouts kept only because of an untracked `AGENTS.md`.
Either commit them, or treat a generated `AGENTS.md` as rebuildable so reclaim
can remove the checkout. Which one? The recommended option: treat a generated
`AGENTS.md` (the `amont agents-md` block) as rebuildable, since it is generated
and not authored.

## Look at

- `crates/greenlift-programme/src/programme/reclaim.rs` and `load.rs`: the
  untracked-file gate that keeps a checkout.
- [t71](t71-repositories-cloned-on-demand.md) Resolution: the dry run's 13
  kept checkouts and their reason.

## Answer looks like

A decision recorded as `decided-by: agent (ADR-0080)`, and, when it is
rebuildable, the reclaim gate treats a generated `AGENTS.md` as rebuildable
with a test that a checkout whose only untracked file is that `AGENTS.md`
is removable.

