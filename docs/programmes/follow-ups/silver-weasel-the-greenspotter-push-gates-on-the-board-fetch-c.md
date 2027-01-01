+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the greenspotter push gates on the board-fetch change are not attested

## Question


The greenspotter push gates on greenlift PR #1887 passed only under warn, so they were not attested locally. Run the strict gates on the merged tree and record the result. The full `cargo test -p greenlift` on that tree was left to CI. Source: leftover of spicy-jar.

## Look at
- greenlift pre-push greenspotter gates.
- The merged greenlift tree at 71950f80b5.

## Answer looks like
The Resolution records the strict gate result and the full `cargo test -p greenlift` result on 71950f80b5, with any size warning filed as its own ticket.
