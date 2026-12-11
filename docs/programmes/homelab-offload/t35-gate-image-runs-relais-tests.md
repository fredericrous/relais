+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["homelab", "relais"]
+++
# relais `cargo test` passes in a gate pod sized for it

## Question

t33 found the cache works, but a gate pod cannot run relais's `cargo test`
yet. 82 of 3,704 tests failed because `ps`, `pgrep`, `kill` and a few other
tools are missing from `gate-runner`. A warm run took about 8.3 min at
2 CPUs and 4Gi against 6m08s for CI's Linux leg, and memory touched the cap.
Add the missing tools to the image and give the `cargo-test` gate pod enough
CPU and memory that a warm run passes in less time than CI's leg.

## Look at

- t33's Resolution: the failing test list, pod shape and timings.
- homelab `gate-runner` image and the gate pod template (CPU and memory
  limits, the `greengate-gates-priority` quota, wk-3 capacity).
- t33's note that wk-3 preempted `gate-batch` pods for `forgejo-runner-heavy`
  (t37), which a longer, larger pod makes more likely.
- `programme_cli::a_ctrl_c_during_the_fetch_leaves_no_fetch_and_no_lock`,
  which t33 saw fail on the laptop on every run: if it fails in the pod too,
  it is not this ticket's fault; name it and file it as a relais follow-up.
- `gate-cache-*` size against t33's 30Gi recheck line (the volume prunes at
  40Gi).

## Answer looks like

A merged image change, the pod size chosen with the reason, and one warm
`cargo test --no-fail-fast` in a gate pod on the current relais tree: zero
failures, wall time below CI's Linux leg. If no size that wk-3 can hold
beats it, say so: t34 then has no wall time to save. A run preempted
(t37) is rerun, not recorded.
