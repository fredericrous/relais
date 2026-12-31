---
status: done
branch: prog/fleet-orchestrator/blue-atlas-reap-error-and-skipped-map-lines-head-every-line
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/blue-atlas-reap-error-and-skipped-map-lines-head-every-line
plan-id: p-01MB68S3H008YJ6ETVWQEMN8YW
---
# Reap error lines keep their head

## Review panel

👉 **Decide:** none — approve if repeating the head on each later line is all the change does.
📍 relais · 1 phase · 1 release · 513 words · next: implement Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Changed by review:** footprint print added; exact line functions tested; Goal narrowed.
**Verdicts:** 4 approve; 1 codex carried; words 427 → 513 (×1.20).


## Picture

```
 error or cause, several lines
              |
   headed_lines(head)   head: reap <slug> | <repo> | reap --all failed
              |
 greenlift: reap p: git failed in /r: fatal: first
 greenlift: reap p: second        <- was bare
```

The later lines of an error now carry the same head as the first.

## Goal
In the reap's own error and cause prints (listed under Behaviour), every stderr line carries the same head as the first, also when the message spans lines.

## Non-goals
- A head that itself holds a newline (a slug or a repository path): ticket `inland-nest`.
- Panics on a closed stderr elsewhere: `sour-snail`.
- The feature file's wording of the every-line rule: `snug-cymbal`.
- The `reap.log` record of a failed `reap --all`, which is a file, not stderr.
- Load and listing notes (`say_notes`), headed `greenlift: ` only, and a command name on the repository head.
- The one-line prints of the reap (fixed text, a path under `too many open files`, the `interrupted` detail).

## Code review
- relais: backend, lang:rust, unix (tui left out: no layout or wording change, only a repeated prefix)

## Behaviour
In `crates/greenlift/src/cli/programme/reap.rs`, each of these prints goes through `headed_lines` (`check.rs`): every later line starts with the whole head of the first, blank lines are dropped, a one-line message prints byte for byte as before.

| print | head of every line |
|---|---|
| a map that does not load | `greenlift: reap <slug>: ` |
| `skipped_map`: the probe line and the listing cause | `greenlift: reap <slug>: ` |
| `record_measures`: a footprint that cannot be recorded | `greenlift: reap <slug>: ` |
| a repository whose maps cannot be listed | `greenlift: <repo>: ` |
| the tick's `reap --all failed` stderr line | `greenlift: reap --all failed: ` |

The last three are the same defect in the same file; the ticket names only the first two. Exit statuses, stdout and `reap.log` do not change.

## Phases
- [x] Phase 1 — `skipped_map` returns `note_lines(slug, …)`; the four `{error}` prints (load, footprint, repository list, `reap --all failed`) use `note_lines` or small line functions over `headed_lines`; tests: `crates/greenlift/src/cli/programme/reap.rs`, `crates/greenlift/tests/it/programme_cli.rs`, release note `changes/reap-error-lines-keep-their-head.md`

## Decision log
- 2026-12-31 — three sibling prints (list error, footprint, `reap --all failed`) are included, because they are the same defect in the same file and cost one call each.

- 2026-12-31 — relais run `run-663ef173480a6-cefd` ended `cancelled` (worker wall time, `timed_out_verify_queued`); its candidate is committed here. Attempt 1 failed `plugin-test` on `closing_the_terminal_ends_the_viewer_within_a_second` (`programme_graph_tty.rs:320`), a test this patch does not touch. Because that run did not end accepted, the ticket is held: no pull request and no merge.

- 2026-12-31 — relaunched: the hold on the cancelled run is lifted, the branch rebased onto main (which now escapes control characters in a note head, `inland-nest`), and the checks re-run on the new base: `cargo test -p greenlift --bins programme::` 562 passed, `--test it programme_cli` 68 passed, clippy `-D warnings` and fmt clean.
- 2026-12-31 — `snug-cymbal` closed without covering these prints, so the Non-goal on the feature file's wording is dropped and the rule in `features/work-programme-tickets.md` now names them.

## Verification
- Phase 1: unit, `skipped_map` with a two-line probe stderr and a two-line listing cause → every returned line starts `greenlift: reap p: ` → observed: `cargo test -p greenlift --bins programme::reap`, 24 passed
- Phase 1: the built binary, `programme reap p --dir` on a path holding a newline → the map does not load, exit 1, at least two stderr lines, every one starting `greenlift: reap p: ` (the test fails before the change) → observed: passes (exit 1, both lines headed); with the load-error print put back to one `say`, it fails on the bare second line `such is not a programme directory: …`
- Phase 1: unit, the line functions of the repository-list, footprint and `reap --all failed` prints, each called by its print site, given a two-line error → every line starts with its whole head → observed: in the same 24 passing tests

## Full reviews (reference)

- backend round 1 approve-with-changes (4 findings, 41k, 119 s); round 2 approve (36k, 41 s).
- lang:rust round 1 approve-with-changes (3, 50k, 53 s); round 2 approve (38k, 46 s).
- tui round 1 approve-with-changes (3, 31k, 40 s); round 2 approve (22k, 14 s).
- unix round 1 approve-with-changes (4, 47k, 51 s); round 2 approve (20k, 15 s).
- codex: approve-with-changes, 1 medium, carried into implementation: unit tests assert the exact expected vectors (order, every payload segment, no embedded newline or CR, a one-line message unchanged), since a starts-with check passes on the unfixed `skipped_map`.

## Implementation review

- implementation-review: approve-with-changes, verification rows filled; feature delta deliberate: `snug-cymbal` carries the wording. 94k, 53 s.
- backend: approve, no findings. 57k, 41 s.
- lang:rust: approve, no findings. 50k, 19 s.
- unix: approve, no findings. 49k, 14 s.
- Relaunch, on the rebased tree: implementation-review approve-with-changes, both fixed (feature rule extended; plan closed). 107k, 118 s. Delta: approve. 41k, 15 s.
- Relaunch: backend, lang:rust, unix approve, no findings. 60k, 24 s; 51k, 14 s; 53k, 28 s.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=c31c265d3009 -->
