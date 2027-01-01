---
status: done
branch: prog/fleet-orchestrator/zesty-ladder-a-hold-recorded-on-one-node-leaves-the-row-runni
repos: [relais]
adrs: [ADR-0122]
ticket: relais:fleet-orchestrator/zesty-ladder-a-hold-recorded-on-one-node-leaves-the-row-runni
plan-id: p-01MB8CST6Q4GA95HW0C0DWD7QE
---
# A held ticket says so on the primary's row

## Review panel

👉 **Decide:** none — approve if carrying the hold on the row beats takeover.
📍 relais · 6 phases · 1 release · 3 merge candidates · 835 words · next: Phase 1. Panel: backend.
📄 Full reviews: [sidecar](2027-01-01-held-ticket-reaches-the-primary-row.reviews.md)
**Changed by review:** peer speaks for pushed branches; task-scoped holds publish; lease released on every path.
**Verdicts:** 1 approve-with-changes; 2 carried; words 520 → 835 (×1.61).

## Picture

```
node b: session ends, is HELD           row of t1 on the primary
  release claim  ------------------->   b, s1, running, no hold
  ticket_held (local file only)                |
  mark_held (new) ------------------->  b, s1, held,    no hold
                                               |
node a's pass  <-------------------------------+
  today: "t1 is on b"      after: "t1 is held on b" (b may be gone)
```

Today the primary never learns of the hold; after the change the row carries it, so a peer reports it with b gone.

## Goal

After a node holds a ticket, every peer's drive reports it held, whether or not
the holding node is still reachable.

Confirmed by reading the code: `open_to_takeover` needs `row.hold`, a released
row has none, so `start_bar` answers `OnNode` for good. The ticket does wait on
an offline node.

Choice (`decided-by: agent (ADR-0080)`): the hold reaches the row. Not the
other option, opening a released `running` row to takeover: that session ended
and its report is on its node (ADR-0122), so a takeover would redo the work,
and a ticket held for a secret or a rework would be held again.

## Non-goals

- Takeover of a held ticket by a peer: with the holding node gone, the ticket stays held and the printed `next:` command cannot be run.
- The hold's reason on the row: the reason stays in the holding node's events.
- Rows held before this change on a node that never runs a pass again.

## Code review

- relais: backend, lang:rust, unix (tui left out: one line of text changes)

## Behaviour

A peer's drive says `<slug> <id> is held on <node>` and
`next: on <node>, fix what held it, then greenlift programme rearm <slug> --held
--ticket <id>`, the command built by `rearm::held_command`, so a slug shared by
several repositories (as this node sees them) is printed in full.
A single-node setup is unchanged.
After the release on `<node>`, a peer keeps saying these lines until `<node>`
starts the ticket.
Known limit: when the only hold is a `Done` fold's, `rearm --held` refuses the
ticket, so that `next:` command does not release it.

## Phases

### Phase 1: write and read the held state

- `crates/greenlift/src/shared_state/tick.rs`: new `mark_held(state, ticket,
  node, session)`. Writes only when the row names this `node` and `session`,
  says `running`, and has no hold or that session's own (a task scope, or a
  release that failed): take the lease as `release` does (`lease_of`, else
  `lease_to_change`), check the row read after it again (node, session,
  `running`), write it with `RowState::Held`, release. The lease is released on
  every path after the grant, a failed write included. Known limit: a process
  killed between grant and write, on a node that never runs again, leaves a
  hold that lapses and opens the row to takeover (the window `lease_to_change`
  already has; closing it needs a new primary operation, not worth it).
  `write_missing` also rewrites a named row whose state is `Held`, changing
  only `state` to `Running` (`launched`, `report`, `attempts` kept), so a
  session found running again reads `running`.
- `crates/greenlift/src/cli/programme/drive/runs.rs` (`settle`, after the
  `ticket_held` loop, never on a dry run): for each row of this map that names
  this node and a session whose hold is on record here (events entry keyed by
  that session with `emitted` or `failed_said`, or a `dirty-held/<session>`
  marker), for an open, unreleased, not running ticket, call `mark_held`. It
  filters on the rows the pass already read (`running`, no hold or the
  session's own) before
  calling, and reads the local record each pass, so a write that failed, and a
  hold recorded before this change, are written by a later pass. An error is a
  warning and the pass goes on.
- `crates/greenlift/src/cli/programme/drive/fleet.rs` (`say_barred`): an
  `OnNode` row in state `Held` says the two lines of Behaviour; this arm comes
  before the `has_live_hold` one (under a task scope the hold is not released).
- `crates/greenlift/src/cli/programme/drive/read.rs` (`read_stranded`): a
  parked head that is elsewhere and whose row says `Held` calls `say_barred`
  before the `running` skip (the frontier never lists it).
- `docs/cli.md`: a drive-line table row for `<slug> <id> is held on <node>` and
  its `next:` line, saying it stays until that node starts the ticket.
- `changes/held-ticket-reaches-the-row.md`: a changelog fragment.

Tests (`crates/greenlift/src/cli/programme/drive/fleet/tests.rs` and
`crates/greenlift/tests/fleet_takeover.rs`). First: node b holds `t1` and its
pass runs, the clock passes the lapse with b gone, node a says both lines and
does not start it, with `t1`'s branch pushed and without. Second: a hold
already on record with the row still `running` is written by the next pass, and
a `dirty-held/<session>` marker alone marks the row. Third: `mark_held` writes
nothing for another holder's hold, another node's row or another session, and
marks a row that keeps the session's own hold. Fourth:
`tick::renew` for the same session on a `Held` hand-launched row writes
`running` and keeps `launched` and `report`.

Verify: `cargo test -p greenlift fleet` and
`cargo test -p greenlift --test fleet_takeover` green; the new pass test fails
with the call in `settle` removed.

## Verification

- Input: node `b` holds `t1`, its pass settles, the lease lapses, `b` runs no
  more. Expected: node `a` says `p t1 is held on b` and the `next:` line, and
  starts nothing, branch pushed or not. Actual: as expected
  (`a_ticket_held_on_a_gone_node_is_said_held_there_and_not_started`).
- `cargo test -p greenlift fleet`, `--test fleet_takeover` and
  `cargo clippy -p greenlift --all-targets -- -D warnings`: exit 0.
- The same `fleet` tests with `mark_held_rows()` removed from `settle`: 69
  passed, 4 failed (the four pass tests).
- Not observed: two real nodes on one primary.

## Decision log

- Phase 1 done. `hold_on_record` also accepts an emitted or given-up entry of a
  later run of the ticket (a stranded run), not only the session's own.
- `mark_held` claims with `claim_for`, not `lease_to_change`, and never claims a
  row with another holder's hold, lapsed included.
- `rearm --held` also refuses a dirty-worktree hold with no held or ended event.
- The relais run `run-663ffcbbfee30-16075` wrote the first candidate and ended
  `budget_exhausted` during the full suite; the session checked and finished it.

## Implementation review

- implementation-review: approve-with-changes; release side effect reverted,
  plan record added here. Confirming delta clean on code.
- backend: approve; later-run holds and failed-write test added.
- lang:rust: approve; exhaustive match, no claim over another hold.
  `read_row?` in `lease_to_change` deliberate: main's behaviour.
- unix: approve; deliberate: refused `next:` for a fold or dirty hold, documented.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=2534780c1b70 -->
