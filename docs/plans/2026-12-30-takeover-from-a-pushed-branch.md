---
status: done
branch: prog/fleet-orchestrator/rural-nectar-the-takeover-command-runs-end-to-end-under-a-sha
repos: [relais]
adrs: [ADR-0122]
ticket: relais:fleet-orchestrator/rural-nectar-the-takeover-command-runs-end-to-end-under-a-sha
plan-id: p-01MB2N7DG0XWTG892SHW2CBDTE
---
# Takeover from a pushed branch

## Review panel

none — approve if a peer resuming a pushed branch at once beats a day's wait and a judgement run.
**Changed by review:** blocked, waiting and held tickets are never taken over; a dry run is checked live.
📍 relais · 2 phases · 945 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 2 approve, 2 approve-with-changes; codex approve-with-changes; 4 carried; words 756 → 945 (×1.25).
📄 Full reviews: [reviews](2026-12-30-takeover-from-a-pushed-branch.reviews.md)

## Picture

```
 node a                 primary              node b's pass
 ------                 -------              -------------
 S1 pushes prog/x  ->   row: a, S1
 S1 goes quiet          lease lapses
                                             frontier: t1 is "in flight"
                                             (its branch is on origin)
 before:                                     parked head -> wait 24 h ->
                                             a judgement run
 after:                 epoch 2, S2     <-   parked head + lapsed row ->
                                             ready, claimed, S2 resumes
                                             from origin/prog/x
```

A pushed branch keeps a ticket off the frontier, so the takeover has to start
from the list of parked heads instead.

## Goal

A tick-launched ticket whose lease lapsed is taken over by a peer when its old
session had pushed its `prog/` branch, as it is today when nothing was pushed.
Found by running the takeover end to end on the deployed primary: 10 minutes
after the lease expired, the peer's `greenlift programme drive` still said
`idle: nothing to start`. Every session that pushes, which the protocol asks for
before a hold or a size handoff, was out of the takeover's reach.

## Non-goals

- A taken-over ticket whose launch then fails: its row names no session, so with a
  branch on origin it waits for the stranded rule (24 h idle, then one judgement
  run), as a parked ticket does today.
- Merged work on a ticket still open: its event judges it, as today.
- The rows the probe leaves on the primary: listed in the ticket's report.
- A cluster-hosted peer, and a private build in CI: the public build links no client.
- A dry-run reason for a lapsed, pushed ticket that is not taken (due later, `held:`, an
  event run at work): it is left out without a line, unlike a released ticket.

## Code review

- relais: backend, lang:rust, unix (tui left out: one stderr line, no screen)

## Behaviour

1. In a pass, a parked head (an open ticket's branch on origin or here, nobody at
   work on it) whose row on the primary names another node's session and is open to
   takeover (`tick::open_to_takeover`: a tick lease expired, a hand lease 8 h after its
   last renewal) joins the ready tickets, ranked with the resumed ones, and makes no
   stranded event.
2. The start then runs as for any takeover: the claim at a higher epoch and a session on
   `origin/prog/<slug>/<id>`. The drive also passes on, to stderr, the claim's line
   `greenlift: <slug> <id> taken over from <node> (<session>): its lease lapsed`, which it
   drops today: the first live takeover showed only `claimed t1`.
3. Not taken: a live lease, a row this node launched, a released hold, a head already
   merged, a ticket due later, one with a `held:` Handoff or an unreleased `held_on` (even while its
   stranded event is judged again), one with an open blocker, and one an event run of this
   node still works on.
4. Under `shared_state = "local"` there are no rows, so nothing changes.
5. A dry run says `greenlift: would take over <slug> <id> from <node>` on stderr for such a ticket.

## Phases

- [x] Phase 1 — the rule, the forwarded line and their unit tests (live lease, lapsed peer
  row, lapsed row this node launched, merged head, kept-back ticket, due later, event run):
  `crates/greenlift/src/cli/programme/drive/read.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet.rs`,
  `crates/greenlift/src/cli/programme/drive/prepare.rs`,
  `crates/greenlift/src/cli/programme/drive/start.rs`,
  `crates/greenlift/src/cli/programme/hold.rs`,
  `crates/greenlift-programme/src/programme/frontier.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet/tests.rs`
- [x] Phase 2 — docs and the ticket's Resolution: `docs/shared-state.md`,
  `features/share-state-between-nodes.md`, `changes/takeover-from-a-pushed-branch.md`,
  `docs/programmes/fleet-orchestrator/rural-nectar-the-takeover-command-runs-end-to-end-under-a-sha.md`

