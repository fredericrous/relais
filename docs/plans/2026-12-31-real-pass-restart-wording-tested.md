---
status: done
branch: prog/fleet-orchestrator/glad-rose-say-restart-s-real-pass-wording-is-tested
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/glad-rose-say-restart-s-real-pass-wording-is-tested
plan-id: p-01MB515JDM8N1129SP4MCAS3AZ
---
# The real-pass restart wording has a test

## Review panel

👉 **Decide:** none — approve if one test of the real pass, with no product change, closes the gap.
📍 relais · 1 phase · 290 words · next: Phase 1: commit, review, land. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Changed by review:** the helper's exact split and signature; the last check compares from the merge base.
**Verdicts:** 4 approve; 0 carried; words 281 → 290 (×1.03).

## Picture

```
 dry run     say_would_start_parked
             "would start p t1 from its branch: ..."     tested today

 real pass   claim, then say_restart, then launch
             "p t1: its recorded start never ran, ..."   no test: added here
```

Above, the wording a test already holds. Below, the line a real pass prints,
which can change today with every test green.

## Goal

`say_restart` (`crates/greenlift/src/cli/programme/drive/fleet.rs`) tells the
person that a real pass starts a ticket again because its recorded start never
ran. Only the dry-run line is asserted, so a change to the real one, or the loss
of its one call in `drive/start.rs`, passes unseen.

## Phases

- [x] Phase 1 — the test and the ticket's Resolution:
  `crates/greenlift/src/cli/programme/drive/fleet/tests.rs`,
  `docs/programmes/fleet-orchestrator/glad-rose-say-restart-s-real-pass-wording-is-tested.md`

## Change

- `a_real_pass_says_a_parked_start_never_ran`: a row whose takeover never
  launched, its branch parked, then one real prepare and walk of the `Node` test
  harness. It asserts that `t1` is launched and that the pass says exactly
  `greenlift: p t1: its recorded start never ran, starting from its branch`.
- The body of the closure `Node::walk` hands to `Scene::pass` becomes
  `Node::prepare_and_start(&self, pass: &mut Pass<'_>)`, returning the walk's
  failures, so the new test can set `pass.parked` before the same prepare and
  walk.

## Non-goals

- Any change to product code or to the wording.
- The dry-run test, which stays as it is.

## Code review

- relais: lang:rust (the others left out: a test-only change, no behaviour, output or contract)

## Verification

- `cargo test -p greenlift --bin greenlift drive::fleet` passes.
- With the wording in `say_restart` changed, the new test fails.
- With the `say_restart` call removed from `drive/start.rs`, the new test fails.
- `git diff --merge-base origin/main --name-only` names no product file.

## Implementation review

- implementation-review (opus): approve, no findings; its one candidate ruled fine (84k, 23 s).
- code-review lang:rust (sonnet): approve, no findings (49k, 18 s).

## Outcome

Observed on 2026-12-31, before the push:

- `cargo test -p greenlift --bin greenlift drive::fleet`: 56 passed, the new test
  and the dry-run test named among them.
- Wording changed to `starting again`: the new test alone fails, on the line
  assertion (`left: [".. starting again"]`).
- `say_restart` call removed: the new test fails on the same assertion
  (`left: []`).
- `git diff --merge-base origin/main --name-only`: the test file, this plan and
  the ticket.

## Full reviews (reference)

- Round 1: backend approve (48k, 66 s). lang:rust approve-with-changes (51k, 48 s): #1 name the closure body and the helper's signature (accepted). tui approve (32k, 20 s). unix approve-with-changes (28k, 25 s): #1 diff from the merge base with whole paths (accepted).
- Round 2: backend (31k, 22 s), lang:rust (30k, 21 s), tui (18k, 10 s), unix (11k, 5 s) approve; no new findings.
- codex: not run (ticket session, test-only change).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=dc86cffef710 -->
