# Full reviews (reference): tick claims on the primary

Reviewed body `415749971b87`. Every seat ran on sonnet.

- **backend**: r1 approve-with-changes (60k, 67 s): blocking, a session that ended unfolded frees
  its ticket for the peer; high, a stopped peer still attracts tickets; no deadline; missing
  checks. r2 approve-with-changes (58k, 63 s): high, a claimed pre-switch session wrote no
  record. Final body: approve (24k + 24k).
- **lang:rust**: r1 approve-with-changes (72k, 92 s): high, no lease token crosses processes;
  high, the two-pass test needs an injected state and the real cores; deadline. r2
  approve-with-changes (57k, 61 s), three carried.
- **tui**: r1 approve-with-changes (31k, 27 s): `--steal` offered in vain, silent drops, no next
  command, dry run. r2 approve-with-changes (26k, 30 s), three carried.
- **unix**: r1 approve-with-changes (55k, 35 s): other callers of `release_claim`, exit status,
  streams, dry run. r2 approve-with-changes (40k, 34 s), one carried.
- **codex**: rework: a claim refused itself by rule 5's wording, and the hand-over could
  overwrite a peer's finished row. Both fixed in the body.

Carried into implementation:

1. A failed row write refuses the launch and releases the lease (backend).
2. A spawn that fails clears the row's session before the release (backend, lang:rust).
3. The pass takes the node name and the host kind, so one test runs both hosts (lang:rust).
4. Every release runs under `node::within` (lang:rust).
5. `<id> is on <node>` and the outage line get a `next:` (tui).
6. `lease lost` is said once per ticket and holder by the tick (tui).
7. `remote add origin` when the repository has none (unix).
8. The pre-switch check advances the fake past the hold (backend).
9. A later pass writes a record a failed write left missing (backend).
