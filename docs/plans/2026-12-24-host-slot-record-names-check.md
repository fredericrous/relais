---
status: done
branch: prog/follow-ups/blue-quartz-host-slot-record-names-the-check
repos: [relais]
adrs: []
ticket: relais:follow-ups/blue-quartz-host-slot-record-names-the-check
plan-id: p-01MAJSME6Q7AY3X893ZTWTJ876
---
# Host slot record names the check

## Review panel

👉 **Decide:** none — approve if a readable name replaces the hash in the slot record only.
📍 relais · 2 phases · 1 PR · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet). ⚠ codex: usage limit, twice.
**Changed by review:** no argv beyond a plain subcommand; cap of 40 characters; a test through the holdout call site.
**Verdicts:** 4 approve-with-changes; 2 carried into implementation; words 679 → 841 (×1.24); remove 0, merge 0.
📄 Full reviews: [2026-12-24-host-slot-record-names-check.reviews.md](2026-12-24-host-slot-record-names-check.reviews.md)

## Picture

```
 relais slots, today                   relais slots, after
 -------------------                   -------------------
 app-wt · amont@fe8932cf · 6m          app-wt · clippy · 6m
 app-wt · setup:make@4a8dd697 · 1m     app-wt · setup: make toolchain · 1m
 app-wt · pnpm@8acb46d1 · 6m           app-wt · pnpm test · 6m
 app-wt · cargo@84a83abb · 2m          app-wt · holdout · 2m
```

A person reading the page sees which check runs, where the row used to show
a program and a hash.

## Goal

A person reading `relais slots`, `greengate slots` or a waiter's
"behind …" line can tell which of relais's checks holds or awaits a host slot.
Today the row reads `amont@fe8932cf`: every gate of a profile is an `amont`
command, so only the hash differs.

## Non-goals

- The check label (`program@hash`) itself. It pairs a baseline failure with
  the same command at the candidate, keys the disk estimate, the tries, the
  dispatch id and the check events. It stays as it is everywhere but the
  slot record.
- Adding `name` to this repository's `relais.toml` commands: it would change
  the policy's authority hash for a display name.
- Any change to the record's shape or to the `greenharness-slots` crate.

## Code review

