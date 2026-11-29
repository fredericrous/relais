+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t11-heavy-local-cap-removed"]
repos = ["relais"]
+++
# An unsafe or unsupported slot directory fails loudly, not with a warning

## Question

With the cap gone (t11), slots are also off without anyone choosing it: a
non-unix platform, or an unsafe `/tmp/greenharness-slots-<uid>`
(`verify/heavy.rs:1541-1548`). relais then runs heavy work unqueued and only
prints a warning. What does relais do instead: refuse the heavy run, or
report it in `doctor` and on every run's first line? Choose the smaller
change that cannot go unnoticed, and build it.

## Look at

- `verify/heavy.rs` around `:1541-1548` and `HostSlotsOff` reasons
  (`:354-368`): voluntary off (an env var, git config, machine.toml `0`) must
  stay silent and queue-free.
- `doctor/mod.rs`: how it reports a machine finding.
- t06's Resolution: "involuntary off" is the case to make loud.

## Answer looks like

- An involuntary off (unsupported platform, unsafe directory) produces a
  `doctor` finding and a visible, non-warning-level message on the run; a
  deliberate `0` produces neither. Tests for both.
- Windows: say what happens there (relais may not ship on Windows; the
  Resolution states the answer).
