# Full reviews: a relais release stops re-running the suite

- **backend, round 1** (sonnet, 61k, 230 s): approve-with-changes; 6 findings, 5 applied, the next-tag row rejected (no release is cut here).
- **platform, round 1** (sonnet, 44k, 93 s): approve-with-changes; 4 findings, all applied.
- **backend, round 2** (sonnet, 44k, 79 s): approve-with-changes; 2 low, carried into implementation: name the README sentence; limit Phase 3's wording to the map.
- **codex** (gpt-6-astra): approve-with-changes; 1 medium, the audit named a nonexistent test and cleared too much. Applied because the statement was false.
- **backend, delta** (sonnet, 22k, 21 s): approve.
