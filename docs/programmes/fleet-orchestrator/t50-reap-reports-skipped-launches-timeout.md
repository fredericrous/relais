+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Reap reports a map skipped by a timed-out launches probe as kept

## Question

Filed from [t44](t44-first-real-reap-run-frees.md)'s Resolution. `reap --all` skips a whole map when its `relais programme launches <slug>` probe times out, and says so only in one stderr line. The report then shows `0 kept` and the closed worktrees of that map (homelab an-t258) appear in neither list. How does the report list each worktree of a skipped map as kept, with the gate `launches timed out`, so a dry run and a real run differ visibly rather than silently?

## Look at

- `crates/relais/src/programme/reap.rs`: the per-map probe and its failure path.
- `relais programme reap agents-many-nodes --dry-run` on 2026-12-16 printed `launches agents-many-nodes timed out` and `0 kept`.

## Answer looks like

A merged change with a test, and a Resolution stating what the report or log now shows.

## Resolution

Decided by [PR #1241](https://github.com/fredericrous/relais/pull/1241) (merged as `58027369`), plan `docs/plans/2026-12-20-reap-reports-skipped-launches-timeout.md`.

- A map whose `launches` probe times out or fails is no longer skipped silently. Each of its closed tickets' worktrees is listed as `kept <branch>: launches timed out` (or `launches probe failed` for another failure) on stdout, in the usual kept-line format.
- The stderr line for that map says why (`launches <slug> timed out: <stderr>`). A failed worktree listing says the list is incomplete. The exit status stays a failure, and nothing is removed for a map whose probe failed.
- Tested: the probe endings (`read_launches`), the skipped-map entries and lines with a fake git runner (`skipped_map`), and `kept_unprobed` on a real fixture. Not tested: the `reap_with` loop, dry-run versus real-run equality, and a live timed-out run.
- Filed follow-ups, not in this ticket: the `owned_by` selection is copied in `give_back.rs` and `lossless.rs`; a fake-probe end-to-end test of the reap report and `reap.log`.

gist: a timed-out or failed launches probe keeps the map's closed worktrees with its gate, instead of skipping them.
