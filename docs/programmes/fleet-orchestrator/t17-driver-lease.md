+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t09-one-driver-per-programme"]
repos = ["relais"]
+++
# A second live driver is refused by a per-programme driver lease

## Question

Build t09's lease: `relais programme drive <slug> --dir <dir>` takes
`driver.lease` under the programme lock, refused with exit 3 while its
holder is alive, silent or unknown; refreshes at each refill; the watcher
and SessionEnd free it as they free a dead claim; the programme skill runs
it at drive step 0 before `launches`.

## Look at

- t09's Resolution; `crates/relais/src/programme/claim/store.rs`
  (`end_session`, `has_work_claim_in`, `remove_work`, `refresh_work`),
  `programme/watch.rs` `sessions()` and `judge`, `cli/programme/watch.rs`.

## Answer looks like

A merged change, tests for acquire, refuse, refresh and free, and a live
proof: a second driver on a scratch programme exits 3 while the first runs,
and takes the lease once the first is killed and the watcher ticks.
