+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# cli-probe reuse debug binary

## Question

greenspotter cli-probe rebuilds relais cold in every worktree (212 s at load 15-28, own target/): reuse the debug binary the pre-push cargo test already built for the same tree, or a shared target/sccache; measure probe hold time in waits.jsonl before and after

## Look at

The code paths the text above names.

## Answer looks like

A merged change that resolves what the text above describes, with a test or a measurement showing it.

## Resolution
