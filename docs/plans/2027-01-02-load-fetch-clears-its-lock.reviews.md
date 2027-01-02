---
status: done
---
## Full reviews (reference)

- backend: approve-with-changes (6 findings, all applied; announcement line left out), 47k, 184 s.
  Round 2: approve-with-changes (1 high, applied); delta approve; delta on the Codex fix
  approve-with-changes (1 low: fix the flag's place, `fetch --no-auto-maintenance --prune -q origin`).
- lang:rust: approve-with-changes (5, applied), 53k, 178 s. Round 2: approve-with-changes (2).
- tui: approve-with-changes (3; 2 applied, announcement rejected), 34k, 42 s. Round 2: 1 low:
  print the reap's "cannot lock ref" hint once per repository after a clear failure.
- unix: approve-with-changes (3, applied), 34k, 25 s. Round 2: approve-with-changes (1).
- codex: approve-with-changes. 1 high (a descendant could own the swept locks: applied);
  1 medium, carried: the `try_wait` error branch returns without a sweep.
