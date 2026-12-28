---
status: done
branch: prog/agents-many-nodes/zen-flask-holds-view-lists-decision-grants
repos: [homelab, relais]
adrs: []
ticket: homelab:agents-many-nodes/zen-flask-holds-view-lists-decision-grants
plan-id: p-01MAZ0PJTXT9F5G8HZXTYSAY2G
---
# The holds view can list decision grants

## Review panel
👉 **Decide:** none — approve if shipping the public kind now, fabric later, is right.
📍 homelab, relais · 2 phases · 1 release · 889 words · next: Phase 1. Panel: architect, backend, lang:rust, po, tui, unix (sonnet-5-6). Also: po, architect seats; round 2 delta; codex (gpt-6-astra).
**Changed by review:** answered grants stay listed; TTL boundary pinned; fabric follow-up spelled out.
**Verdicts:** 4 approve, 2 approve-with-changes; 2 carried; words 638 → 889 (×1.39). 3 carried into implementation.

## Picture

```
 today
 -----
 decide --> answer_decision(run) --> grant row
 holders --> holds() --> seat, ticket, intent, event  (no grant kind)

 after this plan
 ---------------
 decide --> answer_decision(run) --> grant row
 holders --> holds() --> seat, ticket, intent, event, decision
```

The holds list could not name a decision grant; after this plan an
implementation that keeps grants can report them.

## Goal

Serves G5: "a closed-source shared-state layer (ledger, leases, the token budget, trust, handoff) lets nodes agree; relais and greengate stay public under MIT" (map Destination and Notes). A live decision grant is one of those shared claims, and `greenlift programme holders` has no kind for it.

The public trait types get a `decision` hold kind, the in-memory primary (`FakeState`) lists its live grants, and the `holders` view renders them.

## Non-goals

- relais-fabric does not report decision grants yet. Its client pins a relais tag, and it cannot take a newer one until the open ticket "Fabric bump script follows the greenlift crate path" lands (that ticket waits on a step only the person can run). So the live view on the Mac does not change in this plan, and the ticket's Resolution says so. The follow-up, reported as a leftover for the fold to file: after that crate-path ticket, relais-fabric adds the match arms, a `decision_grant` query in the primary, a wire field and the client mapping in `holds()`, and calls `a_primary_lists_decision_grants` from its tests; done when the Mac lists a live grant and drops it on release. `docs/shared-state.md` and the release note say that a primary that does not yet list decision grants shows none even with `complete: true`, so an absent `decision` row does not prove that no grant is held.
- No release is cut here. The open ticket "Release relais with the grant refusal fix" releases `main`, which will hold this change.
- `LocalState` keeps no grant, so a single node's view is unchanged.
- No wire change, no homelab manifest change.

## Code review
- homelab: none — markdown only
- relais: backend, lang:rust, unix, tui

## Behaviour

