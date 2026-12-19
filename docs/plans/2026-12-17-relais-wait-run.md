---
status: active
branch: prog/bounded-waits/t04-relais-wait-run
repos: [relais]
ticket: decisions:bounded-waits/t04-relais-wait-run
---
# `relais wait run <id>`: one bounded wait for a relais run

## Goal

- G1: `relais wait run <id>` waits for a relais run under the shared contract.
- G3: the verb keeps ADR-0114 (`harness.wait-contract`): cap, exits, re-run line, background behaviour.
- Invariant: relais waits on nothing greengate owns (no PR, CI run or host slot).

An agent that waits for a run today polls `relais status <id>` in a sleep loop.
The verb reads the run state from the ledger on the ADR-0114 schedule and ends
at a terminal state or at the cap, printing the re-run command.

## Steps

1. New `cli/wait.rs`: a pure loop over a `Source` (read, elapsed, sleep, signal),
   so the cap, the polling schedule, the 5-failed-reads rule and signals are unit
   tested with a fake clock. Real source: opens the ledger and reads
   `run_status` on each poll; sleeps in 250 ms slices so a signal stops it.
2. States to exits: `accepted`, `accepted_by_person` 0; `failed`,
   `budget_exhausted`, `cancelled` 10; `needs_review`, `needs_decision`,
   `blocked`, `interrupted` 11 (a person or `relais resume` must act; the
   `--json` detail names the state); `prepared`, `running`, `verifying`,
   `repairing`, `escalating` pending, 75 at the cap; unknown run 3; unreadable 1
   or 11; usage 2 (cap above 570); SIGINT/SIGTERM 130/143. Each prints `rerun:` last on stderr
   at 75, 130, 143.
3. Four `CliOutcome` variants (`WaitBad` 10, `WaitBlocked` 11, `WaitPending` 75,
   `WaitUnknown` 3) so the exit table stays the one place codes are decided; the
   header table and README row say they belong to `wait`.
4. `relais wait run <id> [--wait SECONDS] [--json]` in the clap tree.
5. Tests: unit (accepted, failed, needs_review, pending past the cap, unknown,
   reads failing, signal) and one integration test through the real binary on a
   scratch state dir (unknown run exits 3 with no `rerun:`; `--wait 600` exits 2).
6. Changelog fragment in `changes/`.
7. `programme wait` stays `programme wait`: it waits on a launch session, not a
   run; ADR-0114 and t03 already move its exits. A `relais wait ticket` alias
   adds a second name for no gain, so none is made.

## Code review

- relais: none — a new read-only verb with unit and binary tests
