---
status: active
branch: prog/follow-ups/f167-relais-counts-warn-pass-exit-4
repos: [relais]
adrs: []
plan-id: p-01M8JGCAFH4ZX1GRA4PRY3Q9D9
---
# relais counts a warn pass's exit 4 as a pass

## Review panel

none — approve if matching greengate's `passed under warn` report line (pinned by #566's own test) is an acceptable contract until a stamps state exists.
📍 relais · 2 phases · 1 release · 1 step for you · next: Phase 1. Panel: backend, lang:rust, lang:typescript, tui, unix (all opus).
**Changed by review:** deferred `— not stamped` and argv-foreign ids handled; `retryable` guard; the pane reads `passed_under_warn` through one `checkFailed`.
**Verdicts:** final: 4 approve, 1 approve-with-changes (tui, low); 5 carried; words 974 → 1294 (×1.33, fixes and the new pane scope); remove 1 (backend#1 ordering), merge 0.
📄 Full reviews: [2026-11-29-relais-counts-warn-pass-exit-4.reviews.md](2026-11-29-relais-counts-warn-pass-exit-4.reviews.md)

## Picture

none: one predicate on an existing check outcome, no new shape.

## Goal

Programme: decisions `docs/programmes/follow-ups`, ticket
`f167-relais-counts-warn-pass-exit-4`. The programme's approval covers this
plan (ADR-0080).

greengate#566 (f129, merged 29e515d6, unreleased) makes `amont run --stamp`
of a push gate whose severity is `warn` and which passed write no stamp: it
prints `! <id> not stamped: passed under warn` and exits 4. relais judges a
check by its exit status alone, so a profile command stamping such a gate
would read as failed and be repaired, and `amont stamps` would then answer
`absent` for that id, a gap. After this change relais counts that exit 4 as
a pass and does not ask amont for a stamp that #566 never writes. No
profile stamps a warn push gate today (`relais.toml:87-132`,
`stamps.rs:263`): this lands ahead of the first one, and installing #566
first breaks no present run.

## Non-goals

- `not stamped: warned` (greengate `Outcome::Warned`, what f135 saw on
  6.1.0: the gate found advisories or vulnerabilities that do not block) stays
  a failure. Counting a non-blocking finding as a pass changes what relais
  verification means; it is filed as a follow-up question, not decided here.
- Every other exit-4 reason stays a failure: `failed, set to warn`,
  `deferred, no host slot freed`, `could not run`, `judged nothing`,
  `not opted in here`, `repaired files`, `skipped, an earlier gate failed`,
  `no push ref to judge`, `nothing it judges changed since the base`.
- `amont stamps` parsing is unchanged: #566 adds no state.
- `base_is_proven` is unchanged: a profile that stamps a warn push gate is
  never proven from stamps (the id is `absent`), so its baseline always runs.
  relais's own profile stamps no warn gate today. Accepted gap.
- The `CheckEnded` event keeps the real exit status (4); the receipt keeps
  `ended = Exited(4)`. Nothing rewrites how the process ended. The event
  gains an optional `passed_under_warn: [ids]` (omitted when empty), so the
  pane does not judge the check by `exit !== 0` alone (`timeline.ts`
  `check_ended`, `closeStep`): its row reads
  `<label> · exit 4 · passed under warn: <ids>`, with no `FAIL`.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

- A profile command whose argv starts `amont run --stamp`, which exits 4, and
  whose whole log (`run_attempt`'s `log_bytes`, not the 64 KiB tail; ANSI codes stripped) has at least one line
  `<sign> <id> not stamped: passed under warn` (optionally followed by
  `; completion not recorded` or `; its identity cannot be worked out`), and
  whose every `not stamped` line is such a line, is a pass. A `not stamped`
  line is any report line containing `not stamped:` or ending `— not stamped`
  (greengate's deferred line, run_stamp.rs:432, has no colon and exits 4). A line counts only
  when it is the whole line (ANSI stripped) and its id is a gate named after
  `--stamp` in argv, or that gate's `pre-push-` id; gate output in the shared
  stdout+stderr log cannot add or hide one. The ids from
  those lines are recorded on the check as `passed_under_warn` (receipt
  field, omitted when empty; an older receipt reads empty).
- `CheckOutcome::failed()` is false for it, so the failure list, repair,
  baseline comparison and the flaky/retry logic treat it as a pass.
  `retryable` (verify/mod.rs:1380) reads `ended` directly today, so it gains
  an early `if !outcome.failed() { return false; }`; a test with
  `retry: Some(1)` asserts a warn pass runs once (`attempts` empty, not flaky).
- `stamps::gates_to_ask` drops gates by `check.failed()` instead of the raw
  exit status, and `stamp_gaps` gains a `warn_passed: &[String]`
  parameter (the union of the checks' `passed_under_warn`) and does not report
  `absent` for an id in it. Any other id of the same short name
  (`cargo-test` → `pre-commit-…` and `pre-push-…`) is still asked and must
  be vouched.
- Anything else that exits 4 is a failure, as today.

## Phases

- [x] Phase 1 — detect and count the warn pass: `crates/relais/src/verify/stamps.rs`,
  `crates/relais/src/verify/mod.rs`, `crates/relais/src/runner/verification.rs`,
  the other `CheckOutcome` literals (`crates/relais/src/ledger/check_timings.rs`,
  `crates/relais/src/runner/carry.rs`, `crates/relais/src/verify/holdout_run.rs`),
  `crates/relais/src/protocol.rs`, `docs/SPEC.md`, `claude-plugin/hooks/timeline.ts` (one exported `checkFailed(c)` predicate used by `closeStep`, `check_ended` and `claude-plugin/hooks/pane.ts:484,598,600`; `Check` gains optional `passedUnderWarn?: string[]`, set only from a non-empty all-string `passed_under_warn` array),
  `claude-plugin/tests/views/relais-pane.test.ts`, `CHANGELOG.md`
- [ ] Phase 2 — release relais (next minor, `tag-release`) and install the released
  binary on this machine: `CHANGELOG.md`

### 🧑 Your steps

- `/plugin` reinstall of the relais plugin — because the plugin install is the person's (the binary is installed by the agent)

## Decision log

- 2026-11-29 — match the #566 report line text, not exit 4 alone: exit 4 also
  means deferred, unrunnable or judged nothing, which must stay failures.
- 2026-11-29 — match greengate's report text, not a new `amont stamps --json`
  state: #566 is merged with an integration test pinning `passed under warn`
  and exit 4, and a new state is a greengate change outside this ticket
  (filed as a follow-up). The matcher carries a `holds-until` naming
  greengate `run_stamp.rs` `report()`.
- 2026-11-29 — record ids, not a bool: the report names resolved ids while
  argv carries short names that can resolve to two ids; dropping the whole
  short name from the stamps question would stop checking a sibling id.
- 2026-11-29 — `warned` stays a failure (Non-goals); the f135 unblock is #566's
  one-hour push completion, not a relais profile.

## Verification

- `cargo test -p relais --lib verify::stamps::` → the parser cases hold: a
  lone warn pass; a warn pass beside `stamped` and `covered by` lines; the
  `; completion not recorded` suffix; ANSI-coloured lines; negatives
  (`failed, set to warn`, `warned`, `deferred …`, exit 4 with no warn line,
  a warn line beside a `judged nothing` line, a warn line beside a
`deferred, no host slot freed — not stamped` line, a non-stamp command exiting 4,
a warn line whose id is not a gate named in argv).
- `cargo test -p relais --lib verify::` → an end-to-end `run_observed_within`
  test: argv `amont run --stamp advice`, with the spec's `env` setting `PATH`
  to a test dir whose fake `amont` prints the #566 line and exits 4 (no
  process-wide PATH change) → `failed()` is false and `passed_under_warn`
  holds `pre-push-advice`; the same fake exiting 1, or printing `warned`
  with exit 4, fails. If the child `PATH` does not reach program lookup, the
  test calls the same detection function `run_attempt` calls, on a real log
  and exit from a `sh` fake, and says so.
- `stamp_gaps` test: `absent` for a warn-passed id is no gap; `absent` for
  its sibling id still is.
- Plugin test: in an open verifying step, a `check_ended` with `exit: 4` and
  `passed_under_warn` prints no `FAIL`, and after the step closes its state is
  `done`; without the field, or with `passed_under_warn: []`, it prints
  `FAIL … exit 4` and the step closes `fail`. Pane test: a step with a
  warn-passed check before a check with exit 1 shows the exit-1 check's output
  under the failure.
- Full `cargo test -p relais --lib`, `cargo clippy -p relais --all-targets -- -D warnings`
  with `PATH=$HOME/.cargo/bin:$PATH`.
- Pilot: build this branch's relais, not installed; on a scratch git repo
  with greengate built from amont origin/main (#566) and a `warn` pre-push
  gate, run `amont run --stamp <gate>` and feed its real log and exit through
  the detection (a test binary or `cargo test` reading that log path) →
  counted a pass. If greengate from main cannot be built here, the #566
  integration test's asserted text (`passed under warn`, exit 4) and the
  `report()` format stand as the source, and that is said here.

## Observed (2026-11-29)

- `cargo test -p relais --lib -- warn stamps::` (after the review fixes,
  rebased on origin/main f7b869d2e) → 37 passed, among them
  `a_warn_pass_is_read_from_the_report_and_nothing_else_is` (lone, beside
  stamped/covered/gate output, both `; …` suffixes, ANSI; negatives `warned`,
  `failed, set to warn`, `judged nothing`, deferred `— not stamped`, an id the
  argv does not name, a `pre-commit-` id, exit 1/0, a non-stamp argv; only the
  gate's own and `pre-push-` ids are read),
  `a_warn_passed_id_is_no_gap_but_its_sibling_is` (with the forged-receipt
  loop: the ids beside `Exited(1)`, `TimedOut`, `Signalled` still fail), and
  end to end
  `a_stamp_that_passed_under_warn_exits_4_and_counts_as_passed` (fake `amont`
  found through the check's own `PATH`: exit 4 → `failed()` false, ids
  recorded, `retry: Some(1)` runs once, the event carries the field; exit 1,
  `warned` and deferred fail with no field).
- Mutation: `failed()` put back to `!ended.succeeded()` → the gap test and
  the end-to-end test fail; restored.
- Plugin: `claude plugin test` → 607 pass, 0 fail, among them the four
  `tests/warn-pass.test.ts` cases (warn pass; absent/empty/malformed field;
  the field beside exit 1 stays `FAIL`; warn pass before a real failure). Mutation: `pane.ts`'s `outputRowsOfFailed`
  put back to `exit !== 0` → the two-check pane case fails; restored.
- Pilot: greengate built from amont `origin/main` 0238bfd3 (with #566), a
  scratch repo with `pre-push advice *.txt warn node gate.js`, sandboxed
  config. `amont run --stamp pre-push-advice` → exit 4, `  ! pre-push-advice
  not stamped: passed under warn` (indented, after a `! testing the WORKING
  TREE …` line), completion note `passed-under-warn:…`. The same command run
  through relais's `run_observed_within` (a throwaway ignored test, not
  committed) → `Exited(4)`, `failed=false`, ids `["pre-push-advice"]`, event
  `"passed_under_warn":["pre-push-advice"]`. A first run without `node` on the
  check's PATH printed `not stamped: could not run` and relais counted it
  failed, as it must.
- Older relais reading a receipt with the field: `CheckOutcome` has no
  `deny_unknown_fields`, so serde ignores it.
- Carried from review, done in code: the id filter applies to every
  `not stamped` line; only the gate's own and `pre-push-` ids are read (the
  unix round-2 low suggested `pre-commit-` too; the implementation review
  dropped it, since #566 is push gates only); `pane.ts:485` goes through
  `checkFailed`; the
  local `checkFailed` in `closeStep` is renamed `anyFailed`.

## Implementation review

- implementation-review: approve on c5b39a75 (round 1 + 2 deltas, opus): `value`, `c`, test `m` renamed; Observed committed here; Phase 1 list deliberate: actual files are `claude-plugin/tests/warn-pass.test.ts` (not relais-pane.test.ts), `check_timings.rs` untouched. 166k, 130 s.
- backend: approve (delta); fixed: log-read error keeps the real exit, the pane reads the field only beside exit 4, no `pre-commit-` ids. 95k, 79 s.
- lang:rust: approve (delta); fixed: `failed()` needs `Exited(4)` (forged-receipt test), `strip_ansi` peeks, `CheckEnd` imported; deliberate: no prefix helper shared with `states_of` (the sets differ on purpose). 80k, 70 s.
- unix: approve (delta); fixed: real exit on read error, `pre-commit-` dropped. 89k, 63 s. tui: approve; fixed: the FAIL text goes through `checkFailed`. 89k, 51 s.
- CI fix after the close: Windows could not compile the end-to-end test's unix fake; `#[cfg(unix)]` on it and its helper (117a4bf80). implementation-review delta: approve. 51k, 24 s.
- Next: Phase 2, release relais and install it here.

## Rollback

Revert the relais PR before greengate with #566 is installed. The receipt
field is `serde(default)` and omitted when empty; whether an older relais
reads a receipt carrying it (no `deny_unknown_fields` on `CheckOutcome`) is
checked once in the implementation and recorded here. Until the
person reinstalls the plugin, the pane shows `FAIL … exit 4` for a warn pass
the binary counts; no present profile hits it.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,lang:typescript,tui,unix body-sha=de978e6d0539 -->
