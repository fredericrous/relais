+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# host_place warnings print unprefixed continuation lines

## Question

Filed from the leftovers of [cedar-rose](cedar-rose-drive-helpers-outside-drive-print-unprefixed-con.md) (greenlift PR #1868, merged as 80904711). cedar-rose made every stderr line of `capacity.rs` carry the `greenlift: ` head. `crates/greenlift/src/cli/programme/host_place.rs` still prints its settings, headroom and launch-record warnings through raw `say`. During a ticket launch, a `machine.toml` that does not parse therefore leaves the later lines of its parse error without the head. Route these warnings through `tell_headed`.

## Look at

- `crates/greenlift/src/cli/programme/host_place.rs`: its `say` calls.
- `crates/greenlift/src/cli/programme/drive/pass.rs`: `tell_headed` and the other head functions.
- The binary tests cedar-rose added for `programme capacity` with a broken `machine.toml`, as a model.

## Answer looks like

A test through the binary launches a ticket with a `machine.toml` that does not parse, and every printed line of the warning starts with `greenlift: `. Putting one raw `say` back turns the test red.

## Resolution

gist: host place warnings carry the `greenlift: ` head on every line

Merged in [PR #1904](https://github.com/greenharness/greenlift/pull/1904) (12616f6f6c). Every stderr line of `host_place.rs` now goes through `tell_headed`, so a `machine.toml` that does not parse prints headed lines during a hand `programme launch` or `relaunch`. A binary test launches with such a file and asserts every stderr line is headed; with the settings-warning loop put back on `say` it fails. A source guard forbids raw stderr writes in the file. `relaunch` has no binary test of its own: it shares `host_place::ask`. Plan: [host place lines keep their head](../../plans/2027-01-01-host-place-lines-keep-head.md).
