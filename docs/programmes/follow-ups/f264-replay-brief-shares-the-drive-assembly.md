+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Build the replay brief through the drive's own assembly

## Question

Filed from f215's final answer (PR #1208, merged 2026-12-19).
`relais programme replay` builds the `Done` fold brief with `drive::brief`, but
the surrounding assembly (the cutoff, the result-file naming, the leftovers
rule's inputs) sits beside the drive's rather than in a helper both call. The
copy is marked `holds-until`, so a later change to the drive is not caught in
replay. Should the drive and `replay` share one assembly function, so a change
to the drive's brief changes the replayed brief too?

## Look at

- `crates/relais/src/cli/programme/drive.rs` (the `Done` brief) and the
  `replay_command` added in #1208.
- f215's Resolution (Carried, not fixed).

## Answer looks like

One function builds the brief for both callers and the `holds-until` marker is
gone, or a Resolution says why two copies are cheaper than the shared helper.
A test fails when the two diverge.

## Resolution
