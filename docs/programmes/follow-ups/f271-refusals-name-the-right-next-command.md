+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A refusal names the command that would work

## Question

On a tick-driven map, `relais programme claim` exits 8 and prints only "next: set `pause` in map.md to drive by hand", which stops the whole map and needs a commit on main; it does not name `relaunch` or the re-arm of f221. `relais programme rearm --ticket <id>` on a held ticket has nothing to re-arm and does not say that held tickets are not its job.

Filed from f186's review: a paused map also refuses a hand claim of a new ticket (`programme.rs`), so `pause` must not be offered as a way to claim by hand; `relais programme drive <slug>` does work and should be named. The clap help text of Claim and Launch (`crates/relais/src/cli/mod.rs`) gives the same `pause` advice. The `contains("pause")` assertions in `crates/relais/tests/programme_claims.rs` change with it.

Which next command should each refusal print for a person who wants one ticket started again?

## Look at

- `refuse_tick_driven` in `crates/relais/src/cli/programme.rs`; `rearm`; `relaunch.rs` (mechanical-verbs t10); f221.

## Answer looks like

Each refusal prints the lightest command that does what was asked, tested by its text; the `pause` route is no longer offered as a way to claim by hand.
