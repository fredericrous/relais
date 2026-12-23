# Full reviews: relais slots says why


- backend (sonnet): round 1 approve-with-changes, 5 findings (4 high: held count from records, incomplete-read variant, ps off-thread, backdated test holder; 1 medium) all applied; 61k, 87 s. Round 2: all resolved; carried: one held number for title/bar/reason (medium), Picture order (low), drain stdout (low); 72k, 19 s. Codex re-run: both edits sound; carried: lease id read from records (Holder has none), plus the three above; 78k, 30 s.
- lang:rust (sonnet): round 1 approve-with-changes, 6 findings (2 high: ` - waited` under --ascii, pure admission function tested; 3 medium; 1 low) applied; 77k, 121 s. Round 2: all resolved; carried: drain stdout, Picture order (low); 87k, 17 s.
- tui (sonnet): round 1 approve-with-changes, 6 findings (1 blocking: outside row dropped by `+N more`; 2 high; 3 medium) applied; 42k, 65 s. Round 2: all resolved; carried: Picture order (medium); 50k, 18 s.
- unix (sonnet): round 1 approve-with-changes, 5 findings (1 high: ps deadline; 2 medium; 2 low) applied; 45k, 68 s. Round 2: all resolved; carried: stdin/stderr null and drain stdout (low); 53k, 10 s.
- codex: approve-with-changes, 4 findings. Applied (high): occupancy from the lock-confirmed Status, not a live-pid record scan (relais-only rule instead of the proposed crate API); no "next opens in Ns" promise. Carried (medium): an explicit bounded one-shot scan on the `--once` path with a timeout test; the Context's load attribution is an inference from process ancestry, not a measurement.

