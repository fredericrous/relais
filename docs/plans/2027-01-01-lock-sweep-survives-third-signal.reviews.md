# Full reviews: The board fetch's lock sweep survives a third signal

## Round 1 (body 3c65c8c063be)

- backend (sonnet): approve-with-changes, 45k tok, 83 s.
  1 [medium] feature file contradicts itself (no-git-read trigger and rule) — accepted.
  2 [medium] sweep line hidden by `--quiet` while "repeat quits once git ends" is on screen — accepted.
  3 [low] "bounded" is false for a blocked filesystem call — accepted, trade-off stated.
  4 [low] test (b) mode restore through a `Drop` guard — accepted.
- lang:rust (sonnet): approve-with-changes, 57k tok, 42 s.
  1 [medium] feature-map entry for the new `interrupt::reading()` site — accepted.
  2 [medium] amend the contradicting feature text — accepted (merged with backend#1, unix#2).
  3 [low] `Drop` guard for the directory mode — accepted.
- tui (sonnet): approve-with-changes, 33k tok, 38 s.
  1 [medium] say a repeat waits, unquiet when a signal is pending — rejected, superseded by backend#2.
  2 [medium] a next step after "a ref lock stays" — accepted.
- unix (sonnet): approve-with-changes, 44k tok, 51 s.
  1 [medium] drop the guard before writing the count and warnings — accepted.
  2 [low] amend feature text and the `reading()` doc — accepted.

## Round 2 (body a1ceb3e451ad)

All four resolved their round-1 findings. New, all low, carried into
implementation: the hint named locks that may not have been shown (rust,
tui, unix, backend); test (b) should assert the sweep line and the hint
(backend).

## Codex (final, high effort)

approve-with-changes.
1 [high] the opening line written synchronously under the guard can block on a
full stderr with repeats deferred — applied: written from a helper thread,
joined after the guard drops.
2 [medium] search deadline not checked before each directory visit — carried
into implementation.

## Backend re-run on the Codex edit (body 944d49b53906)

approve-with-changes; resolved, no blocker. Low, carried and done in code:
spawn with `thread::Builder` and skip the line on failure; hint wording; test
(b) assertions.
