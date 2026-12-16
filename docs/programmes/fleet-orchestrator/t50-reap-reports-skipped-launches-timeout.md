+++
type = "task"
mode = "afk"
status = "open"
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
