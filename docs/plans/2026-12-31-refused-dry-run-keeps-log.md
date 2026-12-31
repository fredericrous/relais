---
status: done
branch: prog/fleet-orchestrator/famed-rudder-a-refused-tick-dry-run-leaves-a-large-launchd-er
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/famed-rudder-a-refused-tick-dry-run-leaves-a-large-launchd-er
plan-id: p-01MB543VFEPGGR27YMK70YTYBZ
---
# A refused dry run keeps the log

## Review panel

👉 **Decide:** none — approve if one test of both dry runs, with no product change, closes the gap.
📍 relais · 1 phase · 300 words · next: Phase 1: commit, review, land. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Changed by review:** nothing.
**Verdicts:** 4 approve; 0 carried; words 300 → 300 (×1.00).

## Picture

```
 unmigrated state, watch/launchd.err over 1 MiB, exit 3 each time

 tick                       log emptied          tested today
 tick --dry-run             log left as it is    no test: added here
 drive --all --dry-run      log left as it is    no test: added here
```

The first row is the one write a refused pass makes. The other two rows are
what a dry run promises, and nothing holds them yet.

## Goal

A refused `greenlift programme tick` empties a `watch/launchd.err` over 1 MiB;
a dry run must write nothing. The guard is `args.dry_run` in `tick_command`
(`crates/greenlift/src/cli/programme/drive/tick.rs`). Losing it would pass every
test, because the refused-pass test has no large log in its tree.

## Non-goals

- Any change to product code, unless the new test fails on it.
- A real `drive`, which caps nothing, and `a_refused_tick_caps_an_oversized_launchd_log`,
  which keeps its assertions.

## Code review

- relais: lang:rust (the others left out: a test-only change, no behaviour, output or contract)

## Behaviour

Unchanged. The new test, `a_refused_dry_run_leaves_an_oversized_launchd_log`,
uses the `Unmigrated` fixture with a log of 1 MiB + 1 byte. For `tick --dry-run`
and `drive --all --dry-run` it asserts exit 3 and the log's bytes unchanged. A
failure prints the arguments, never the megabyte. The log's setup is one helper
shared with the existing cap test, so both use the same size.

## Phases

- [x] Phase 1: the test and the ticket's Resolution:
  `crates/greenlift/tests/programme_claims.rs`,
  `docs/programmes/fleet-orchestrator/famed-rudder-a-refused-tick-dry-run-leaves-a-large-launchd-er.md`

## Verification

- `cargo test -p greenlift --test programme_claims refused` passes, the new test among them.
- With the `dry_run` guard in `tick_command` removed, the new test fails on `tick --dry-run`.
- With a `cap_launchd_log` call added to the refusal in `drive_command`, it fails on `drive --all --dry-run`.
- `git diff --merge-base origin/main --name-only` names no product file.

## Implementation review

- implementation-review (opus): approve, no findings, no candidates (81k, 25 s).
- code-review lang:rust (sonnet): approve, no findings (40k, 11 s).

## Outcome

Observed on 2026-12-31, before the push:

- `cargo test -p greenlift --test programme_claims refused`: 11 passed, the new test among them.
- Guard removed from `tick_command`: only the new test fails, `["tick", "--dry-run"] changed the log`.
- Cap added to the refusal in `drive_command`: only the new test fails, `["drive", "--all", "--dry-run"] changed the log`.
- Restored: 11 passed. The branch changes no product file.

## Full reviews (reference)

- Round 1, sonnet: backend approve (30k, 38 s), lang:rust approve (24k, 18 s), tui approve (26k, 14 s), unix approve (26k, 18 s); no findings. No round 2: the body did not change.
- codex: not run (ticket session, test-only change).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=8a14532f5bf9 -->
