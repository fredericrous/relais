# Full reviews (reference): held preview checked against plan

## Round 1

- backend (sonnet, 18k tokens, 19 s): approve-with-changes. 1 high (no bound on relaunches: accepted, once per ticket), 2 medium (substring match: decision log; grep reads any committed line: stated), 2 low (a pass line on the override; wiring through a pure helper): all accepted.
- lang:rust (sonnet, 19k, 25 s): approve-with-changes. 1 high (`run_git` maps exit 1 to an error: accepted, a sibling keeps the `ProcessEnd`), 2 medium (how refs combine; wiring untested), 2 low (any-line grep; t2 beside t20): all accepted.
- tui (sonnet, 16k, 15 s): approve-with-changes. 2 medium (warnings name their consequence; the warning counts through `warn`) and 1 low (first line of the error) accepted; 2 low rejected (a test of the launch's stderr warning: an `eprintln` no unit test captures; renaming `<date>-<slug>`: it matches the launch brief and the skill).
- unix (sonnet, 15k, 16 s): approve-with-changes. 2 medium (CRLF and trailing comment; a tree with no `docs/plans`), 2 low (refs from the listing; launch exit unchanged): all accepted.

## Round 2

- backend (21k, 10 s): approve-with-changes, every round-1 finding resolved. Carried into implementation: when `preview_relaunch` is written (settled by Codex 1); the per-ticket wording; the two `branch_plan` Verification bullets merge; a check that a read error warns once and counts one failure.
- lang:rust (16k, 9 s): approve. Carried: a serde test of `preview_relaunch` (now in the body through Codex 2).
- tui (14k, 7 s): approve. Carried: the pass line ends `; no hold recorded`; an empty git error prints `exit <code>`.
- unix (18k, 8 s): approve. Carried: exit 1 with output is an error.

## Codex

approve-with-changes. 1 high (a retry or recovery of the same event must keep its relaunch brief: applied), 1 high (`#[serde(default)]` and a legacy-store test: applied), 1 medium carried into implementation (git config such as `grep.lineNumber` changes the grep's output: pass `-G --no-line-number --no-column --no-color`, and test under that config).

## Re-run on the final body

- backend (19k, 11 s): approve-with-changes. Carried: a Decision-log line for the crash between the mark and the spawn seen from another event key; the grep flags; the warn-count check.
- lang:rust (13k, 9 s): approve. Carried: the `preview_without_plan` test says the event's own marked entry gives `Some(key)`.
- tui (11k, 7 s): approve. Carried: a retry's pass line says it is a retry.
- unix (12k, 9 s): approve. Carried: a `branch_plan` test under `grep.lineNumber`, `grep.column` and `grep.patternType`.
