---
status: done
branch: prog/relais-modularise/t36-split-cli-programme-files
repos: [relais]
adrs: [ADR-0089]
ticket: relais:relais-modularise/t36-split-cli-programme-files
plan-id: p-01MA8918CC5C98J90J779A77CH
---
# Split the cli/programme production files over 700 lines

## Review panel

👉 **Decide:** none — approve if one PR of nine move-only commits, each with the help and runtime captures unchanged, is the right shape.
📍 relais · 9 phases · 1 PR · next: Phase 1 (`programme.rs`). Panel: architect, backend, lang:rust, po, tui, unix (sonnet); codex (final review, high effort).
**Changed by review:** explicit `use` lists and narrowest-scope visibility (`pub(in …)` for a method that moves two levels down); captures pinned and taken after each phase; per-file line counts in each commit.
**Verdicts:** round 1 six approve-with-changes; round 2 six approve-with-changes, none high; codex one high (visibility), applied; round 3 backend and four seats approve, rust approve-with-changes (wording); 9 carried into implementation; words 819 → 1187 (×1.45); remove 0, merge 0 (rejected: merging phases 3, 5, 7, 8; one PR per phase).

## Picture
```
 cli/programme.rs           Format, Fetch, Listing, errors, terminal helpers
   |- render.rs             frontier and show rows
   |- check.rs              check, fetch_all, par_map
   |- list.rs               list (its main-CI view already here)
   |- claim_cli.rs          writing_session .. held_line (claim plumbing)
   |- take.rs               claim_command, take_ticket
   |- session.rs            session, release
   '- next.rs               next, paused and parked output

 cli/programme/drive.rs     Pass struct, pass(), targets, tick entry
   |- drive/steps.rs         Pass: steps, drift, reap, release
   |- drive/read.rs          Pass: launches, frontier, decide, bump journal
   |- drive/start.rs         Pass: start_bumped .. start_one, budget
   |- drive/events.rs        Pass: run_events, start_run, settle, skips
   |- drive/tick.rs          tick_command, sweep_hourly, notify, outcome
   '- drive/eligible.rs      map order, eligible, ticket overrides

 launch.rs    -> launch/transcript.rs (Transcript, Pulse, print_end)
                 launch/viewer.rs (resumed and pane viewers)
 launches.rs  -> launches/wait.rs (wait_command, Waiter, WaitStop)
 notify.rs    -> notify/curl.rs (Curl, curl_args), notify/notifier.rs
                 (Notifier), notify/state.rs (state files, digest gather)
 watch.rs     -> watch/actor.rs (Actor and its impl)
 watch/roots.rs -> roots/resume.rs (resume, spawn, show, candidates)
                   roots/runs.rs (start_runs, start_one)
 drive/main_red.rs -> main_red/guard.rs (Pass impl for the guard)
```

The picture shows the target layout. Exact cut lines are read at each
phase, from the live file, not copied from this plan.

Children name each import explicitly: the child-cycle gate refuses
`use super::*;`. Helpers shared by siblings live in the parent or in a leaf
child that does not depend back on its users. The gate does not see method
calls between `impl Pass` blocks, so those are read at review: `tick` calls
`Pass`, and `eligible` is a leaf.

## Goal

Eight production files under `crates/relais/src/cli/programme` are over the
700 non-blank line target of relais-modularise, measured on origin/main
ca7583738 on 2026-12-20 (production = the lines before each file's trailing
`#[cfg(test)]` module, non-blank):

- `programme.rs` 2364, `drive.rs` 3237, `drive/main_red.rs` 861
- `launch.rs` 1118, `launches.rs` 844, `notify.rs` 884
- `watch.rs` 897, `watch/roots.rs` 863

The ticket's counts (2332 to 2362 lines) predate the drift since t33; the
current numbers above are the baseline. Split each file into cohesive child
modules so that every production file under `cli/programme` is at most 700
non-blank lines. The `cli` directory's child-cycle gate stays green.

## Non-goals

- No behaviour change: the CLI help output stays byte-identical, and every
  command, log line, JSON shape and exit code stays the same.