- `HoldKind` gains `Decision` (`"decision"` in `--json`), ordered last. `ResourceId` gains `Decision(String)`, the run id, printed `decision:<run>`; its `kind()` is `Decision`.
- A decision hold: `holder` is the principal the implementation recorded for the answer; one that records none names the run as a task, as an intent hold does (`FakeState`, which sees no credential; the `Decision` variant's doc comment says that holder is then the run being answered, not the answerer). `acquired_at` is when it was granted, `expires_at` is that plus `DECISION_GRANT_TTL_SECS`. No epoch, no node, no renewal. A released or lapsed grant is absent. An answered decision keeps its grant until it lapses, so its row stays for up to `DECISION_GRANT_TTL_SECS` after the answer and does not mean the answer is still pending; `docs/shared-state.md` says so where it describes `holders`.
- `greenlift programme holders`: a row `decision <run> <holder> - - <acquired> - <expires> primary`. Sorting, merging with claim files, `--json` shape and exit codes are unchanged. `decision` is a new `kind` value: the release-note fragment and the fabric leftover say that every node upgrades before a primary reports it, as for `event` (`docs/shared-state.md`, "Upgrade every node first").
- `ResourceId::Decision` is never claimed, renewed or released as a lease: every match that serves leases or fleet rows treats it as it treats `Intent`.
- A consumer that matches `ResourceId` or `HoldKind` without a wildcard stops compiling until it adds the arm. relais-fabric's client is one; its bump adds the arms.

**Conformance.** A new public check, `a_primary_lists_decision_grants(state, fixture, advance)`: a granted decision is listed with kind, resource, `acquired_at` and `expires_at` (`expires_at - acquired_at == DECISION_GRANT_TTL_SECS`); a released one is absent; a grant is still listed after `advance(DECISION_GRANT_TTL_SECS - 1)` and absent after one more second. It runs in-tree against `FakeState` only, called by its own `#[test]` in `conformance.rs`. A `#[should_panic]` test runs it on `LocalState` (grants, lists nothing). A primary that keeps the default `holds` refusal passes it, as for the other holds checks; a test runs it on such a stub. It is not added to `run_all_with_clock`, so relais-fabric's next tag bump does not go red on a list it has not built; the fabric leftover calls it from relais-fabric's own tests, with its implementation, so no further relais change is needed.

## Phases

- [x] Phase 1 — relais, the kind and the view: `crates/greenlift/src/shared_state/types.rs`, `crates/greenlift/src/shared_state/fake.rs`, `crates/greenlift/src/shared_state/fake_fleet.rs`, `crates/greenlift/src/shared_state/local.rs`, `crates/greenlift/src/shared_state/mod.rs`, `crates/greenlift/src/shared_state/conformance.rs`, `crates/greenlift/src/coordinator/seats/settle_queue.rs`, `crates/greenlift/src/cli/programme/holders.rs`, `docs/shared-state.md`, and a release-note fragment under `changes/` that says the new `ResourceId` and `HoldKind` variants break exhaustive matches
- [ ] Phase 2 (recorded in homelab's plan of the same name) — homelab, the ticket's Resolution in `docs/programmes/agents-many-nodes/zen-flask-holds-view-lists-decision-grants.md` (adds `relais` to its `repos`)

## Verification

- Phase 1: `cargo test -p greenlift --features conformance` passes, with new tests: `a_primary_lists_decision_grants` on `FakeState` (listed at TTL - 1, absent at TTL, absent after release); a decision resolved through `resolve_decision` with an open ledger row stays listed; the `holders` view renders the decision row in text and `"kind": "decision"` in JSON. `cargo clippy --all-targets --all-features -- -D warnings` is clean.
- Phase 2: `relais programme check docs/programmes/agents-many-nodes` exits 0.

## Decision log

- 2026-12-28 — `ResourceId::Decision` holds a `RunId`, not the `String` of Behaviour (code review, rust): it serializes the same and is what `release_decision` takes. decided-by: agent (ADR-0080).
- 2026-12-28 — Phase 1 also edits `features/work-programme-tickets.md` (implementation review).
- 2026-12-28 — The fabric half is a follow-up, not part of this ticket: it needs a tag bump another open ticket owns. decided-by: agent (ADR-0080).

## Observed

| Check | Expected | Actual |
| --- | --- | --- |
| `cargo test -p greenlift --features conformance --lib shared_state` | pass, new tests included | ok, 53 passed, 0 failed |
| `cargo test -p greenlift --features conformance --bin greenlift holders` | pass, the decision row in text and JSON | ok, 13 passed, 0 failed |
| `cargo clippy --all-targets --all-features -- -D warnings` | clean | ok |

The new tests include `the_decision_list_check_fails_an_implementation_that_lists_none` and `a_primary_that_cannot_list_holds_passes_the_decision_list_check`.

## Implementation review

- implementation-review (opus): approve-with-changes twice; feature map and clock doc fixed; 109k+76k, 113 s.
- backend, unix (sonnet): approve, no finding; 78k, 83k.
- lang:rust: approve-with-changes, both fixed (`RunId`, imports), delta approve; 72k+25k.
- tui: approve-with-changes, `deliberate: rows are documented as tab-separated`, delta approve; 60k+23k.
- deliberate: wording, after the Delta — one doc-comment line in `conformance.rs` is not re-wrapped.

## Full reviews (reference)

Round 1 (plan 7d8d9f039a78):
- architect, approve-with-changes (69k, 83 s): file the fabric follow-up; release note marks the break; doc comment on the fake's holder.
- backend, approve-with-changes (55k, 69 s): answered decision stays listed; fabric calls the check itself; pin TTL boundary; picture (rejected).
- lang:rust, approve-with-changes (52k, 67 s): pin lapse boundary; name the tests; release note states the break.
- po, approve-with-changes (44k, 43 s): secure the fabric half.
- tui, approve-with-changes (37k, 33 s): answered decision stays listed; say absent grants prove nothing on a primary that does not list them.
- unix, approve-with-changes (47k, 48 s): answered decision stays listed; upgrade order.

Round 2:
- architect, po, tui, unix: approve.
- backend, approve-with-changes (40k, 43 s), low, carried: list both negative tests in Phase 1's verification.
- lang:rust, approve-with-changes (28k, 21 s), low, carried: the `should_panic` test pins `expected = "a granted decision is listed"`.

Codex (gpt-6-astra), approve-with-changes, medium, carried: the check compares both timestamps across repeated reads and a refused ask, and after a re-acquire at lapse they advance by the TTL.

<!-- panel: repos=homelab,relais adds=contract reviewers=architect,backend,lang:rust,po,tui,unix body-sha=3744bf0820b9 -->
