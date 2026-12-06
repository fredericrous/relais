+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

Chosen: report, do not refuse. The smaller change that cannot go unnoticed.

- An involuntary off (host slots on by setting, but the platform has no
  flock or the slot directory is unsafe) says so once on the run: a line on
  stderr and a `host_slots_off` decision event, not an environment warning,
  and the run goes on unqueued. `relais doctor` carries a `heavy` finding
  (warn, never a blocker) naming the cause and the fix.
- A deliberate `0` (`GREENGATE_HOST_SLOTS=0`, git config, machine.toml
  `host_slots = 0`, or `shared_host_slots = "off"`) is silent: no finding, no
  message, no slot directory and no queue. The check is made on the sizing
  first, so an unsafe directory under a deliberate off says nothing.
- Windows: the slots crate is unsupported there (`SUPPORTED` is false), so
  host slots are involuntarily off on Windows. relais runs heavy work
  unqueued, says so once per run as above, and `relais doctor` reports it.
  Whether relais ships on Windows is not verified. The person accepted
  (t06) that the unqueued case gets no relais count cap, only this report.
