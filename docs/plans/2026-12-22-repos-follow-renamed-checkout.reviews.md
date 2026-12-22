---
status: approved
---
# Full reviews: repos follow a renamed checkout

## Round 1
- backend (approve-with-changes, 68k, 214 s): test filter skips programme_claims; per-ticket rescans and f359 merge; unix/tui reasons; duplicates; picture.
- lang:rust (approve-with-changes, 54k, 113 s): test filter; duplicates; rescans.
- tui (approve-with-changes, 34k, 53 s): duplicates; pause unreadable text; output note; frontier test.
- unix (approve-with-changes, 40k, 89 s): test filter; docs/SPEC.md; duplicates.
All accepted.

## Round 2
- backend (approve-with-changes, 42k, 301 s): all resolved.
- lang:rust (approve-with-changes, 32k, 28 s): all resolved.
- Codex (approve-with-changes): an unresolved pause name could read an ancestor repository through git; applied.
- backend re-run (approve-with-changes, 33k, 26 s): sound, nothing blocks.

## Carried into implementation
- Tests for the duplicate drop and for both new pause texts.
- `pause.rs` is a second `checkout_named` call site.
- The Picture's "name kept" line does not show that pause holds instead.
