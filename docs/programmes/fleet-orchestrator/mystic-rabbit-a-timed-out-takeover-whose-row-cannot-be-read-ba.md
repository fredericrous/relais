+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: a drive whose timed-out takeover claim left a row it cannot read now keeps the shared hold, so it lapses, and deletes only its own claim file.

decided-by: agent (ADR-0080). Neither cost the Question names is paid: the hold
is kept (30 minutes, 8 hours for a hand launch) instead of released, and the
claim file is deleted instead of left behind. The same delete runs on the other
two kept-hold paths (a refused and an unanswered clear). A takeover that had
cleared the row now waits out its hold rather than restart on the next pass.

- Change: `drive/fleet.rs`, `drive/start.rs`, `Pass::drop_claim_file` in
  `drive/steps.rs`; the `holds-until:` comment is removed.
- Tests: four in `drive/fleet/tests.rs` on the in-memory primary, the fourth
  for a claim file that cannot be deleted. Releasing again on the unread path
  fails three; dropping the claim-file delete fails three. Nothing was run
  against the deployed primary.
- Plan: `docs/plans/2026-12-31-keep-hold-unread-takeover.md`.
