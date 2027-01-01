+++
type = "task"
mode = "afk"
status = "open"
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

## Handoff

2027-01-01, held. The fix and its test are committed on this branch (the
candidate of `run-663f5f5c46f0a-27eb`, which ended `blocked (env_missing)`):
the repository gate failed on
`closing_the_terminal_ends_the_viewer_within_a_second`
(`crates/greenlift/tests/programme_graph_tty.rs`), a one-second timing test
this change does not touch, on a loaded host. Observed by hand:
`cargo test -p greenlift --bin greenlift drive::fleet` passed 64 of 64, and
the new test failed with the fix disabled. Next: implementation review,
Resolution, push, PR.
