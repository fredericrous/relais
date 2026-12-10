---
status: done
branch: prog/follow-ups/f62-salvage-rate-by-model
repos: [relais]
adrs: []
ticket: relais:follow-ups/f62-salvage-rate-by-model
plan-id: p-01M9GB2RN8SP9WM28N8DQW505X
---
# relais report shows outcomes by model

## Review panel
👉 **Decide:** none — approve if one row per worker model, contained salvage as success and infrastructure stops kept out of the rate answer the ticket.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet); codex: not run (programme ticket).
**Changed by review:** a verify successor's source is `superseded`; `Ledger::verify_candidate` added; rows have a header line and are never truncated.
**Verdicts:** round 1 4 approve-with-changes; round 2 3 approve-with-changes, 1 approve; 6 carried; words 684 → 809 (×1.18); remove 0, merge 0.
📄 Full reviews: [2026-12-10-salvage-rate-by-model.reviews.md](2026-12-10-salvage-rate-by-model.reviews.md)

## Picture
```
window's root runs --> worker model of the candidate
                       (last worker attempt's model; a verify run
                        takes its candidate source run's)
                             |
       +---------------------+---------------------+
   accepted          salvaged               stopped, by reason
   relais/answer     contained              work
                     uncontained            infra
                     unknown                other
                     (actor -> count)
 rate = (accepted + contained)
        / (accepted + contained + uncontained + work)
```
Each run lands in one bucket under its worker's model; infrastructure
stops, unknown containment and `other` are printed but kept out of the
rate.

## Goal
`relais report` (text and `--json`, schema 21) carries `model_outcomes`:
one row per worker model over the window's root runs, with each run counted
once in exactly one bucket:

- `accepted` (state `accepted`), split `accepted_by_relais` and
  `accepted_by_answer` (a `decide --answer approve`, the same test
  `accepted_by_person` in `build.rs` makes);
- `salvage_contained`, `salvage_uncontained`, `salvage_unknown`
  (`accepted_by_person` reached by `decision_salvaged`, split on
  `decisions.candidate_contained` true / false / NULL), each a
  `BTreeMap` actor → count (key order in text and JSON), the actor
  string as the ledger stored it, never folded;
- `stopped_work`, `stopped_infrastructure`, `other`: every other run, by its
  stop reason, each a map reason → count. The stop reason is the open or
  answered decision's `raised_reason` when the run has a decision row,
  else the reason of the transition that ENTERED its current state
  (`from_state != to_state`, the retirement `X -> X` row skipped). A run
  still awaiting a person (an open decision) is `other` under
  `awaiting_answer`, a run not yet terminal is `other` under `in_flight`,
  and a stopped run whose candidate a verify run of the window names is
  `other` under `superseded`, so one candidate is counted once;
- `success_rate`: (accepted + contained) / (accepted + contained +
  uncontained + stopped_work), `None` on a zero denominator. The text
  prints it with its counts, `rate 87% (153/176)`, or `rate: no countable
  runs`.

The reason class is a new exhaustive match over `Reason` (no wildcard,
so a new reason does not compile until it is classed), in
`greenlift-report`. `raised_reason` is parsed with `Reason::parse`; an
unknown string is `other` as `unknown:<reason>` (Decision log).

## Non-goals
- No ledger migration: every column read already exists.
- The learning label (`salvage_evidence_of`, SPEC §17) is not changed and
  not reused: it excludes every salvage not raised for `review_findings`,
  which would drop the infrastructure-raised salvages this table exists to
  show. The two measures differ, and the SPEC paragraph says so.
- `RUNS_SCHEMA` (`relais report runs`) and `--by` cohorts are unchanged.
- No routing or learning reads the new table.

## Code review
- relais: backend, lang:rust, unix, tui

## Phases
- [x] Phase 1 — `crates/greenlift-report/src/report/by_model.rs` (new):
  `stop_class(Reason)`, `worker_model` (the last worker attempt's
  `attempt_model`; a verify run follows its candidate, at most 8 hops,
  through a new `Ledger::verify_candidate` in
  `crates/greenlift-ledger/src/runs.rs`: newest revision, an unreadable
  contract is not-verify, own test; else `(no worker model)`),
  `ModelOutcomes` (sorted by model, `(no worker model)` last),
  `model_outcomes` and its `render`. Unit tests: each bucket, actors
  apart, infrastructure and `salvage_unknown` out of the rate, a verify
  run credited to its source (with `index`), the source `superseded`, the
  retirement row skipped, `awaiting_answer`, `in_flight`, an unknown
  reason as `other`, a 40-character model within 80 columns. `mod.rs`:
  the field, schema 21 and its doc list, the exact-keys test, the
  `one_run_report` literal. `build.rs`: fill it. `render.rs`: the section
  in both branches (`none in this window` when empty): a header line per
  model (name never truncated, then the rate), one indented line per
  non-empty bucket, wrapped at `, `. `docs/SPEC.md`: a paragraph beside
  the repair-outcome one, schema 21. A `changes/` fragment. The ticket's
  Resolution.

## Verification
- `cargo test -p greenlift-report by_model` → each Phase 1 case passes,
  asserting its bucket and count; `cargo test -p greenlift-ledger
  verify_candidate` → passes; `cargo test -p greenlift-report` → green.
