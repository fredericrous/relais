# Reviews: lease lost next line

- **backend, round 1** (sonnet, 50k tokens, 97 s): approve-with-changes.
  1. medium: the once-only marker holds the holder's id alone, so a notice said
  before the rows named the node is never corrected. Accepted.
- **lang:rust, round 1** (sonnet, 51k, 56 s): approve-with-changes. 1. medium:
  carry the node on `Renewal::Lost`, or test the stale row. The ticket keeps
  `Renewal` unchanged, so the test was taken.
- **tui, round 1** (sonnet, 37k, 41 s) and **unix, round 1** (sonnet, 51k,
  46 s): approve-with-changes, the same finding as backend. Accepted.
- **Round 2**: lang:rust, tui and unix approve; backend approve-with-changes.
  2. low: in the stale-row test the newer session writes its own record.
  Carried into implementation.
- **Codex** (final review, gpt-6-astra, 41k): approve-with-changes. 1. medium:
  compare the holder's kind as well as its id, and test a task with the same
  id. Carried into implementation.
