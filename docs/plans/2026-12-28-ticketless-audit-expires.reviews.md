# Full reviews: Ticketless audit expires

Seats on sonnet, 2026-12-28. Round 1 on `7e7b7665aa5a`, round 2 on `a6c0c9321939`.

| Seat | Round 1 | Round 2 | Tokens, time |
|---|---|---|---|
| backend | approve-with-changes, 6 findings | approve-with-changes, 1 | 50k 80 s; 30k 28 s |
| lang:rust | approve-with-changes, 6 | approve-with-changes, 2 | 48k 43 s; 42k 47 s |
| tui | approve-with-changes, 4 | approve, 1 | 20k 22 s; 16k 12 s |
| unix | approve-with-changes, 5 | approve-with-changes, 2 | 39k 29 s; 33k 25 s |
| backend, `8cf9688d9cf5` | | approve | 32k 8 s |
| codex | approve-with-changes, 3 | | |
| backend, final body `bbfc79251f75` | | approve | 29k 25 s |

- Applied from round 1: the slice shrinks after a timeout; a short read ends the
  pass; the look counts as busy time and stops at a drain; the range form of the
  newest probe; both failure lines; what the README says; labelled estimates.
- Kept: the worker's idle wait stays the 5 s ping (backend 2, lang:rust 1, unix 2);
  the text now states that delay.
- Applied from round 2: a halved slice that is full does not end the pass
  (backend, lang:rust and unix found it).
- Carried into implementation: the `Store` method answers `Ok` or `Err`, so the
  worker knows when to ping; a unit test of the failure line with no SQLSTATE; the
  5 s run from when the look is due.
- Codex, high 2: exempt `renew_tickets` and `release_tickets`. Rejected: they name
  a holder and no ticket, and would grow without bound; the plan says so.
- Codex, high 3: make `prune.rs` keep the newest of each kind too. Rejected: no code
  reads lease audit; the plan says the two rules differ.
- Codex, medium 1: walk to a ceiling id instead of stopping at a recent row.
  Rejected: both containers read one node's clock, and a skipped row goes later.
