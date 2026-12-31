---
status: done
branch: prog/fleet-orchestrator/dizzy-dome-a-launch-that-always-fails-gets-a-bounded-retry
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/dizzy-dome-a-launch-that-always-fails-gets-a-bounded-retry
plan-id: p-01MB510P299J05XEHTJ62626RB
---
# A failed launch counts toward the hold cap

## Review panel

👉 **Decide:** none — approve if failed launches may share the sessions' hold cap.
**Changed by review:** refusals and interrupts are not counted; tests for the timeout, exclusions and page.
📍 relais · 1 phase · 1 release · 765 words · next: Phase 1. Panel: backend, lang:rust, tui, unix.
**Verdicts:** 2 rounds; round 1 four approve-with-changes, round 2 four approve; 0 carried; words 592 → 765 (×1.29, the blocking finding).

## Picture

```
 pass n: claim t1 -> launch fails -> "failed t1: <why>", claim released
          + a counted hold: "launch failed: <why>"
 ...
 pass HOLD_CAP: its counted hold is the HOLD_CAP-th -> t1 bounced
 pass HOLD_CAP+1: drop_bounced takes t1 off ready; ticket_bounced
                  paged once, with each reason and the rearm command
```

A launch that always fails is tried `HOLD_CAP` times (a salvage restart goes to
a judgement run after its first failure), then held like a ticket whose sessions
ended held `HOLD_CAP` times.

## Goal

