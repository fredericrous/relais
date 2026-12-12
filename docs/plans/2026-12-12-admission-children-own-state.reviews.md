# Full reviews (reference)

- backend r1 approve-with-changes (4 findings, accepted); r2 approve-with-changes: carried — drop the duplicate `--list` entry; `DiskMeter` derives `Debug` only if the probe type does; say "four groups of fields".
- lang:rust r1 approve-with-changes (5 findings, accepted); r2 resolved all; carried — the `rg` check false-positives on `groups.rs` `group.finished`, `lifecycle.rs` `hold.finished`, `native.rs` `stopped()` (unrelated items).
- tui: approve (r1, r2). unix: approve (r1, r2).
