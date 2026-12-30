# Reviews of the plan "A signal ends a live pass's origin reads"

## Full reviews (reference)
Round 1 (sonnet, all approve-with-changes):
- backend (70k, 105 s): #1 high `still_free` turns a cut read into Unsafe,
  accepted; #2 high the rerun step's `gh run list`, accepted; #3 low
  `LockFree` forwards `read`, accepted; #4 low remove the `get-url` test,
  rejected (the ticket asks for it).
- lang:rust (81k, 91 s): #1 and #2 as backend's; #3 low the unit tests'
  failure rule, accepted.
- tui (69k, 64 s): #1 medium the cut ship ask names its ticket, #2 low the
  push line says what comes next, accepted.
- unix (62k, 73 s): #1 medium SIGTERM before SIGKILL, #2 as backend's, #3 low
  Forgejo's `curl`, #4 low standalone `programme reap`, accepted.
Round 2: tui, unix approve; backend approve-with-changes (only a GET goes
through `read`, the Forgejo POST does not) and lang:rust (the `procs.rs` lock
case must fail with SIGKILL alone, the ignored-SIGTERM case without the
escalation): both carried into implementation.
codex (gpt-6-astra): approve-with-changes; #1 high keep the throwaway worktree
of a cut step, rejected (Decision log); #2 high stop the drive after a cut
reap, accepted. Backend on that body (37k, 38 s): approve-with-changes, both
carried: the lossless case asserts the interrupted skip with the disk under
its floor; the picture could show that a cut reap ends the pass.
