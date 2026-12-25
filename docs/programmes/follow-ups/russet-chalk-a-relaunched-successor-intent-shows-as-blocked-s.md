+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A relaunched successor intent shows as blocked starting-2 and starting-3

## Question

After a worker hit its wall time, the plugin made two extra launches of the same successor intent (`intent-d78843c710ba7312`). Both were refused `intent_already_claimed`, which is right, but the session's status list shows them as blocked `starting-2` and `starting-3`. Filed from stormy-stork's session (2026-12-25). Why did the plugin launch the same intent three times, and should a refused duplicate appear in the status list at all?

## Look at

- `crates/greenlift-ledger/src/successor.rs`, `crates/relais/src/cli/run.rs` and `crates/relais/src/cli/mod.rs`: where `intent_already_claimed` is raised.
- The plugin's launch path after a wall-time end, and the status list that renders `starting-N`.
- That run's events for the three launches.

## Answer looks like

- The cause of the two extra launches, from the events.
- A refused duplicate launch leaves no blocked row in the status list (or the list says it is a duplicate of the first), and a test pins it.
