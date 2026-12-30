+++
type = "task"
mode = "hitl"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# set tick = pane in this Mac's machine.toml

## Question

Filed by the fold of [old-gopher](old-gopher-find-what-drives-the-relais-tick-on-this-mac-wit.md) (greenlift PR #1702, merged), from its session's leftovers. The laptop's tick is the herdr-pane loop `~/.local/bin/relais-tick-loop`, and a launchd tick cannot reach the LAN proxy (macOS Local Network privacy, 2026-12-11). Yet `relais install --watcher` on this Mac still previews writing `relais.programme-watch.plist`, because the Mac's `machine.toml` does not set `tick = "pane"` (the setting f214 added). Nothing stops a run, such as follow-ups' open `vernal-jaguar`, from installing the broken launchd job beside the pane loop.

This is held for the person: `~/.config/relais/machine.toml` also holds relais's trust grants, and only the person writes it.

## Steps

1. Add the top-level line `tick = "pane"` to `~/.config/relais/machine.toml`, above any `[table]` header.
2. Run `relais install --watcher`. It should exit non-zero and print the `tick = "pane"` refusal.
3. Run `relais doctor`. It should still print `tick ran lately`.

## Answer looks like

The output of steps 2 and 3, recorded in the Resolution.
