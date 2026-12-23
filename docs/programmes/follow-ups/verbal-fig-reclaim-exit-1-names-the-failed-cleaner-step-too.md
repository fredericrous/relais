+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Reclaim exit 1 names the failed cleaner step too

## Question

t71's Resolution explains the `reclaim` exit 1 only by the raised target not
being reached. The failed `brew cleanup -s` step also causes it, since
`Report::ok()` is `reached && !troubled()`. Should the Resolution, or the
reclaim report, name both causes?

## Look at

- `crates/greenlift-programme/src/programme/reclaim.rs`: `Report::ok()`.
- [t71](t71-repositories-cloned-on-demand.md) Resolution: the exit 1 explanation.

## Answer looks like

The reclaim report names each cause of a non-zero exit (target not reached,
a cleaner that failed), with a test for the failed-cleaner case.

