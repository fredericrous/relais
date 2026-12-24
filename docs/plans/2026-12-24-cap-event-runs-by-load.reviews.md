# Full reviews: cap event runs by load

## Round 1

- backend (sonnet): approve-with-changes. High: map order can starve late maps
  (rejected: demand is about half the capacity); reservations must cross maps
  (accepted); hung runs hold the cap (accepted). Medium: dry-run count, summary
  words, Goal against a non-goal, verification rows (accepted). 74k, 65 s.
- lang:rust (sonnet): approve-with-changes. High: a number of places, not a
  verdict; dry-run count. Medium: lock files read as stores; the empty-pool rule
  belongs in `load_gate_at` (all accepted). 58k, 81 s.
- tui (sonnet): approve-with-changes. Medium: dry-run count; retry and singular
  in the held-back line; one warning a drive (accepted). 40k, 27 s.
- unix (sonnet): approve-with-changes. High: dry-run count; reservations across
  maps. Medium: lock files, one warning (accepted). 51k, 38 s.

## Round 2

- backend: approve-with-changes. High: a map with nothing to start finished
  inside its prepare, before later maps reserved (accepted, applied); on the
  final body, no blocker. 54k, 63 s and 39k, 40 s.
- lang:rust: approve-with-changes. 59k, 99 s.
- tui: approve-with-changes. 31k, 34 s.
- unix: approve. 33k, 18 s.
- codex: not run, `ERROR: You've hit your usage limit` (until 2026-12-26).

## Carried into implementation

1. The load gate is read again before each start, not once a drive, and a gate
   shut after a reservation gives the place back (backend, lang:rust).
2. The held-back text is in the map's summary in every case, the `pass:` line
   and the `N ready` reason included (tui, backend).
3. The words are `5 of 5 event run places taken`: a place can be reserved and
   not yet running (tui, backend).
4. Each `Pass` keeps its own reserved count (lang:rust).
