# Full reviews: Log a failed resume in the watcher

## Round 1

- backend (sonnet, 34k, 43 s): approve-with-changes. 1 high prune skips `roots/resumes`; 2 high read-then-rename not exactly once; 3 medium uuid stems and non-number content; 4 medium scope and placement before `append_log`; 5 medium suite row not observable, no root row; 6 low first-tick backlog. All accepted.
- lang:rust (sonnet, 40k, 42 s): approve-with-changes. 1 high prune roots; 2 high rename ordering; 3 high piped check not hermetic; 4 medium root line lacks cwd; 5 low stem split and parse. All accepted.
- tui (sonnet, 20k, 22 s): approve-with-changes. 1 high name `.err`, cwd-aware command; 2 medium signal wording; 3 low log a non-number once: rejected (renamed with no line, backend #3).
- unix (sonnet, 30k, 28 s): approve-with-changes. 1 high concurrent ticks; 2 medium prune roots; 3 medium hermetic piped check; 4 low signal wording. All accepted.

## Round 2

- backend (sonnet, 39k, 11 s): approve. All resolved. New low: a non-digit stem is left for `prune`; Decision log and Picture still say the sweep is the existing one. Carried into implementation.
- lang:rust (sonnet, 45k, 13 s): approve-with-changes. All resolved. New medium: `record::read_exit` cannot tell empty from non-number, read with `read_to_string`; low: a `take` seam for the race test. Carried into implementation.
- tui (sonnet, 24k, 11 s): approve-with-changes. Resolved. Low: print the full `.err` path; low: keep the suite row. Carried into implementation.
- unix (sonnet, 37k, 15 s): approve-with-changes. All resolved. Low: keep the suite row. Carried into implementation.

## Codex (final)

- codex (gpt, high effort): approve-with-changes. 1 high: the rename acknowledges a failure before its log line exists, so an append error loses it; proposed pending files and a collection lock. Rejected: every watcher action already logs best-effort (an append error is printed on stderr, which launchd keeps in `launchd.err`), and the stderr line is printed before the append. 2 medium: a status above 128 does not prove a signal (`exit 143` is the same). Carried into implementation: the line keeps `exited <code>` and adds `(likely signal <n>)`.
