# Full reviews: Doctor names a dangling binary as found

## Round 1
- backend (sonnet, 29k, 33 s): approve-with-changes. 1 medium name the tests and literals; 2 medium pilot diff of the two details; 3 low non-goal for the run report's optional gap; 4 low picture draws `not_runnable_on_path`. All accepted.
- lang:rust (sonnet, 29k, 37 s): approve-with-changes. 1 medium three-state `Resolution` enum (rejected: keeps the `available` injection and its tests; the second walk runs only on the not-available branch); 2 medium assert against literals; 3 medium absolute declared-bin test; 4 low pilot is the only call-site check; 5 low `context` `confirmed_absent` non-goal; 6 low `#[cfg(unix)]`. 2-6 accepted.
- tui (sonnet, 20k, 19 s): approve-with-changes. 1 medium optional line needs a next step; 2 low backtick path and bin; 3 low pilot diffs details and covers optional. All accepted.
- unix (sonnet, 21k, 24 s): approve-with-changes. 1 high pilot PATH must exclude a real greentopo; 2 medium non-executable regular file is a non-goal; 3 low `#[cfg(unix)]`. All accepted.

## Round 2
- backend (37k, 16 s): approve; 1-4 resolved. New low: assert the optional line as a literal — carried into implementation.
- lang:rust (35k, 18 s): approve; 1 accepted as decision, 2-6 resolved. New low: implementation must backtick `not_runnable_detail` — carried into implementation.
- tui (24k, 9 s): approve; 1-3 resolved.
- unix (24k, 7 s): approve; 1-3 resolved.

## Codex
- ⚠ codex: usage limit (exit 0, no review written); not relaunched, the limit lifts at 16:05.
