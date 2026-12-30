+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a launch that always fails gets a bounded retry

## Question

murky-hearth (greenlift PR #1743) made a failed launch retry at every pass,
with no count and no 24-hour judgement run. A launch that always fails now
repeats its `failed <id>: ...` line on every pass, forever. Bound the retry:
after a fixed number of failed passes the ticket is held with a reason, and
the bound is one named constant. Ticket sessions and drive launches share the
same rule.

## Look at

- `holds-until:` in `drive/fleet.rs`, and the retry paths the murky-hearth
  Resolution names (`tick::start_never_ran`, the takeover-then-launch path).
- murky-hearth's Resolution, the "retry is not counted" bullet.

## Answer looks like

A test in which a launch that always fails is tried the bound's number of
passes, then held with a reason naming the failed launch, and a test that the
bound is one constant. Both fail without the change.
