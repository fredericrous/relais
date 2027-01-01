+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# read_launches is 132 lines and launch.rs is past the size limit

## Question

`read_launches` is 132 lines, and `cli/programme/launch.rs` is past the size
limit. The `greenspotter-size` gate warns on both. Should `read_launches` be
split and `launch.rs` cut below the limit, with behaviour unchanged?

Measured again on 2027-01-01 by fleet-orchestrator's mighty-elder:
`read_launches` is 144 lines.

## Look at

- `crates/relais/src/cli/programme/launch.rs`: run `greenspotter-size` on it
  for the function lengths and the file size.
- `read_launches`, the drive's own launch reader (`Pass::read_launches`).

## Answer looks like

`greenspotter-size` reports neither `read_launches` nor `launch.rs`, and the
existing tests pass unchanged.
