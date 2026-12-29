+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A failed release keeps the pass's hold

## Question

A `programme release` that fails still clears the pass's in-memory hold, so
the pass believes the ticket free while the primary still holds it. Keep the
hold (and report the failure) when the release fails.

Filed by the fold of homey-quill (PR #1491), from its leftovers (second implementation-review round).

## Look at

- `crates/greenlift/src/cli/programme/drive/read.rs`.

## Answer looks like

A test where the release fails: the pass's hold stays and the failure is
printed once.

## Resolution

gist: a pass whose release of an ended session failed keeps the live hold, says so once and tries again next pass

Built as planned in
[the plan](../../plans/2026-12-29-failed-release-keeps-hold.md). `programme
release` can fail with a non-zero exit, or exit 0 and only warn that the primary
kept the hold; the drive now reads both as a failure. While the hold is live the
ticket counts as running, so nothing is claimed or launched for it and no event
is made of the session's end. `tick::release` with `RowChange::Keep` no longer
resumes the lease first: before, each failed attempt extended it by 30 minutes.
The tests are in `drive/fleet/tests.rs` and `tests/fleet_claim.rs`, on a
`FakeState`; nothing has run against a live primary.