Since murky-hearth (PR #1743), a ticket whose launch fails is tried again at every
pass, and nothing counts the tries. A launch that always fails repeats its
`failed <id>: ...` line forever. Bound it: after a fixed number of failed launches
the ticket is held with a reason that names the failure, and the bound is one
named constant.

## Behaviour

- A drive launch that fails (`failed <id>: ...`: the launch exits non-zero, or
  reaches its wall with its claim released) records a counted hold on the ticket
  in `events.json`. Its reason reads `launch failed: <why>`, and its event key
  names the pass (`launch-failed:<pass session>`), so one pass counts once.
- The bound is `drive::HOLD_CAP` (3), the counted holds that already bounce a
  ticket whose sessions end held. Ticket sessions and drive launches share the
  rule and the constant: they add to one count. At the cap the ticket bounces
  as today: `drop_bounced` takes it off the ready list (the fresh and the
  parked-restart paths both join ready before it), and `page_bounced` appends
  `ticket_bounced` once, with each reason and the rearm command. Rearming forgives
  the count, as today.
- Not counted, the claim still released as today: a launch that refused (exit
  3: no host place, cluster full, kill switch, claim held elsewhere; exit 8: a
  paused map) or was interrupted (exit 6, 129, 130, 143, or -1 for a child a
  signal killed, or the pass itself is signalled). Nor is a cluster launcher that
  could not be spawned (the Mac takes the ticket that day), an unconfirmed launch
  whose claim stays, a refused claim, a ticket under `held_on`, or a dry run.
- The `holds-until:` on `restarts_unstarted` in `drive/fleet.rs` goes: it named
  this ticket.

## Features

- `features/work-programme-tickets.md`, the bounce Rule: failed drive launches
  count toward it, refusals and interruptions do not.
- `features/share-state-between-nodes.md`, the parked-restart Rule: a failed
  retry counts as a hold, so a launch that always fails bounces after 3 passes.

## Non-goals

- A count that resets on a launch that starts: holds never reset but by rearming,
  and the shared rule keeps that.
- A separate constant or store for launches.

## Code review

- relais: backend, lang:rust, unix (tui left out: no new output line)

## Phases

- [x] Phase 1 — the counted hold, its tests, a release note and the ticket's
  Resolution: `crates/greenlift/src/cli/programme/drive/{holds,start,fleet}.rs`,
  `crates/greenlift/src/cli/programme/drive.rs` (tests),
  `crates/greenlift-programme/src/programme/drive/holds.rs` (doc comment),
  `changes/failed-launch-bounded-retry.md`,
  `docs/programmes/fleet-orchestrator/dizzy-dome-a-launch-that-always-fails-gets-a-bounded-retry.md`

## Decision log

- 2026-12-31 — the bound reuses `HOLD_CAP` and the hold store rather than a new
  launch counter: the ticket asks that sessions and launches share one rule, and
  the bounce already holds, pages and rearms. decided-by: agent (ADR-0080)
- 2026-12-31 — a failed launch counted before a session's own hold makes that
  hold the second, so it gets a judgement run instead of a salvage restart. Kept:
  a ticket whose launch failed is worth judging. decided-by: agent (ADR-0080)
- 2026-12-31 — a host-wide fault that exits 1 (a missing launcher, unreachable
  shared state) counts too and can bounce several tickets, parked restarts
  included, each needing a rearm. Accepted: the page names the failure.
  decided-by: agent (ADR-0080)
- 2026-12-31 — a salvage restart whose launch fails reaches two counted holds, so
  a judgement run takes over instead of a further try. decided-by: agent (ADR-0080)
- 2026-12-31 — from the code review: a refusal that exits 1 counts (a busy
  claim-store lock, a repository in use), and a launch that crashes on a signal
  every time reads -1 and is not counted, since `Ran` carries no signal number.
  Accepted: the first is rare while the drive holds the repositories, the
  second keeps a killed launch uncounted. The exit codes come from
  `cli::outcome::exit_code`. decided-by: agent (ADR-0080)
- 2026-12-31 — made by hand, not through a relais run: one helper, two call sites
  and tests inside the drive's own test harness. decided-by: agent (ADR-0080)

## Verification

- `a_launch_that_always_fails_is_tried_hold_cap_times_then_bounced`: passes with
  a fake whose every launch fails, carrying the store; the launch is tried
  `HOLD_CAP` times, then the ticket leaves ready, and each counted reason names
  the failed launch. Over `HOLD_CAP + 2` passes one `ticket_bounced` line is
  appended, its `holds` the `HOLD_CAP` reasons and its `rearm` the command. Fails
  without the change (the launch runs every pass).
- `the_launch_bound_is_the_hold_cap_and_a_pass_counts_once`: one pass short of
  `HOLD_CAP` still tries; `note_failed_launch` called twice in one pass adds one
  hold.
- `a_timed_out_launch_that_released_its_claim_counts`: one counted hold.
- `a_refused_or_interrupted_launch_counts_nothing`: exits 3, 6, 8, 129, 130,
  143 and -1, and a signal that arrives once the launch ran (exit and timeout
  paths), leave no counted hold for more than `HOLD_CAP` passes.
- `cargo test -p greenlift drive`, clippy with `-D warnings`, `cargo fmt --check`.

Observed on 2026-12-31 (macOS):

- the four new tests pass; with `note_failed_launch` made a no-op, the first
  three fail (5 launches instead of 3; no hold recorded), and with the
  exclusions removed, `a_refused_or_interrupted_launch_counts_nothing` fails at
  exit 3 (bounced after 3 passes); with either `interrupted` guard removed, it
  fails on the signalled pass of that path;
- `cargo test -p greenlift --bins -- programme::drive` 324 passed (325 after
  the rebase onto origin/main, on the final tree),
  `cargo test -p greenlift-programme --lib -- drive` 79 passed,
  `cargo test -p greenlift --test programme_drive` 126 passed; clippy with
  `-D warnings` and `cargo fmt --all --check` exit 0;
- Linux and Windows: not run here.

## Implementation review

- implementation-review: approve-with-changes; the signalled-pass test could not
  fail (fixed: the signal comes after the launch, both paths), the page's
  content asserted, the feature map updated (99k, 80 s).
- backend: approve-with-changes; same test fix, `note_failed_launch` tested
  directly, exit-1 refusals recorded as accepted (92k, 82 s).
- lang:rust: approve-with-changes; exit codes built from `exit_code` (48k, 38 s).
- unix: approve-with-changes; lock-timeout and crash-signal limits recorded
  (57k, 63 s).
- After the rebase, briefed deltas: implementation-review asked for no flag
  argument, `pass_number`, a `## Features` section and an exhaustive match in
  the fake; backend for a `holds-until:` marker on the crash-signal limit;
  lang:rust for a `LaunchFault` enum. All fixed; final tree approved by all
  four.

## Outcome

Shipped as planned, with round 1's exclusions and the code review's tests,
typed exit codes and feature-map lines.

## Full reviews (reference)

Round 1 (sonnet):
- backend: approve-with-changes (61k, 67 s). 1 blocking: refusals and interrupts
  would count (accepted); 2 high: a host-wide fault bounces several tickets
  (accepted, decision log); 3 medium: a salvage restart is judged after one
  failed launch (accepted); 4 medium: no check on the page (accepted); 5 low:
  include unix in Code review (accepted).
- lang:rust: approve-with-changes (76k, 98 s). 1 high: refusals (3, 8) and
  signals (129, 130, 143) count (accepted, merged with backend#1); 2 medium: no
  test for the timeout site or the exclusions (accepted).
- unix: approve-with-changes (60k, 59 s). 1 high: exit 3, 130, 143 and -1
  count (accepted, merged with backend#1).
- tui: approve-with-changes (35k, 32 s). 1 medium: print the last reason before
  the bounce line (rejected: the page and events.json carry every reason); 2
  low: a count suffix on the failed line (rejected: the line keeps its shape).

Round 2 (resumed, delta): backend, lang:rust, unix, tui approve, no new finding.

codex: not run (ticket session).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=50e2da1fd720 -->