## Verification

- Phase 1: `cargo test -p greenlift --bin greenlift drive::` → the new test fails
  without the change in `read.rs` and passes with it
- Phase 1, refusals: a lapsed row with a pushed head is absent from `ready` for each of: this
  node's row, a released hold, a later due date, a `held:` ticket judged again, an open
  blocker, an event run still at work (checked after `read_frontier`)
- End to end, on the deployed primary, with a private build (this tree, the relais-fabric
  client linked) and two nodes on this Mac, each with its own state directory, checkout
  and host name, on a scratch repository keyed `probe:rural-nectar`; the leases lapse by
  their own 30 minutes:
  - main's build, branch pushed, lease lapsed → the peer starts nothing
  - this build, a dry run on those rows → exit 0, the `would take over` line on stderr, the
    rows unchanged
  - this build, same rows → the peer takes each lapsed ticket over once, from the pushed
    commit; a second pass takes nothing
  - `greenlift native lease-fence` for the old session → 0 while held, 27 with the
    primary unreachable, 26 once taken over, 28 when its process has a terminal
  - a real `claude` session with the plugin, as the old session → its tool call is denied
  - the old node's pass → SIGTERM once, the terminal one warned, the `DONE` report
    refused, the unpushed commit not pushed
  - the pre-takeover build (63d7d3d99f) → no takeover, and no `lease-fence` command

## Rollback

Revert the pull request: a lapsed ticket with a pushed branch goes back to the
stranded rule. Nothing on disk or on the primary changes shape.

## Decision log

- 2026-12-30 — the ready list takes the ticket from the parked heads, not from
  `programme frontier`: the frontier reads git alone and does not know the primary, and
  a released ticket already enters the same way. The pass reads the map's own bars
  (blockers, waits, holds) with the frontier's function, `frontier::is_startable`.
  decided-by: agent (ADR-0080)
- 2026-12-30 — the end-to-end probe stays outside the repository, as homely-frost's and
  stoic-brick's did: it needs the private client. The unit test is what guards the rule in
  CI. decided-by: agent (ADR-0080)

- 2026-12-30 — carried from round 2: `kept_back` has its own test, a whole-pass test fails when
  the pass leaves it empty, and a released hold has a case. Behaviour 3 also covers an unmet
  wait. Codex's stale-worktree case is a leftover. decided-by: agent (ADR-0080)

## Implementation review

- implementation-review (opus), round 1: approve-with-changes, 5 findings, all fixed (147k, 104 s).
  Delta: 1 low, fixed (55k, 33 s); confirming delta: approve (39k, 25 s).
- backend (sonnet): approve, none (101k, 95 s). unix (sonnet): approve, none (72k, 57 s).
- lang:rust (sonnet): approve-with-changes, 3 low, all fixed (68k, 33 s); delta: approve (24k, 12 s).

## Outcome

A peer takes over a lapsed ticket whose branch was pushed at its next pass, and says from whom.
The takeover and the fence ran end to end on the deployed primary; details are in the ticket's
Resolution.

Checks, input → actual:

- `drive::` tests: 294 passed. With the rule removed 3 fail, with `kept_back` left empty the
  whole-pass test fails, with the line not forwarded its test fails.
- Main's build at 333190b7bc, two leases lapsed 9 and 10 minutes, branches pushed → the peer
  said `idle: nothing to start`. On run r2 its dry run said `would run drained drained:t1`.
- This change, dry run → exit 0, `would take over` on stderr for each lapsed ticket; the real
  pass that followed still found them lapsed.
- This change, real pass → three tickets taken over once at epoch 6 from the pushed commit
  301cb69, each with its `taken over from` line; second pass `idle: nothing to start`.
- `lease-fence` → 0 while held, 27 with the primary unreachable, 26 once taken over, 28 with a
  terminal; 0 for two of the new sessions.
- A real `claude` session as the old one → its Bash call refused with the lost line.
- The old node's pass → SIGTERM once to each of two sessions, the terminal one warned; next pass
  → both `DONE` reports refused; their last commits are absent from origin.
- 63d7d3d99f → `lease-fence` is an unknown command (exit 2); its peer's dry run
  names no takeover.
- The probed binary predates the review's refactor of where `kept_back` reads its inputs; the
  tests ran again after it.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=3177fcb2dc37 -->