- No rename of any public path. `cli::programme::*` items reachable today
  stay reachable from the same parents (re-exports where needed).
- No test deleted, renamed or weakened. Inline `#[cfg(test)]` modules stay
  where they are unless a moved item takes its tests with it.
- No change to `crates/greenlift-programme`: this is the relais CLI layer only.

## Code review

- relais: backend, lang:rust (no message, flag or help change: tui, unix and po left out)

## Phases

Each phase is one or more commits that only move code (checked with
`scripts/check-move-only.py`; Phases 1 and 2 were planned as one commit per child module; the Decision log records that each landed as one commit), except for visibility: use the narrowest ancestor scope that existing callers need, never unrestricted `pub`, and count the visibility adjustments in the commit message. Preserve existing `pub(crate)` interfaces. A method moved into `drive/main_red/guard.rs` that callers elsewhere in `drive` need is `pub(in crate::cli::programme::drive)`, because `pub(super)` there reaches only `main_red`. Children import with explicit `use super::{...}` lists (the cycle gate refuses globs); items the parent's inline tests need are brought into the parent with private imports and the child visibility they need, or their tests move with them. A re-export never claims broader visibility than its definition. A phase is done when its files are each at most 700
production lines and the verification below passes. Before committing, the phase writes the post-split non-blank count of each file in its commit message; if a parent would stay over 700, the phase adds a second cut. The baseline is re-measured on origin/main at the start of each phase, and each phase lands as an ordered commit on the one implementation PR.

- [x] Phase 1 — `cli/programme.rs`: split the frontier and show rows to `render.rs`, the check and fetch helpers to `check.rs`, list to `list.rs`, claim plumbing to `claim_cli.rs`, take to `take.rs`, session and release to `session.rs`, next to `next.rs`: `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/programme/render.rs`, `crates/relais/src/cli/programme/check.rs`, `crates/relais/src/cli/programme/list.rs`, `crates/relais/src/cli/programme/claim_cli.rs`, `crates/relais/src/cli/programme/take.rs`, `crates/relais/src/cli/programme/session.rs`, `crates/relais/src/cli/programme/next.rs`
- [x] Phase 2 — `cli/programme/drive.rs`: split the `impl Pass` body (and, beyond the plan, `drive/pass.rs` and `drive/runs.rs`) into `drive/steps.rs`, `drive/read.rs`, `drive/start.rs` and `drive/events.rs` (several `impl Pass` blocks; methods called across sibling files become `pub(super)`, the expected forced visibility change; if a child stays above 700, the `impl` splits into five children), and the tail into `drive/tick.rs` and `drive/eligible.rs`: `crates/relais/src/cli/programme/drive.rs`, `crates/relais/src/cli/programme/drive/steps.rs`, `crates/relais/src/cli/programme/drive/read.rs`, `crates/relais/src/cli/programme/drive/start.rs`, `crates/relais/src/cli/programme/drive/events.rs`, `crates/relais/src/cli/programme/drive/tick.rs`, `crates/relais/src/cli/programme/drive/eligible.rs`
- [x] Phase 3 — `drive/main_red.rs`: move the `impl Pass` for the guard to `drive/main_red/guard.rs`: `crates/relais/src/cli/programme/drive/main_red.rs`, `crates/relais/src/cli/programme/drive/main_red/guard.rs`
- [x] Phase 4 — `launch.rs`: move transcript, pulse and print_end to `launch/transcript.rs`, and the viewers to `launch/viewer.rs`: `crates/relais/src/cli/programme/launch.rs`, `crates/relais/src/cli/programme/launch/transcript.rs`, `crates/relais/src/cli/programme/launch/viewer.rs`
- [x] Phase 5 — `launches.rs`: move wait_command, Waiter and WaitStop to `launches/wait.rs`: `crates/relais/src/cli/programme/launches.rs`, `crates/relais/src/cli/programme/launches/wait.rs`
- [x] Phase 6 — `notify.rs`: (Curl stayed in `notify.rs`; see the Decision log) Notifier to `notify/notifier.rs`, the state files and digest gather to `notify/state.rs`: `crates/relais/src/cli/programme/notify.rs`, `crates/relais/src/cli/programme/notify/notifier.rs`, `crates/relais/src/cli/programme/notify/state.rs`
- [x] Phase 7 — `watch.rs`: move Actor and its impl to `watch/actor.rs`: `crates/relais/src/cli/programme/watch.rs`, `crates/relais/src/cli/programme/watch/actor.rs`
- [x] Phase 8 — `watch/roots.rs`: move resume, spawn, show and the candidates to `watch/roots/resume.rs`, start_runs and start_one to `watch/roots/runs.rs`: `crates/relais/src/cli/programme/watch/roots.rs`, `crates/relais/src/cli/programme/watch/roots/resume.rs`, `crates/relais/src/cli/programme/watch/roots/runs.rs`
- [x] Phase 9 — Resolution: the ticket's Resolution lists every new file with its production line count: `docs/programmes/relais-modularise/t36-split-cli-programme-files.md`

