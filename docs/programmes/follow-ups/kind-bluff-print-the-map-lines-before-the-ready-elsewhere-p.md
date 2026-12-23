+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Print the map lines before the ready-elsewhere partial warning

## Question

`relais programme next`: on the parked path, the line "the ready-elsewhere list may be partial: a programme failed to load (see above)" prints before the invalid-map line it refers to. Print the map lines first.

## Look at

- `crates/relais/src/cli/programme/next.rs` (the `partial` warning, line ~193)

## Answer looks like

The invalid-map lines are printed before the partial warning, with a test on the order.

## Done when

- The order is fixed and tested.
