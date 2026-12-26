+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Real Ctrl-C to programme drive on a busy claim lock exits 130

## Question

Send a real Ctrl-C (SIGINT from a terminal) to `relais programme drive` while it waits on a busy claim lock, and check that it exits 130 after about 2 s. Filed from the fold of genial-kite (#1407), which did not test it with a real signal.

## Look at

- `crates/greenlift-programme/src/programme/claim/` (`Store::lock` wait)
- f133, which left the same gap for fetch.

## Answer looks like

- A run that sends SIGINT to the waiting drive and shows exit 130 within about 3 s, as a test or a recorded run.
