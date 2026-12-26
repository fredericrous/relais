+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# placement builds each peer's repo map once

## Question

`placement` rebuilds each peer's repository map for every ticket; build it once
per pass. `Fleet` carries test-only fields; move them behind `cfg(test)` or
into the tests. Minor.

Filed by the fold of homey-quill (PR #1491), from its leftovers (second implementation-review round).

## Look at

- `placement` in `crates/greenlift/src/shared_state/tick.rs`; `Fleet` in `crates/greenlift/src/cli/programme/drive/fleet.rs`.

## Answer looks like

`cargo test -p greenlift --test fleet_claim` still passes; each peer's map is
built once per pass and `Fleet` has no test-only fields.
