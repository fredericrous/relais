+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a timed-out takeover whose row cannot be read back still releases

## Question

sinewy-tavern (greenlift PR #1817) fixed a lost takeover claim whose row can
be read back: the pass finishes the clear or keeps its hold. When the row
cannot be read back at all, `settle_lost_takeover` still releases the claim
(`RowChange::Keep`). That can leave a row with no hold that still names the old
node's session, which bars the ticket on every node, the same stuck state
sinewy-tavern fixed. Its session left this unfixed: the rust reviewer rated it
high, and a claim file may exist on this node, so releasing and keeping the
hold each have a cost. Decide between keeping the hold there and handling the
claim file the claim may have written, then make the change and test it.

## Look at

- sinewy-tavern's Resolution, "Left as it was", and its plan
  `docs/plans/2026-12-31-finish-lost-takeover-clear.md`.
- `settle_lost_takeover` in `drive/fleet.rs` and the `holds-until:` comment
  there, which names this limit.
- The eight drive tests in `drive/fleet/tests.rs` on the in-memory primary,
  as the pattern for a test that fails without the change.

## Answer looks like

A row that cannot be read back no longer leaves the ticket barred for good:
either the hold is kept and lapses, or the claim file is handled and the row
is released. The choice is recorded in the Resolution with
`decided-by: agent (ADR-0080)` and a test on the in-memory primary fails
without it. The `holds-until:` comment is removed or reworded to match. Never
pass `--steal`.
