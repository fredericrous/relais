+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t13-pause-key-and-resolver"]
repos = ["relais"]
+++
# The watcher does not resume the driver of a paused programme

## Question

`relais programme watch --resume` reads only claim-store keys and never the
map. Before it resumes a dead driver, it resolves that programme's pause; a
held or unreadable pause gives `skipped <session>: paused` and no resume.
How does a claim key find its map's checkout?

## Look at

- `crates/relais/src/cli/programme/watch.rs` `resume_driver`, the claim
  store layout, t03's Resolution (reader 8).

## Answer looks like

A merged change and a live proof in a scratch state dir: a killed driver of
a paused programme is not resumed, and is once the pause lifts.
