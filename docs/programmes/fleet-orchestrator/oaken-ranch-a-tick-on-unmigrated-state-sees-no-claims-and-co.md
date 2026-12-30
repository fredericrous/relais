+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a tick on unmigrated state sees no claims and could start claimed tickets

## Question

Filed from [dusty-anvil](dusty-anvil-a-launched-ticket-session-s-own-claim-refresh-is.md) (greenlift PR #1700). A greenlift 0.129.0 tick on a machine whose state was not migrated reads `~/.local/state/greenlift`, sees no claims and no live sessions, and could start tickets already being worked (pine-castle's refresh was refused for this reason on 2026-12-29). Nothing refuses that pass today. Should a tick refuse, or warn and start nothing, when a real relais state directory stands beside an empty greenlift one?

## Look at

- `crates/greenlift/src/cli/programme/take.rs`: the refusal that now names both directories and prints `next: greenlift migrate --dry-run`.
- The tick's pass entry in `watch/`, and decisions:ADR-0073 (state moves once, claims are not read from the relais directory).

## Answer looks like

A tick pass on unmigrated state starts nothing and says why, exit code stated, with a test on a state tree that has live claims only in the relais directory.
