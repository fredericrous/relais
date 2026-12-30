+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a_process_gets_to_clean_up flakes on Ubuntu

## Question

`procs::session_kill::tests::a_process_gets_to_clean_up_before_it_is_killed`
failed at `crates/greenlift-core/src/procs/session_kill.rs:220` on ubuntu-latest
in run 52000860299, seen in the red runs of the dandy-coyote window (#1498).
It is not a Windows failure. Is it a race in the kill grace period, or an
assertion that asserts too much, as nomad-lava found for its drive test?

## Look at

- `crates/greenlift-core/src/procs/session_kill.rs:220` and the test's grace
  period and wait.
- Run 52000860299 log for the failing assertion.

## Answer looks like

The test either waits on an observable event instead of a fixed time, or the
race is named and fixed in `session_kill`. Rerun the test under load to confirm.

## Occurrences

- run 52702607945 (main push 79ce6b4ac0), job 163105726422, ubuntu-latest:
  "still running after the kill: pid 205834", after the full 60 s grace. The
  Ubuntu job passed on the next push.
</content>
