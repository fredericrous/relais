---
status: done
branch: prog/fleet-orchestrator/dual-elm-lease-lost-names-a-session-that-may-hold-no-leas
repos: [relais]
ticket: relais:fleet-orchestrator/dual-elm-lease-lost-names-a-session-that-may-hold-no-leas
plan-id: p-01MB0PMJ75B3T1MWD7G63JPTF7
---

# lease lost names the row's session

## Review panel

👉 **Decide:** none — approve if naming the row's session, with `next:` unchanged, is enough for this ticket.
**Changed by review:** a grep check that can pass; the kept `next:` line recorded as a non-goal; a docs note on an empty `holders`.
📍 relais · 1 phase · 1 release · next: land the plan commit, then Phase 1. Panel: backend, lang:rust, tui, unix.
**Verdicts:** 3 approve, 1 approve-with-changes; 1 carried; words 302 → 392 (×1.30; the growth is the high grep fix). codex (high): 1 carried.

## Picture

```
 Renewal::Lost { holder }
   live hold by another   --+
                            +--> "lease lost p t3: the row names
   row names another node's |     other; two sessions may be on it"
   session (held or not)  --+
```

Both ways to a lost lease print one line, which names the session the row
names, not a holder.

## Goal

`renew_lease` (`crates/greenlift/src/cli/programme/drive/fleet.rs`) says
`lease lost <slug> <id>: held by <session>; two sessions may be on it`.
`tick::renew` returns `Renewal::Lost` in two cases: another holder has a live
hold on the row, or the row's record names a session another node launched,
held or not. In the second case the named session may hold no lease, so
`greenlift programme holders` lists nothing for the ticket and "held by"
misleads. Say what is true in both cases: the row names that session.

## Phases

- [x] Phase 1 — the wording, its test, docs, release note and ticket:
  `crates/greenlift/src/cli/programme/drive/fleet.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet/tests.rs`,
  `docs/cli.md`, `docs/shared-state.md`,
  `changes/lease-lost-names-the-row.md`,
  `docs/programmes/fleet-orchestrator/dual-elm-lease-lost-names-a-session-that-may-hold-no-leas.md`
  1. `renew_lease`: the line becomes
     `greenlift: lease lost {slug} {id}: the row names {holder}; two sessions may be on it`.
     The `next: greenlift programme holders` line, the once-per-holder marker
     and the behaviour stay; `renew_lease`'s doc comment says it speaks when
     the row names another session.
  2. `running_sessions_are_renewed_and_a_lost_lease_is_said_once`: pin the
     new wording (it fails on the old one).
  3. `docs/cli.md` (its "when" cell too: the row names another session) and
     `docs/shared-state.md`: the same wording; `docs/shared-state.md` also says
     that for an unheld row `greenlift programme holders` may list nothing for
     the ticket.
  4. A one-line release note; the ticket's Resolution, `status = "closed"`,
     a `gist:` line.

## Verification

- `cargo test -p greenlift running_sessions_are_renewed_and_a_lost_lease_is_said_once`:
  `other` holds `t3`, a tick runs, and the first line said is
  `greenlift: lease lost p t3: the row names other; two sessions may be on it`.
  → observed: with `--bins` it runs 1 test and passes; with only `fleet.rs`
  reverted to `held by` it fails on that line (exit 101). (`--lib` runs 0
  tests: the module is in the binary.)
- `git grep -nE 'lease lost.*held by' -- crates docs/cli.md docs/shared-state.md`
  prints nothing (exit 1); before the change it prints 4 lines.
  → observed: exit 1; on `origin/main` the 4 lines.
- The repository's pre-push gates (`amont land`): every pre-commit check passed on
  each commit (cargo test skipped by mode); the push gates run at `amont land`.

## Non-goals

- No change to when the line is said, nor to `Renewal` or `tick::renew`.
- The `next: greenlift programme holders` line stays, though it lists nothing
  for the ticket when the named session holds no lease: telling the two cases
  apart would change `Renewal`.

## Decision log

- 2026-12-29 — the Non-goal's reason is inexact (panel tui r2#1):
  `renew_lease` could tell the two cases apart from `self.fleet_rows.row(id)`
  and `tick::launched_elsewhere` without changing `Renewal`. The `next:` line
  stays because this ticket asks only for the reword; a per-case `next:` line
  is a leftover for its own ticket.
- 2026-12-29 — a live holder can be a task (Codex#1, unix#1): `docs/cli.md`'s
  legend and `docs/shared-state.md` name `task:<scope>` beside the session.

## Code review

- relais: backend, lang:rust, unix, tui

## Implementation review

- implementation-review (opus): round 1 approve-with-changes, Verification results recorded (fixed); Delta approve-with-changes, deliberate: wording, after the Delta (Resolution names only shared-state.md's note); 86k+24k.
- backend, lang:rust, unix (sonnet): approve, no findings; 63k, 46k, 49k.
- tui (sonnet): round 1 approve-with-changes, both low fixed (cli.md `holders` note, Resolution says leftover unfiled); Delta approve; 53k+15k.
- An earlier round launched without briefs (no RULES or Profile lines) found the `task:` legend and the shared-state task holder; both fixed before round 1.

## Full reviews (reference)

Round 1 (sonnet): backend approve-with-changes (32k, 58 s): #1 high grep
check could never pass, test expectation unstated (accepted); #2 medium record
the kept `next:` line under Non-goals (accepted); #3 low doc comment (accepted).
lang:rust approve-with-changes (31k, 30 s): #1 medium grep check (duplicate of
backend#1). tui approve-with-changes (39k, 39 s): #1 medium per-case `next:`
line (rejected: beyond this reword ticket, carried as a leftover); #2 low grep
check (duplicate). unix approve-with-changes (28k, 36 s): #1 medium grep check
(duplicate); #2 low docs say `holders` may list nothing (accepted).

Round 2 (sonnet, resumed): backend approve; lang:rust approve; unix approve;
tui approve-with-changes, #1 low: the Non-goal's reason is inexact, since
`renew_lease` could read `self.fleet_rows.row(id)` and `launched_elsewhere`
without changing `Renewal` (carried into implementation).

Codex (high): approve-with-changes, #1 low: a live holder can be a task
(`task:<scope>`), not only a session; docs should say so (carried into
implementation).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=38bf46510d63 -->
