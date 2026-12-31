# Reviews: A feature file for interrupt handling

## Full reviews (reference)

Round 1:
- backend: approve-with-changes (50k, 39 s): launch holds the guard; code rows; red-first text. Applied.
- lang:rust: approve-with-changes (66k, 42 s): red-first text; code rows; non-read children. Applied.
- tui: approve-with-changes (48k, 40 s): launch exception; panic path; exit codes. Applied.
- unix: approve-with-changes (54k, 36 s): launch guard; exit codes; `terminal` path; full paths. Applied.

Round 2:
- backend: approve-with-changes (30k, 30 s): rename check must cover comments; add `procs.rs:READS` and `launch/signals.rs:interrupt::reading` rows; picture says "launch lives on". Carried.
- lang:rust: approve-with-changes (20k, 23 s): rows are definition text (`fn terminate_and_wait(`, `const CANCEL_GRACE`, ...), so a comment does not hold them. Carried.
- tui: approve (24k, 16 s).
- unix: approve (19k, 11 s).

Codex: approve-with-changes, one medium: also run `greencrag check` and `greencrag for` when available. Carried into implementation.