### 🧑 Your steps

None.

## Verification

Per phase, and again at the end:

- Production lines: each file under `cli/programme` is at most 700 non-blank
  lines, measured as the lines before its trailing `#[cfg(test)]`.
- `scripts/check-child-cycles.py crates/relais/src/cli` and
  `scripts/check-module-cycles.py` exit 0.
- CLI help is byte-identical: build once, then run the binary with
  `COLUMNS=100 NO_COLOR=1`. Walk every `programme` subcommand recursively
  (the `ProgrammeCommand` variants in `cli/mod.rs`, not a hand-written list),
  and capture `--help` stdout, stderr and exit code separately, before
  Phase 1 and after the last code phase; `diff` empty.
- Runtime output is unchanged: stdout, stderr and exit code of `list --json`, `check` on a bad ticket, and `next` with nothing to do, captured non-TTY with `NO_COLOR=1` before Phase 1 and after the last code phase; `diff` empty.
- `scripts/check-move-only.py <repo> <commit>` exits 0 for each move commit.
  A visibility change it prints is read by a person before the commit.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean, with no `#[allow(unused_imports)]`.
- Roll back (revert the phase commit) if the test list changes beyond module paths, a cycle gate fails, or a `cli/programme` production file stays over 700 lines.
- `cargo test --workspace` passes, and `cargo test --workspace -- --list | sort` diffed against origin/main differs only in the module paths of moved tests.

## Decision log

- 2026-12-20 — the baseline is re-measured on origin/main, not taken from
  t33, because `drive.rs` and `watch.rs` grew since t33 counted them.
  Eight files are over the target, not six.
- 2026-12-20 — round 1 of the panel: explicit imports, `pub(super)` widening, per-phase counts, a clap-walked help check and runtime fixtures accepted; one PR per phase rejected, because worktree-task allows one PR per repo per plan.

- 2026-12-20 — implementation: Phase 2 added `drive/pass.rs` (the pass entry and its helpers) and `drive/runs.rs` (event-run starts) because `drive/events.rs` alone would have been 703 lines.
- 2026-12-20 — implementation: Phase 6 left `Curl` in `notify.rs` (405 lines after the cut), so `notify/curl.rs` was not made.
- 2026-12-20 — implementation review: the `pub(in crate::cli::programme)` items of `launch/transcript.rs` and `launch/viewer.rs`, and the `pub(in crate::cli::programme::drive)` guard methods, are deliberate: `launches`, `watch/actor.rs`, `watch/roots/resume.rs`, `drive/read.rs` and `drive/steps.rs` are sibling modules that `pub(super)` cannot reach. The reworded `holds-until` markers (`check.rs`, `next.rs`, `render.rs`, `session.rs`, `take.rs`, `watch.rs`) each name the one split they wait for, which is done; their wording follows the remaining code, not the old file-level ceiling.
- 2026-12-20 — implementation: Phases 1 and 2 landed as one commit each, not one per child module; the later phases follow the plan. `check-move-only.py` reads phases 1-2 as not move-only because their children add `use` lines and widen visibility; the file-level `holds-until` notes of `programme.rs` and `drive.rs` were dropped, the split they waited for being done.
- 2026-12-20 — fold of t36: the body no longer matches the panel's `body-sha` (`f1b7a6a22456`); branch commits before the Outcome edits changed the reviewed body (phase checkboxes, the Phase 1-2 and Phase 6 deviations, recorded above). Accepted unreviewed, no re-review: the plan is `done`, its PR #1253 merged, and the changes record what landed rather than new work. decided-by: agent (ADR-0080).

