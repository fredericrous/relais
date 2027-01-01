+++
type = "task"
mode = "afk"
status = "open"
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

