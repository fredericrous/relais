# Full reviews: Driver clears while tickets run

Panel run by the t11 ticket agent on 2026-12-02, all seats on sonnet. The
ledger (`greenbelay plan-review record`) and `plan-apply` could not find the
reviews: they ran as agents of a driver's subagent, whose transcripts sit one
level deeper than either tool reads. Edits were applied by hand.

## Round 1 (body a9f5d09a67ee, 1331 words)

- **architect**, approve-with-changes (20k, 29 s). 1 high: no record when
  the launcher dies between spawn and write → accepted (two-stage record,
  `unrecorded`). 2 high: `--prune` before the fold → accepted. 3 medium:
  adopt only when the recorded driver is dead → rejected (one driver per
  programme by practice, ADR-0092; a waiter claims nothing; a driver id has
  no pid). 4 medium: no pid (pod) → accepted. 5 medium: one end-of-session
  function for `launch` and `wait` → accepted. 6 low: "no merged PR" in
  the held rule → accepted.
- **backend**, approve-with-changes (22k, 32 s). 1 high: no `started`
  token and a reused pid → accepted (24 h bound). 2 high: record before the
  wait → accepted. 3 medium: prune before fold → accepted. 4 medium: phrase
  test for the skill → accepted. 5 low: exit 3 clash → accepted (10).
- **lang:rust**, approve-with-changes (23k, 39 s). 1 high: token fallback →
  accepted. 2 high: record before the handover → accepted. 3 medium: where
  "open" is read, 7-day test → accepted. 4 medium: a `Running` with no
  child → accepted. 5 medium: missing tests → accepted. 6 low: lands after
  t06 → accepted.
- **po**, approve-with-changes (18k, 24 s). 1 high: Outcome rollback number
  → rejected (t13 owns the live measure and already asks for the relay log).
  2 high: by-hand checklist → rejected (the fake-launcher test and the
  phrase test cover it). 3 medium: prune losing a report → accepted. 4
  medium: no pid → accepted.
- **tui**, approve-with-changes (18k, 23 s). 1 high: prune → accepted.
  2 medium: exit 3 clash and its stderr → accepted. 3 medium: warning text
  → accepted. 4 medium: `still running` names the ticket → accepted. 5 low:
  empty listing message → accepted. 6 low: `wait --json` shape → accepted.
- **unix**, approve-with-changes (19k, 28 s). 1 high: atomic record → accepted.
  2 high: exit table → accepted (10; signals left to the default). 3
  medium: tabs in the detail → accepted. 4 medium: no token → accepted with
  a 24 h bound instead of `ended`. 5 low: list, then prune → accepted.

## Round 2 (body 8f2546abffa2, 1651 words, ×1.24)

Every round-1 finding answered resolved, or its rejection accepted. New
findings, all medium or low, carried into implementation:

- architect (26k, 16 s): N1 medium, `unrecorded` must leave out the calling
  driver's own claims; N2 low, state the one-driver assumption; N3 low,
  test the 24 h case.
- backend (31k, 19 s): medium, test the 24 h case; low, the held line
  names t20; low, the picture's caption names `unrecorded`.
- lang:rust (30k, 12 s): medium, a pre-spawn record whose launcher died is
  `ended` (record the launcher's pid, 2 min grace), not `running` forever;
  low, the 24 h cap ends a long healthy session without a token.
- po (23k, 12 s): low, Outcome points at t13; medium, the held line names
  t20 as what frees an `unrecorded` claim; low, why 10 and not 3.
- tui (24k, 13 s): low, `--no-fetch` in the usage line, a fetch note on a
  terminal.
- unix (24k, 11 s): low, the exit table in `--help` and the skill; low,
  `launches` exits 1 and 2 stated.
