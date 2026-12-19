+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A machine whose tick runs in a pane refuses the launchd watcher

## Question

On 2026-12-11 the launchd tick was removed from this Mac. macOS Local
Network privacy blocks launchd children from reaching the LAN API proxy,
so every session it launched failed with ECONNREFUSED or EHOSTUNREACH. The
tick moved to a pane loop (`relais-tick-loop` in herdr). On 2026-12-15
09:31 the shell ran `relais orchestrator stop; relais install --watcher
--write; relais orchestrator start` (fish history), likely a pasted
recipe, and the plist came back. When the pane loop died on 2026-12-16
around 22:10, the launchd tick did not leave the drive paused. It launched
sessions, and every one of them failed with EHOSTUNREACH after ~180 s.
Fixing it by hand needed `relais uninstall --watcher --write` on
2026-12-17.

How does `relais install --watcher --write` know that this machine must
not get a launchd tick?

1. **A machine setting**, for example `tick = "pane"` in
   `~/.config/relais/machine.toml`, that makes `install --watcher` refuse
   and name the setting. Or a measured check: a one-shot LaunchAgent
   probes the API base URL with a non-Apple binary, as on 2026-12-11.
   Apple's `/usr/bin/curl` is exempt and would pass falsely.
2. **Does `relais doctor` report a launchd plist** on a machine set to
   `pane`, so one already installed is found?
3. **Do relais's own messages and the programme skill** still suggest
   `install --watcher` anywhere such a machine would read it?

## Look at

- `crates/relais/src/cli/install.rs` (`install --watcher`, around line
  540-640) and `crates/relais/src/install/watcher.rs`.
- The machine trust file `~/.config/relais/machine.toml` and its reader.
- The memory note on the 2026-12-11 Local Network block for the
  measurement.

## Answer looks like

- A test: with the setting at `pane`, `relais install --watcher --write`
  exits non-zero, writes no plist and names the setting. Without the
  setting, the behaviour does not change.
- `relais doctor` on a `pane` machine with the plist present names it and
  the uninstall command.

## Resolution

gist: a machine setting `tick = "pane"` in machine.toml makes `install --watcher` refuse; doctor warns about an installed plist.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f214-watcher-install-refused-for-pane-tick.md

1. Setting, not a probe: top-level `tick = "launchd" | "pane"` (absent is `launchd`), read like `shared_state` and left out of the strict settings parse. `install --watcher`, preview or `--write`, exits 2 on `pane`, writes no plist, runs no launchctl and names the file and the setting. A probe would need a non-Apple binary and a LaunchAgent, and fails open.
2. `relais doctor` warns (component `tick_setting`) when the setting is `pane` and a relais-owned plist is present, naming it and `relais uninstall --watcher --write`.
3. No relais message or skill outside `install --watcher` itself suggests the command; the plugin and programme skill have none.

Tests: `install_watcher.rs` (3), `the_tick_key_reads_as_two_modes_and_is_not_a_setting`.
