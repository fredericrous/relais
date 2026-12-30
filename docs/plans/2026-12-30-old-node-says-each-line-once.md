---
status: done
ticket: relais:fleet-orchestrator/sheer-grove-the-old-node-says-report-refused-and-lease-lost
branch: prog/fleet-orchestrator/sheer-grove-the-old-node-says-report-refused-and-lease-lost
repos: [relais]
adrs: [ADR-0122]
plan-id: p-01MB3RMGARGSDHA96Z51Y80WT7
---
# Old node says each line once

## Review panel

👉 **Decide:** none — approve if a hand drive keeping its own "said" markers is right.
**Changed by review:** hand markers separate from the tick's; dead clause handled; fence-covered notices stay silent.
📍 relais · 4 phases · 1 release · 2 merge candidates · next: implement phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 4 approve-with-changes; 4 carried; words 389 → 628 (×1.61).
Earlier round: same four seats; codex approve-with-changes, 2 carried.

## Picture

```
 old node, `programme drive` by hand, after a takeover
          today                       after this plan
 pass 1   lease lost + report line    the same lines
 pass 2   lease lost + report line    (silent: markers there)
```

A drive run by hand keeps its own markers, so it too says each line once.

## Goal

The ticket: across two passes of the old node, `lease lost` and `report of
<session> refused` each appear once, with a test that fails without the change.

## Findings

- A tick already says each once: `renew_lease` keeps `lease-lost-<id>`, and
  `say_refused` keeps `refused-<session>` (nutty-fawn, 5b131ecd8b).
- Both checks require `RunBy::Tick`, so `programme drive` run by hand repeats
  both lines on every pass. rural-nectar's old node was driven by hand.

## Behaviour

- A drive run by hand, like the tick, says a `lease lost` notice (with its
  `next:` line) once per ticket, holder and named node, and a refused report
  once per session plus once more when another node is first named.
- The `lease lost` mark also covers `could not stop` and `fence marker could
  not be written`: each pass still retries, but says nothing more for the same
  holder and node. The `docs/cli.md` rows for both lines say so.
- A hand drive says each line once even when the tick already said it, since
  the person may not have seen the tick's stderr. What a hand drive said, the
  tick does not repeat. The report is still refused on every pass, and
  `greenlift programme holders` still names the holder. A dry run still shows a
  refused report again.
- A dry run is unchanged: `would refuse report of` each time, nothing written.
- This reverses nutty-fawn's rule for a hand drive: decided-by: agent
  (ADR-0080), because the ticket asks for each line once.

## Phases

### Phase 1: say it once by hand too

- `crates/greenlift/src/cli/programme/drive/fleet.rs`: drop the
  `self.fleet.setup.by == RunBy::Tick` condition in `say_refused` and in
  `renew_lease`; update their comments and the `RunBy` doc comment. A hand
  drive reads `<marker>.hand` and writes both `<marker>.hand` and `<marker>`;
  the tick reads and writes `<marker>` only. In `say_refused`, the guard that
  never empties a marker naming a node applies to each file written. A renewed
  lease removes both `lease-lost` markers.
- `crates/greenlift/src/cli/programme/drive/fleet/tests.rs`: a test with two
  hand passes of an old node (one running session that lost its lease, one
  refused report) that finds each line once; change the existing assertions
  that expect a hand drive to repeat (in `a_tick_says_a_refused_report_once`
  and `a_refused_report_that_named_no_other_node_is_said_again_with_it`; the
  latter still finds `homelab` in the marker).
- `docs/cli.md`, `docs/shared-state.md`: a drive run by hand says it once too.
- `changes/old-node-lines-said-once.md`: the release note.

## Non-goals

- The `shared primary unread` outage line, which a hand drive still repeats.
- The `lease-fence` hook's refusal, which answers each tool call.

## Code review
- relais: lang:rust, unix, tui (backend left out: no contract or data change)

## Verification

- Old node, `s1` lost to `homelab`, hand pass 1: one `lease lost` notice, its
  `next:` line and one `report of s1 refused` line. Hand pass 2: none of the
  three, still no event for `s1` and its report still refused.
- That test fails on `origin/main`'s `fleet.rs` (pass 2 repeats the lines).
- `cargo test -p greenlift drive::`: no failure.

## Outcome

- Phase 1 done. Verification, observed on 2026-12-30:
  - Tick, then two hand passes over a lost lease
    (`a_hand_drive_says_once_the_lost_lease_the_tick_said`): expected the
    notice and `next:` line on hand pass 1 and nothing on pass 2; observed so.
  - The refused report (`a_tick_says_a_refused_report_once`,
    `a_hand_drive_marks_a_refused_report_and_a_dry_run_does_not`): expected one
    line by hand, then none, with no event; observed so.
  - With `origin/main`'s `fleet.rs`: expected failures; 41 passed, 5 failed
    (those three, `a_refused_report_that_named_no_other_node_is_said_again_with_it`
    and `a_renewed_lease_drops_both_lease_lost_markers`).
  - `cargo test -p greenlift --bin greenlift programme::drive::`: 308 passed,
    0 failed. Clippy on the package with `-D warnings`: clean.
- The tests are separate ones, not the single test Phase 1 named.
- `features/share-state-between-nodes.md` was updated too.

## Implementation review

- implementation-review: approve on the rebased tree and after the note fixes; 101k/52s, confirming 30k/17s.
- lang:rust: approve; `.hand` helper and `try_exists` fixed; deliberate: `said_markers` stays a `Vec`, both callers walk it; 47k/15s.
- unix: approve, no finding; 57k/28s.
- tui: approve; release note wording and fenced-session exception fixed; 54k/28s, confirming 25k/16s.
- After the rebase onto a sibling merge: `programme::drive::` tests passed again.

## Full reviews (reference)

Carried into implementation:

- Tests: tick, hand, hand; hand then tick; tick, hand, tick; a renewal drops both `lease-lost` markers. The first hand pass after a tick still speaks.
- A session the fence marker covers (stopped, ended, not this user's) is not said again by a hand drive; docs say so (unix, codex).
- `programme holders` may list nothing when only a peer's recorded session bars this node; docs do not promise it (codex).

- Round 1: backend, lang:rust, tui, unix (sonnet), each approve-with-changes; 46.7k/60s, 56.5k/67s, 42.5k/43s, 38.2k/59s. Dead clause, hand/tick markers, verification wording, fence coverage.
- Round 2: the same four, approve-with-changes; 34.6k/61s, 28.1k/29s, 19.8k/21s, 20.3k/28s. Test matrix, fence exception.
- Codex: approve-with-changes; fence exception (medium), `holders` guarantee (low).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=f1e6feb11aeb -->
