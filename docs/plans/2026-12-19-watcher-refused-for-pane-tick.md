---
status: done
branch: prog/follow-ups/f214-watcher-install-refused-for-pane-tick
repos: [relais]
ticket: relais:follow-ups/f214-watcher-install-refused-for-pane-tick
---
# A pane-tick machine refuses the launchd watcher

## Goal

Keep `relais install --watcher` from putting a launchd tick on a machine
whose tick runs in a pane: macOS Local Network privacy blocks a launchd child
from the LAN API proxy, so every session it launches fails.

## Steps

1. `machine.toml` gets a top-level `tick = "launchd" | "pane"` (absent means
   `launchd`), read like `shared_state`: a `TickMode` in greenlift-policy,
   stripped before the strict parse so no other reader changes.
2. `install --watcher` (preview and `--write`) exits non-zero on `pane`,
   writes no plist, runs no launchctl, and names the file and the setting.
3. `relais doctor` warns (component `tick_setting`) when the setting is `pane` and a
   relais-owned plist is present, naming the plist and
   `relais uninstall --watcher --write`.
   An unknown `tick` value or an unreadable or invalid file makes install
   refuse too: it is never read as `launchd`.
4. Messages: the only `install --watcher` mention in relais's own messages is
   the preview line of the command itself; the programme skill has none.

## Verification

Tests in `install_watcher.rs` (pane refuses; `launchd` installs as before;
doctor names the plist) and a policy unit test for the key.

Observed: `cargo test -p relais --test install_watcher` passes all
tests, three of them new for pane, launchd and doctor, and one for a typo
(`tick = "pnae"` refuses and writes no plist); a machine.toml of `tick = ` (not TOML) exits non-zero with no plist and no launchctl call; the policy unit test passes.
