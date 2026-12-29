---
status: done
branch: prog/fleet-orchestrator/flat-cradle-the-pass-summary-names-each-wait-reason
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/flat-cradle-the-pass-summary-names-each-wait-reason
plan-id: p-01MB0S4SCER1J2E250H5188CXM
---
# Summary names each wait

## Review panel

👉 **Decide:** none — approve if one line naming each reason and its count is enough.
**Changed by review:** a cause is recorded at every return that keeps a ticket; bumps read the same cause as today; reachable test cases.
📍 relais · 1 phase · 689 words · next: Phase 1: tests, then the per-ticket causes. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (gpt-6-astra).
**Verdicts:** 4 approve-with-changes; 0 carried; words 541 → 689 (×1.27). Codex approve-with-changes. 3 low or medium findings carried, in the reviews.
📄 Full reviews: [reviews](2026-12-29-summary-names-each-wait.reviews.md)

## Picture

```
 four ready tickets, one place free

 t1  budget of `lib` is full
 t2  starts, takes the place
 t3  host full
 t4  host full

 today  3 ready, host full (5 of 5); see greenlift programme holders
 after  3 ready, 1 waits: worktree budget (lib allows 0);
        2 wait: host full (5 of 5); see greenlift programme holders
        (wrapped here; one line in the output)
```

The walk already knows each ticket's cause; it keeps a count and the last one.

## Goal

When the ready tickets of a map wait for different reasons, the pass summary
names each distinct reason with its count. Today `kept_cause` prints the latest
reason when what was kept back covers every ticket, else the host's reason for
all of them, so the other reasons are lost.

## Non-goals

- What a bumped ticket's own wait says (`bump_waits.rs`) and its `Reason`: the
  map's single cause it reads is chosen as today, from the same `kept_back`.
- A new JSON field: `waiting` in `--json` stays the summary's text.

## Code review
- relais: backend, lang:rust, tui (unix left out: no flag, exit code or stream changes)

## Behaviour

- One distinct reason: `3 ready, <reason>`, the shape of today.
- Several: `3 ready, 1 waits: <reason>; 2 wait: <reason>`, in the order the walk
  met them, with the tickets that take the map's single cause last. The counts add up to the
  ready count. Two tickets with the same text are one reason.
  What the summary appends after them (event runs held back, red main, `; N
  waiting on an outside release`) stays as it is, outside the count.
- `left <id> to <node>` and `<id> is on <node>` become `left to <node>` and
  `already on <node>` in the summary, so tickets left to one node count as one reason.
  The stderr lines that name each ticket do not change. A bump's wait text that
  borrows the map's cause changes the same way, and no longer names a sibling.
- A ticket the walk judged keeps its own reason (its map's budget, the API gate,
  a sibling's failed launch) when a stop or a signal then ends the walk. One
  whose claim or start was refused says `not started; see the lines
  above`, unless a signal is what cut it: then it says `interrupted`.
- A ticket the walk never reached, or that found no place, takes the map's
  single cause as chosen today.

## Features

- `work-programme-tickets`: the Rule on a map left with ready tickets says each
  distinct reason is named with its count.

## Phases

- [x] Phase 1 — tests first, then a list of the judged tickets' causes in `MapLine`,
  beside `kept_back`, filled at each return of `Walk::start` that leaves a ticket
  unstarted for a cause of its own (not the no-place return) and grouped by text
  for the summary:
  `crates/greenlift/src/cli/programme/drive/queue.rs`,
  `crates/greenlift/src/cli/programme/drive.rs` (`Waiting`),
  `crates/greenlift/src/cli/programme/drive/fleet.rs` (`turn_of` texts),
  `crates/greenlift/src/cli/programme/drive/fleet/tests.rs`,
  `crates/greenlift/src/cli/programme/drive/cause.rs` (`NOT_STARTED`),
  `features/work-programme-tickets.md` (the Rule "says why they wait"),
  `changes/summary-names-each-wait.md`,
  `docs/programmes/fleet-orchestrator/flat-cradle-the-pass-summary-names-each-wait-reason.md`

## Decision log

- 2026-12-29 — `N waits: <reason>` rather than a bare `N <reason>`: reasons
  hold `;` and numbers (`host full (5 of 5); see …`), so each group needs a
  mark of its own. decided-by: agent (ADR-0080)

- 2026-12-29 — from the reviews: `NOT_STARTED` itself says `see the lines above`,
  so one refusal has one text; `already on <node>` rather than `on <node>`; no
  cause is listed for a ticket of a map whose starts failed, since the map's
  cause covers it.

## Verification

Observed on a `FakeHost` or a `FakeState`; no live pass has printed the line.

- One place: a ticket charged to a full repository, one that starts, one with no
  place → `2 ready,` and both reasons, each `1 waits:` → observed
- The same plus a ticket waiting on an outside release → the whole line →
  observed, `; 1 waiting on an outside release` last
- Three tickets, two sharing a reason → `2 wait:` once, counts sum to 3 → observed
- Shared primary, two tickets left to `homelab` → `2 ready, left to homelab`; two
  on one node → `2 ready, already on homelab`; the bump names no sibling →
  observed
- A named repository's budget refusal, then a signal → both reasons → observed
- A signal during a claim → `interrupted` for that ticket → observed
- The map's own budget refuses two, then a cluster launch fails → `2 wait:` the
  budget, `1 waits:` the failed launch → observed
- A failed launch, then a stop → the failed launch only → observed
- A refused claim, then a full host → both reasons, and the map cause that bumps
  read is still the host's → observed
- A budget refusal, an unconfirmed launch, a sibling → `2 ready` → observed
- Existing summary assertions pass unedited → observed
- The per-ticket causes dropped, as before the change → 8 of these tests fail on
  the single reason → observed
- Command: `cargo test -p greenlift --bin greenlift cli::programme::drive` → all
  pass, some tests run → observed: 276 passed, after the rebase on 4c8e55160a
- `run-663cc26aaba24-11b14`, the repository's verification profile (fmt, clippy,
  cycle checks, `pre-commit-cargo-test`, `plugin-test`) → every check exits 0 →
  observed: accepted, all eight exited 0

## Implementation review

- implementation-review (opus): approve-with-changes, Delta approve-with-changes; every finding fixed, plan closed since; 160k tokens, 125 s.
- code-review-backend (sonnet): approve-with-changes, Delta approve; two tests added, three needless pushes removed; 120k tokens, 124 s.
- code-review-language, rust (sonnet): approve, Delta approve; 105k tokens, 59 s.
- code-review-tui (sonnet): approve-with-changes, Delta approve; two texts fixed; 78k tokens, 37 s. deliberate: `; ` stays, each group opens with `N waits:`.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=c1ad97e5cdd3 -->
- Round after the rebase, with briefs (tree 9db774d6): implementation-review (opus) approve; backend approve; tui approve; rust approve-with-changes.
- deferred: rust, low — a refused claim or unspawned launcher followed by a signal reads `interrupted`, where Behaviour says `not started`; a `Start::Interrupted` variant would tell them apart.
- deferred: tui, low — the outside-release suffix can read as one more group; the two budget reasons are worded differently.
