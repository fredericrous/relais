## Full reviews (reference)

- backend: round 1 approve-with-changes (6, applied), round 2 approve, delta
  after Codex approve-with-changes (1 low, carried: the known limit also covers
  a write and a release that both fail).
- lang:rust: round 1 approve-with-changes (6, applied), round 2 approve.
- tui: round 1 approve-with-changes (3, applied), round 2 (1, carried: the
  docs row states the Done-fold rearm limit).
- unix: round 1 approve-with-changes (4, applied), round 2 (1, carried: run
  `rearm --held` in the marker-only test; state the limit if it refuses).
- codex: rework. #2 (a task-scoped hold is never published) applied. #1 (a
  kill between grant and write reopens takeover; asks for a new atomic primary
  operation) not taken, decided-by: agent (ADR-0080): the window is the one
  `lease_to_change` already has, and the operation would change the shared
  state's contract and its server. Stated as a known limit.
