+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# features delta for one origin read per command and the origin reads stopped line

## Question

`features/work-programme-tickets.md` has no delta yet for: each checkout's origin read is
asked once per command, all such reads share one 30 s wall, and `drive` prints the
`origin reads stopped at their 30 s wall in sum` line on every way out. Write the delta
for that feature file so its scenarios match the shipped behaviour in fresh-apple.

## Look at

- `features/work-programme-tickets.md` in greenlift.
- fresh-apple's Resolution (What changed: one answer per checkout, one 30 s wall in sum,
  one line on stderr).
- `crates/greenlift-programme/src/programme/drive.rs`: the printed line.

## Answer looks like

A merged greenlift change that adds the delta scenarios to the feature file, each one
matching a test that already passes.

## Resolution

gist: `features/work-programme-tickets.md` now has two Rules for the shipped origin-read behaviour: one read per checkout and one 30 s wall in sum, and the `origin reads stopped` line on stderr.

Each rule matches a passing test: `hung_checkouts_cost_one_origin_wall_in_a_round_and_are_named` (programme_drive.rs) and `the_origins_line_names_both_groups_capped_and_reads_a_timed_out_one` (drive/reads.rs). The feature file's `code:` list already covers both sources. Plan: docs/plans/2026-12-29-features-delta-origin-reads.md.