- `cargo clippy -p greenlift-report -p greenlift-ledger --all-targets -- -D warnings` → exit 0.
- Piloted: the worktree's `relais report --since 2026-11-10 --json` on
  the real ledger (read-only) → schema 21; each model's accepted and
  salvage totals equal a read-only sqlite count over the window; all
  buckets sum to the window's root runs; every salvage actor
  `orchestrator`; every stored reason parses (measured: 0 unparseable).
  The new section is ≤ 80 columns by `wc -L`; two `--json` runs `cmp`
  identical.

## Decision log
- 2026-12-10 — the model is the worker's of the run's LAST attempt,
  because its candidate is the one accepted or salvaged; `models_used`
  is not used, because it includes reviewers.
- 2026-12-10 — a `kind: verify` run is credited to its candidate's source
  run's worker model (the attempt `candidate.index` names when set, else
  the last), because 18 of the 64 salvaged runs since 11-10 are verify
  runs with no worker model of their own; the source run is `superseded`,
  because counting it too would score one candidate twice.
- 2026-12-10 — an open decision is `awaiting_answer`, not a work stop,
  because its run may still become a contained salvage.
- 2026-12-10 — `WorkerAttempt` gains `index` (its one constructor), so a
  verify candidate's `index` finds its attempt without a second query.
- 2026-12-10 — four existing report tests recorded made-up reasons (`t`,
  `checks_failed`, `ended`); they now record `behavioral_failure`, because
  the section first refused an unknown reason as a corrupt ledger.
- 2026-12-10 — reversed at code review (unix): an unknown stored reason,
  from the decision row or a transition, is counted under `other` as
  `unknown:<reason>`, because a reason a newer relais adds would otherwise
  fail an older binary's whole report; the four fixtures are back as on
  main, and the test asserts the `unknown:` key.
- 2026-12-10 — `features/report-cost-and-outcomes.md` gains a Rule for
  the section, the feature delta every code reviewer asked for.

## Outcome
Observed (input → expected → actual):
- `cargo test -p greenlift-report --lib -- by_model` → each case passes →
  5 passed (buckets and rate, actors apart and approve counted apart,
  verify credited to the indexed attempt with the source `superseded`,
  `(no worker model)` last and an unknown reason `Corrupt`, 80-column
  wrap with an uncut 40-character model).
- `cargo test -p greenlift-ledger` → green, `verify_candidate` included →
  189 passed. `cargo test -p greenlift-report` → green → 89 passed.
- `cargo clippy -p greenlift-report -p greenlift-ledger --all-targets --
  -D warnings` → exit 0 → exit 0.
- Piloted on a `.backup` copy of the ledger (`XDG_STATE_HOME` pointed at
  it), `relais report --since 2026-11-10T00:00:00Z --json` → schema 21 →
  21; 672 root runs, every one in one bucket (sum 672); salvages 64 = 28
  contained / 30 uncontained / 6 unknown, all `orchestrator`, equal to the
  sqlite count; accepted 251 equal to the sqlite count of `accepted` runs.
  sonnet 80% (237/296), haiku 95% (41/43), opus 33% (1/3), `(no worker
  model)` 108 runs, 97 infrastructure stops.
- The text section cut with `sed -n '/^outcomes by worker model/,/^$/p'`
  → `wc -L` ≤ 80 → 75. `jq -S .model_outcomes` of two runs → `cmp`
  identical → identical.
- `cargo test -p relais --test it -- report holdout review_outcome
  session_router dataset_seed learning_cycle` → green → 1 failure first, a
  pinned `schema_version` 20 in `holdout_report.rs`; it and the two pins in
  `runner/tests/holdouts.rs` now read 21, and the reruns pass (6 and 1).
- After the code-review fixes, the pilot again on the ledger copy, since
  2026-11-10 and since 1970 → every run in one bucket, no `unknown:` key →
  672/672 and 2036/2036 runs, 64 and 397 salvages, no `unknown:` key; the
  section is 75 columns wide. `cargo test -p greenlift-report` → 91
  passed; clippy on both crates → exit 0.
- After the whole-number rate fix (5a905a601): `cargo test -p
  greenlift-report --lib -- by_model` → passes, `rate 29% (29/100)`
  pinned → 7 passed; `cargo clippy -p greenlift-report --all-targets --
  -D warnings` → exit 0 → exit 0. The first render showed `2:behavioral_failure`
  (no space after the colon); fixed, the width test now pins the space.

## Implementation review
- implementation-review (opus): r1 approve-with-changes (118k, 234 s): weak names, `bump` out-param, status, wording, all fixed; delta approve-with-changes (51k, 94 s): float rate fixed; delta 2 approve-with-changes (29k, 62 s), Outcome line added.
- backend (sonnet): r1 approve-with-changes (68k, 84 s): reject and cycle tests added; deliberate: an unreadable contract stays not-verify, as `run_is_verify` reads it. Delta approve (31k, 41 s).
- lang:rust (sonnet): r1 approve-with-changes (64k, 39 s): fixed; deliberate: `Option<bool>` containment, the double contract read, `pub` items in a private module. Delta approve (30k, 22 s).
- unix (sonnet): r1 approve-with-changes (48k, 48 s): an unknown reason now counts as `other`, not `Corrupt`. Delta approve (30k, 12 s).
- tui (sonnet): r1 approve-with-changes (63k, 29 s): legend, labels; delta found the floored rate, fixed; deliberate: no hint line for `unknown:` keys. Delta 2 approve (16k, 10 s).

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=2800821cbcc6 -->
