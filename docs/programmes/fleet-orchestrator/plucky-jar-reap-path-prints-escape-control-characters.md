+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# reap path prints escape control characters

## Question

Filed from the leftovers of [chalky-lodge](chalky-lodge-headless-reap-and-stranded-prints-escape-control.md) (greenlift PR #1865, merged as eed99a6fd3).

chalky-lodge escaped the slug and repository names of the `reap` and `stranded` prints. Two prints still write a raw path, which a directory name can fill with a line break or an ESC: "could not clear the attempt on `<path>`" in `crates/greenlift-programme/src/programme/reap.rs` and "could not delete `<path>`" in `reap/give_back.rs`. Both were read from the code, not reproduced. Escape the path in both through the same escape. The closed-stderr problem of the second belongs to `bright-fiord`.

## Look at

- `crates/greenlift-programme/src/programme/reap.rs` and `reap/give_back.rs`.
- `holders::escaped`.

## Answer looks like

A test gives each print a path holding `\n`, `\r` and ESC and finds the line whole, with the control characters escaped.

## Resolution

gist: the reap's "could not clear the attempt on" line and the give-back's "could not delete" and "could not move … aside" messages spell out the control characters of their path.

- Each message is built by one function that shows its path through `shown_path`, the programme crate's escape. It applies the same rule as the CLI's `holders::escaped`, which this crate cannot call. `shown_path` moved from `load/origins.rs` to `say.rs`, because `reap` importing `load` closes a module cycle.
- "could not move … aside" is the sibling of the "could not delete" message, on the same kind of path, so it is escaped too.
- Tests give each builder a path holding `\n`, `\r` and ESC and compare the whole line. The failures themselves are not provoked.
- Plan: `docs/plans/2027-01-01-reap-path-prints-escape.md`. relais run `run-663fffded5cc2-c80` ended `blocked` on a host-slot wait; its candidate was applied by hand.