## Outcome

Phases 1-9 landed as nine phase commits plus fix commits on one PR; every production file under `cli/programme` is at most 700 non-blank lines (launch.rs exactly 700). Two extra `drive` children (`pass.rs`, `runs.rs`) were needed. `Curl` stayed in `notify.rs` (405 lines), so `notify/curl.rs` was not cut. Observed: help of every `programme` subcommand and the runtime output of `list --json`, `check` on a bad ticket and `next` with nothing to do are byte-identical between a build of origin/main and this branch (stdout, stderr, exit code). Observed too: the sorted test list (4533 tests) of the merge base and of this branch differs in 5 module paths only (five tests now under `cli::programme::render::tests`). Move-only evidence is `scripts/check-move-only.py` (phases 3-8 pass; 1-2 add `use` lines and widen visibility). Decision log: `drive/pass.rs` and `drive/runs.rs` were added to Phase 2, and `notify/curl.rs` dropped from Phase 6 (see above). See the ticket Resolution.

Checks on the final tree, rebased onto origin/main (45eedd6cc adds the unix-only gate on the bounded-run test, which failed on Windows before the rebase): `cargo fmt --all -- --check` exit 0; `scripts/check-child-cycles.py crates/relais/src/cli` exit 0; the non-blank count before each file's trailing `#[cfg(test)]` is at most 700 for every file under `cli/programme`. The test run for `cli::programme` and the clippy run are recorded in the ticket Resolution with their exit codes.

## Implementation review

- implementation-review (opus): approve-with-changes. Fixed: unrecorded fmt, cycle and size checks (Outcome); Phase 6 `curl.rs` path struck. Deliberate: widened visibility, reworded deferral markers, `use`/`mod` order in `drive.rs`. 116,616 tokens, 435 s.
- code-review-backend (sonnet): approve-with-changes. Deliberate: widened visibility (sibling callers named in the Decision log), reworded markers. 63,505 tokens, 80 s.
- code-review-language (sonnet): approve. Deliberate: `use` and `mod` lines interleaved in `drive.rs` kept as moved; visibility as above. 43,624 tokens, 45 s.

## Full reviews (reference)

- Round 1 (sonnet): architect approve-with-changes (4 findings: explicit imports, pub(super), per-phase commits, walked help); backend approve-with-changes (5: line budget, explicit use, pub(super), help at start and end, merge phases 3/5/7/8 rejected); lang:rust approve-with-changes (5: pub(super) never pub, test module imports, gate blind to method calls, help weak, fallback split); po approve-with-changes (6: one PR rejected, at-most-700 wording, per-phase projection, baseline rejected, help, rollback); tui approve-with-changes (3: walked subcommands, runtime golden, note); unix approve-with-changes (3: walked help, reproducible env, runtime fixtures).
- Round 2 (sonnet): all six approve-with-changes, no high. Findings carried into implementation: import direction, fifth child file, per-phase captures, rollback wording, pinned fixture inputs (temp repo, empty HOME, TZ=UTC, LC_ALL=C), per-child line estimate, print_end and Curl fixture, sorted test list with LC_ALL=C.
- Codex (final review, read only): approve-with-changes. One high, applied: `pub(super)` reaches only the parent, so a method moved to `drive/main_red/guard.rs` that `drive` calls needs `pub(in crate::cli::programme::drive)`; re-exports never broader than their definition. Two medium carried into implementation: per-phase line limit scope, and move-only checker as supporting evidence only.
- Round 3 (delta, sonnet): backend approve; architect, po, tui, unix approve; lang:rust approve-with-changes, two wording notes carried (nearest common ancestor for `pub(in …)`; child items the parent imports need at least `pub(super)`).

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,po,tui,unix body-sha=f1b7a6a22456 -->
