---
status: active
branch: prog/follow-ups/lofty-river-release-the-cli-probe-build-limit-and-set-it-in
repos: [relais]
adrs: []
ticket: greenspotter:follow-ups/lofty-river-release-the-cli-probe-build-limit-and-set-it-in
---
# Set the cli-probe build limit

## Review panel
👉 **Decide:** none — a pointer plan; the reviewed plan is greenspotter's
`docs/plans/2026-12-23-release-cli-probe-build-limit.md` (ticket session).
One config key and its comment, no code; no further panel.

## Goal
greenspotter 0.24.0 reads `build_timeout_seconds` on a `[[cli.programs]]`
entry (default 600 s). Set it on relais's entry so the pre-push `cli-probe`
build no longer fails on a loaded host.

## Steps
1. `build_timeout_seconds = 1800` on the `[[cli.programs]]` entry of
   `greenspotter.toml`, with a comment giving the measure, load and date.
2. Close the ticket in greenspotter (its own PR).

## Verification
- Cold `greenspotter cli-probe` (0.24.0, new worktree, no `target/`, limit
  86400): exit 0 in 212 s, 1-min load 15.0 then 15.4; again in 209 s, load
  28.4 then 17.2. Three times 212 is 636, rounded up to 1200, under the
  1800 s floor: 1800.
- relais CI pins greenspotter 0.22.1, which ignores the unknown key; its
  `check` job on this tree is the proof.
