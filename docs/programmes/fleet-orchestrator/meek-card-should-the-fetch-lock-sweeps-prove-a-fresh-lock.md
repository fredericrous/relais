+++
type = "grilling"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# should the fetch lock sweeps prove a fresh lock is the stopped fetch's own

## Question

The fetch lock sweeps (the board fetch's, and the `reap`, lossless reap and `stranded` fetches that russet-cart routed through `Runner::fetch`) remove a `*.lock` modified since 2 s before the fetch started, going by its age and not by proof that the stopped fetch wrote it. Codex's finding 1 on russet-cart's plan asked whether a fresh lock is the stopped fetch's own. It was kept as the board fetch's existing rule (`decided-by: agent (ADR-0080)`). Should the sweeps prove ownership before they remove a lock?

## Look at
- greenlift `crates/greenlift-programme/src/programme/reap/fetch_locks.rs` and `reap/fetch.rs`.
- The plan named in russet-cart's Resolution, and Codex's finding 1 in its review.

## Answer looks like
A recorded choice between keeping the age rule and adding an ownership proof, with the cost of each, and the follow-up tickets it implies.
