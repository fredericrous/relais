+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the reap's other raw path prints can still split or recolour output

## Question

Filed from the leftovers of [plucky-jar](plucky-jar-reap-path-prints-escape-control-characters.md) (greenlift PR #1905, merged as 7057a1be4e). plucky-jar escaped the paths of the reap's "could not clear the attempt on" line, the give-back's "could not delete" and "could not move … aside" messages. Other reap report lines still print a raw path or note: the report lines of `Entry::lines`, and the `UNKNOWN: <lock dir>` notes. A directory name holding a line break or an ESC can still split the line or recolour the terminal there. Escape them through the same rule as `shown_path` and `holders::escaped`, and give each a test with such a path that compares the whole line. Read from the code, not reproduced.

## Look at

- `crates/greenlift-programme/src/programme/reap.rs` and `reap/give_back.rs`: the `Entry::lines` report and the `UNKNOWN: <lock dir>` note.
- `shown_path` in `crates/greenlift-programme/src/programme/say.rs`, and `holders::escaped`.

## Answer looks like

Every reap report line that prints a path or a note holds it through `shown_path`, and a test gives each such line a path holding `\n`, `\r` and ESC and finds the whole line with the control characters escaped. A line that prints no such path is left as it is.
