+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a drive dry run says held on the primary for a ticket it salvages

## Question

From sparse-daisy (greenlift PR #1828), filed by its fold.
On the deployed primary, at 12:47:22, `programme drive --dry-run` on `probe-b`
printed `salvage t1: starts from its branch` and then
`idle: 1 ready, held on the primary`; the real pass 9 s later started t1. The
dry run's summary line contradicts its own salvage line and what the real pass
does. Find why the dry run counts the salvaged ticket as held on the primary,
and make it say what the real pass would do, with a test.

## Look at

- sparse-daisy's Resolution ("One wrong line") and its evidence in
  `~/.claude/greenbelay/attestations/sparse-daisy/`.
- The drive's dry-run path for a released, ended launch that is salvaged.

## Answer looks like

A PR whose test holds that a dry run which prints `salvage <ticket>` does not
also report that ticket as held on the primary.

## Resolution

gist: a dry run reads an ended session's hold as given back, so it says what the real pass would do

A real pass releases an ended launch's hold on the primary and clears it from
the row it read. A dry run skipped both, so the row kept the live hold,
`start_bar` answered `Held`, and the walk waited the salvaged ticket as
`held on the primary`. `read_launches` now clears the hold from the dry run's
own row and releases nothing. The test
`a_dry_run_starts_a_salvaged_ticket_whose_ended_session_holds_it`
(`drive/fleet/tests.rs`) failed with the fix disabled and passes with it.
A dry run cannot predict a release the primary would refuse.
Plan: `docs/plans/2026-12-31-dry-run-salvaged-hold.md`.