- relais: backend, lang:rust, unix (tui left out: the page's code does not change, only the text of one field)

## Behaviour

The `command` field of relais's holder record, queue ticket and `released`
journal row holds the check's **slot name**, the first that applies:

1. a holdout: the word `holdout`, nothing else. A holdout's arguments stay
   off every channel but its kept log (SPEC §10), and the slot directory is
   one any process of the user reads, a worker included;
2. the command's `name` in the profile, when it declares one that is not
   blank;
3. an `amont run --stamp <gate>…` command: its gates, joined by a space
   (`clippy`, `pre-commit-cargo-test`), as the profile writes them;
4. otherwise the program's file name, then its leading plain words, two at
   most (letters, digits, `:`, `_`, `-`, not starting with `-`): `pnpm test`,
   `make toolchain`, `cargo test`, `sh`. No other argument is written: it may
   hold a secret, and `waits.jsonl` keeps it. A repository that wants more
   than `sh` declares a `name`.

A setup step's name is `setup: ` followed by rule 2, 3 or 4. Runs of
whitespace, control and invisible format characters become one space. A name
over 40 `char`s, the `setup: ` prefix included, is cut to its first 37
`char`s (never a byte slice) plus `...`, so the row mostly fits 80 columns. An empty argv gives `?`.

**Who needs the hash.** Nothing that reads the slot directory: `slot promote`
judges by ticket id and session and copies `command` into its row;
`waits.jsonl` readers (greengate, the decisions measure script) count rows by
tool, session and outcome; `relais slots` compares a holder's `command` with
the record of the same job, both now the new text. The disk estimate, the
tries and the dispatch id use the label inside relais, which keeps the hash.

## Phases

- [x] Phase 1 — the slot name: a `CheckRole` (`Check`, `Setup`, `Holdout`)
  field on `ObservedRun`, a `slot_name(role, spec)` function, a `slot_name`
  field on `Ask` that `slots::take` and `reuse_kept` give to `slots::holder`:
  `crates/greenlift-verify/src/verify/run.rs`,
  `crates/greenlift-verify/src/verify/heavy.rs`,
  `crates/greenlift-verify/src/verify/stamps.rs`,
  `crates/greenlift-verify/src/verify/mod.rs`,
  `crates/greenlift-verify/src/verify/heavy/tests.rs`,
  `crates/relais/src/runner/holdouts.rs`,
  `crates/relais/src/runner/tests/holdouts.rs`
- [x] Phase 2 — `docs/cli.md` says what the command column holds for a relais
  job; the release note `changes/host-slot-record-names-check.md`; the
  ticket's Resolution in
  `docs/programmes/follow-ups/blue-quartz-host-slot-record-names-the-check.md`

## Decision log

- 2026-12-24 — rule 4 is read as two words in all, the program counted, as the
  round 2 unix review asked: a second plain word can be a secret
  (`tool login hunter2` gives `tool login`). The cost: `pnpm run lint` and
  `pnpm run test` both read `pnpm run`; a profile that wants them apart
  declares a `name`.
- 2026-12-24 — the pack refresh commit was dropped at the rebase: main
  carries a newer pack.
- 2026-12-24 — the relais run that wrote this ended `budget_exhausted`: the
  suite hit its 1800 s limit under load with no failing test in its log. A
  second run (kind `verify`) was cancelled by the agent after `cargo-fmt`
  passed, still queued. No run accepted this candidate, so the ticket is held.
- 2026-12-24 — a role, not a free `slot_name` string at each caller, because
  the holdout rule is then one match arm and not something a caller can forget.
- 2026-12-24 — the gate id is shown as the profile writes it
  (`pre-commit-cargo-test`, not `cargo-test`), because greengate's own rows
  on the same page show full ids and the two name different gates.

## Verification

- Unit: `slot_name` over a named command, a one-gate and a two-gate stamp
  command, a blank `name`, a plain argv, a multi-line `sh -c` holding a secret
  word (name `sh`), a `--token=…` argument (absent), a 41-`char` non-ASCII
  `name`, an ESC and a bidirectional mark, an empty argv, a setup step, and a holdout whose argv holds a secret word → the names above; the
  holdout's name does not hold the word.
- Integration: a check and a two-step setup run under a real slot directory
  in a temp dir → `holders/slot-0.who` holds `"command":"<slot name>"` for
  each while the check event and outcome keep `program@hash`.
- Integration, the holdout call site (`crates/relais/src/runner/tests/holdouts.rs`):
  a run with a holdout whose argv holds a secret word, `shared_host_slots` set
  to a temp dir → the journal there holds `"command":"holdout"` and no file
  under it holds the word. It fails when `holdouts.rs` passes another role.
- Driven: with this branch's binary in a scratch repository whose profile runs
  `sleep` and an `amont run --stamp <gate>` command whose gate sleeps,
  `relais slots --once --width 80` during each check → the row shows the
  program's name, then the gate id, each with its age.

Observed on 2026-12-24:

- Unit and integration, `greenlift-verify --lib` at e7fc2b9a8, rebased on main: 244 passed,
  2 ignored; clippy of both crates clean.
- Holdout call site, `a_holdouts_argv_never_reaches_the_host_slot_directory`
  at e7fc2b9a8: passed.
- Driven, at the run's candidate (before the review fixes and the rebase): a scratch program calling the real setup and
  profile runners under one real slot, read with `relais slots --once --width 80`
  (not a whole `relais run`; `amont` was a stub that sleeps) → rows
  `setup: sleep 5`, `clippy`, `sh`; labels kept `program@hash`; a word in the
  `sh -c` script was in no file of the slot directory.
- Whole suite (`pre-commit-cargo-test`): **not passed**. It timed out at 1800 s
  in run-66356efa2c12b-6045, with every finished test green.
- 2026-12-25, rebased on main 3c797c77a (later main commits touch docs only): `cargo-fmt` and `clippy` stamped;
  `pre-commit-cargo-test` ran 14 test binaries green (the library 1295 passed,
  the CLI unit tests 459) before the session's 1 h limit cut it at load near
  40, inside the `it` binary; `slots_once` and `wait_run` passed on their own.
  CI's `make check` runs the whole suite before the merge.

## Implementation review

- implementation-review (opus): approve-with-changes; word count and pack refresh recorded above. 108k, 54 s.
- backend (sonnet): approve. 87k, 78 s.
- lang:rust (sonnet): approve-with-changes; both low findings fixed in 175c8398f. 60k, 32 s.
- unix (sonnet): approve. 53k, 34 s.
- Delta on 175c8398f: implementation-review approve-with-changes, two plan-text findings (the word limit stands in the Decision log; phases ticked); lang:rust approve. 38k, 24 s; 16k, 8 s.
- Rebased tree: implementation-review approve-with-changes (these records); backend, lang:rust, unix approve.

## Handoff

2026-12-25: relaunched after the hold; rebased, verified as above; lands with
its pull request once CI's `make check` is green.

## Outcome

The slot record names the check: `clippy`, `setup: make toolchain`,
`holdout`, where it read `amont@<hash>`. It lands with its pull request once
CI is green.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=ae26ff3b6cec -->
