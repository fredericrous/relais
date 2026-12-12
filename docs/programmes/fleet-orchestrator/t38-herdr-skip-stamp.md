+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A hung herdr costs a tick one wait, not one per launch

## Question

t35 cuts each herdr call at 3 s and each launch's calls at 6 s together. When herdr hangs, every launch of a tick still waits 6 s. Add a skip stamp: after a herdr failure in a tick, the tick's later launches skip herdr and go ahead at once.

## Look at

- [t35](t35-herdr-viewer-panes.md)'s Resolution and `crates/relais/src/programme/herdr.rs`.

## Answer looks like

A merged change and a test: with a hung fake herdr, a tick that launches several tickets waits once, not once per launch.

## Resolution

gist: a herdr failure writes `<state>/watch/herdr-skip`; launches within the next 55 s skip herdr with no call, so a hung herdr costs a tick one 3 s wait.

- `programme/herdr.rs`: `skip_stamped` and `stamp_skip`. `launch.rs` `open_viewer_with` returns before any call when the stamp is fresh and writes it when an installed herdr fails (not when herdr is absent).
- Test `a_hung_herdr_costs_a_tick_one_wait_not_one_per_launch`: a fake herdr that hangs, three launches, one call, about 3 s in all.
- Not covered: a skipped launch leaves no pane, and logs nothing beyond the first failure's cause line.
