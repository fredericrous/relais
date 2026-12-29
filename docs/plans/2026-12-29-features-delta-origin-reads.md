---
status: done
branch: prog/fleet-orchestrator/heavy-belfry-features-delta-for-one-origin-read-per-command-a
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/heavy-belfry-features-delta-for-one-origin-read-per-command-a
---
# Features delta: origin reads share one wall

## Goal

`features/work-programme-tickets.md` states, in its Rules, what fresh-apple shipped: each
checkout's origin is read once per command, all those reads share one 30 s wall, and `drive`
prints the `origin reads stopped at their 30 s wall in sum` line on stderr on every way out.

## Phase 1

- [x] Add two rules after the "Origins are read through git" rule, each backed by a passing test:
  `hung_checkouts_cost_one_origin_wall_in_a_round_and_are_named` (programme_drive.rs) and
  `the_origins_line_names_both_groups_capped_and_reads_a_timed_out_one` (reads.rs).
- [x] Verify the feature file's checks (`greenlift features check` if present) and run the two tests.

## Done

- `hung_checkouts_cost_one_origin_wall_in_a_round_and_are_named` and `the_origins_line_names_both_groups_capped_and_reads_a_timed_out_one` both pass (`cargo test -p greenlift --test programme_drive hung_checkouts_cost_one_origin_wall` and `cargo test -p greenlift the_origins_line_names`, each `ok`): each hung checkout is asked once, one stderr line, none on stdout.
- Implementation review: approve-with-changes; fixed: the pass-failure wording (a `repos` name fails the map's pass), the reads scoped to name resolution, the cap on both lists, the plan ticked. The `features check` command does not exist in this relais.
