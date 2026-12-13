+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# An `ipc` test failed once in the full `relais --lib` run

## Question

Filed from f100's final answer (PR #913). In its full `relais --lib` run, one
`ipc` test failed once and passed when run alone. The session did not record
the test's name or the failure output, so it is not known which test failed,
or whether it is a timing or shared-state flake. Is it a flake of its own, or
another instance of the load-dependent test windows of f09 and f97?

## Look at

- `crates/relais/src/ipc.rs`: its tests, to find which one reads shared state
  or a timing bound.
- `docs/programmes/follow-ups/f97-dispatching-session-slot-test-flake.md` and
  `f09-claims-hook-lock-flake.md`: the same kind of load-dependent failure.

## Answer looks like

The failing test is named, from the CI or local logs that carry its output.
Then it is reproduced under load (the full `relais --lib` run, repeated), and
either its cause is fixed, or a Resolution says why it does not recur and
which run would show it.
