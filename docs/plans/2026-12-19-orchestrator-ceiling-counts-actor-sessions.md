---
status: in-progress
branch: prog/homelab-offload/t49-orchestrator-ceiling-counts-actor-sessions
repos: [relais]
ticket: relais:homelab-offload/t49-orchestrator-ceiling-counts-actor-sessions
plan-id: p-01MA6KRXCYR0BS670Z5PANJ3DS
---
# The orchestrator's daily ceiling counts sessions run in an actor

## Review panel

none — approve if the launcher's result readback is the right single source.
📍 relais · 1 PR · next: implement. Panel: backend, lang:rust, architect, po, tui, unix (sonnet).
**Changed by review:** a pub `result_cost_micros` in launch.rs; mtime and malformed-result rules; stderr line and acceptance.
**Verdicts:** 6 approve or approve-with-changes; low findings carried into implementation: metadata-failure path, 1e6 boundary tests, stop output names session and USD, repeated stderr lines per tick.

## Goal

One source for an actor ticket session's cost in the daily ceiling: the
launcher's readback, the `total_cost_usd` of the session's result file that
the launcher writes at `launches/<session>.json`.

## Decision

Read the launcher's readback, not the shared counter (t44 follow-up 2).
The counter holds what relais runs settle (`book_unmanaged_spend`); a ticket
session is a `claude -p` whose cost the orchestrator measures from its
transcript, which an actor does not leave on this host. The counter carries
no session id, so adding it would count every run's settle again beside
the transcripts, and could not attribute a day's figure to the ceiling's
sessions. The result file names the session, carries its cost, and exists
on this host for every launcher that returns a result.

## Change

- `crates/greenlift-programme/src/programme/launch.rs`: a new
  `pub fn result_cost_micros(text)` beside the `pub(crate)` `result_object`,
  the one parser: `total_cost_usd` as micro-USD (`(x * 1e6).round()`,
  saturating); none, non-finite, negative or above USD 1e6 is `None`.
- `crates/relais/src/cli/orchestrator.rs` declares `mod actor;`.
  `launched_sessions` returns `(session, actor)` pairs from
  `LaunchRecord.actor`, reading a result only for records inside its 2-day
  window; `actor::readbacks` builds a map of actor sessions to their readback, which
  `session_rows` reads; `Measured` is unchanged.
- `crates/relais/src/cli/orchestrator/actor.rs`: `actor_costs` reads each
  actor's result with `record::read_result_file` and takes the file's mtime
  (a separate `metadata` call) as its finish time (the result JSON has no
  timestamp). No result yet, or no cost, is unknown. A result that cannot be
  read or parsed (also a half-written one) is unknown too, sets `complete`
  false, and prints one stderr line per file, the path escaped:
  `relais: session <id> result <path> unreadable: <error>; its cost is
  estimated`. The exit code is unchanged.
- `measure`: an actor session is skipped in the import loop (no transcript
  here, never added to `unimported`), and its row is built inside `sum_from`
  against that sum's own start: its whole cost when the finish time is
  after the start, else 0 and known. Unknown is estimated like any launch,
  named in `Spend.estimated`, which the tick's spend warning prints. Real
  actor costs are samples for other launches' estimates.

## Acceptance

An actor session whose result reports USD 30 against a USD 25 ceiling trips
the stop. A session with no result is estimated, never 0.

## Known limit

The finish time is the file's mtime, so a rewrite or a copied state directory
moves a session into a later sum, and a result is one lump counted in full in
each sum whose bound it finished after. Both over-count, so the ceiling errs
high, never low; nothing flags it.

## Verification

Unit tests in `launch.rs` (0.002 gives 2000, non-finite, negative, 1e300,
array and line-stream shapes, truncated stream is `None`) and in
`actor.rs`/`orchestrator.rs`: an actor record with a USD 30 result trips
`orch::trips` at USD 25; no result is estimated; malformed sets `complete`
false and prints the line; a result finished before `day_start` counts in
the window sum and not the day sum, with mtime on both sides of the start;
an actor session prints no "not imported" line; a local transcript of the
same id is not counted twice; the `.launch.json` record is never read as a
result.

## Non-goals

No change to the shared counter, `node::daily_spent` or the launcher protocol. Rollback is a revert: no data migration.

## Code review
- relais: none — backend and lang:rust code reviews ran on the tree before its rebase and a rename (approve-with-changes, nits carried); the push gate could not bind them to the rebased tree

## Full reviews (reference)

Round 1 and a round-2 delta by each seat; no blocker left. Carried: see Verdicts.

<!-- panel: repos=relais -->
