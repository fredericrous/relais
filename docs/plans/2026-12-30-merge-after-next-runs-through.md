---
status: done
branch: prog/fleet-orchestrator/smooth-jungle-a-test-runs-the-merge-after-next-command-through
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/smooth-jungle-a-test-runs-the-merge-after-next-command-through
plan-id: p-01MB2MVT6867RNX5HM341FH41D
---
# A test runs the merge-after `next:` command through the binary

## Review panel
📍 relais · 1 phase · 291 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Verdicts:** 4 approve; 0 carried; words 228 → 291 (×1.28, high findings exempt).
👉 **Decide:** none — approve if one replay of the printed command is enough.
**Changed by review:** the `next:` line under the cause; call count once then twice; pass exits 1.

## Picture
```
 greenlift programme stranded --dry-run
   gh pr view 7 --repo acme/other --json state  (stub: exit 1)
   stderr: next: gh pr view 7 --repo acme/other --json state
                     │
                     ▼  sh -c "<that command>", same PATH
   exit 1, "not found here", the stub logs the same gh call again
```
The pass prints a command; the test runs it and checks it repeats the failed read.

## Goal
The `next:` line the stranded pass prints when it cannot read a `merge-after:`
PR is checked as the person would run it (jade-ermine leftover, PR #1645).

## Phases

- [x] Phase 1 — one test in `crates/greenlift/tests/programme_stranded.rs`. `widget`'s PR 7
   gets the body `merge-after: other#7`; the `gh` stub fails `pr view` with
   `not found here`. Run `stranded --quiet --dry-run` and assert it exits 1.
   Take the `next:` line directly under the cause line `merge-after
   acme/other#7: gh pr view: exit 1: not found here` (the branch's own failure
   prints a second `next: gh pr view <url>`, not this one) and assert it is
   `next: gh pr view 7 --repo acme/other --json state`. Run it with `sh -c` in
   the stubbed environment; assert exit 1, the stub's stderr, and that
   `calls.log` holds that `gh pr view` call once before the `sh -c` and twice
   after. Test only, no product code.

## Verification
- `--repo` removed for a moment from the format in `looked_up` -> the new test
  fails; restored -> `cargo test -p greenlift --test programme_stranded` passes.
- clippy and fmt clean.

## Non-goals
No change to the pass or to the `next:` text.

## Code review
- relais: backend, lang:rust (unix, tui, architect left out: one test, no output or module change)

## Verification results
- `cargo test -p greenlift --test programme_stranded`: 11 passed.
- `--repo` removed from `looked_up`: the new test failed at the `next:`
  assertion; restored.
- The real `gh`: `gh pr view 1645 --repo greenharness/greenlift --json state`
  -> exit 0, `{"state":"MERGED"}`: the printed shape is a valid command.
- `cargo fmt --check` and `cargo clippy -p greenlift --tests -- -D warnings`: clean.

## Outcome
One test, no product code. The ticket is closed in its own file.

## Implementation review
- implementation-review (opus): approve, no findings; 86k, 26 s.
- backend (sonnet): approve, no findings; 64k, 21 s.
- lang:rust (sonnet): approve, no findings; 44k, 19 s.
- An earlier pass without brief headers flagged the clippy command text; fixed.
  Two weak-name candidates (`data`, `l`) renamed before the round.

## Full reviews (reference)
- backend (sonnet): round 1 approve-with-changes, 2 findings (high: calls.log
  checked before the replay; low: no mutation check), 40k, 41 s; round 2
  approve, 46k, 14 s.
- lang:rust (sonnet): round 1 approve-with-changes, 2 findings (high: two
  `next: gh pr view` lines; medium: calls.log snapshot), 56k, 44 s; round 2
  approve, 57k, 7 s.
- tui (sonnet): round 1 approve-with-changes, 1 finding (high: two `next:`
  lines), 44k, 40 s; round 2 approve, 48k, 12 s.
- unix (sonnet): round 1 approve-with-changes, 3 findings (high: two `next:`
  lines; medium: calls.log count; low: assert the pass exits 1), 52k, 64 s;
  round 2 approve, 53k, 7 s.
- codex: approve, no new finding.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=d1590ef495a1 -->
