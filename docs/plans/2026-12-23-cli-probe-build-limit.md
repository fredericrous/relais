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
One config key and its comment, and the greenspotter pin; no further panel.

## Goal
greenspotter 0.24.0 reads `build_timeout_seconds` on a `[[cli.programs]]`
entry (default 600 s). Set it on relais's entry so the pre-push `cli-probe`
build no longer fails on a loaded host.

## Steps
1. `build_timeout_seconds = 1800` on the `[[cli.programs]]` entry of
   `greenspotter.toml`, with a comment giving the measure, load and date.
2. Bump the greenspotter pin from 0.22.1 to 0.24.0 in `Makefile`
   (`lint-tools`) and `.github/workflows/ci.yaml` (version and the
   checksum of `greenspotter-0.24.0-x86_64-unknown-linux-gnu.tar.gz`).
   The greenspotter plan kept CI's pin as a non-goal, but `make lint-tools`
   requires the exact version, and the plan's own host upgrade to 0.24.0
   broke local `make lint` and `make check` for every relais session on
   this host (implementation review). decided-by: agent (ADR-0080).
3. Record the result in the greenspotter ticket; it stays open until a cold
   run holds a 1-min load of at least 24 at both ends.

## Verification
- Cold `greenspotter cli-probe` (0.24.0, new worktree, no `target/`, limit
  86400 set uncommitted): exit 0 in 212 s, 1-min load 15.0 at start and 15.4
  at end (not loaded); again in 209 s, load 28.4 at start and 17.2 at end
  (loaded at its start only). Three times 212 is 636, rounded up to the next
  multiple of 600 (1200), under the 1800 s floor: 1800.
- Cold run at the committed value (worktree detached at the key's commit,
  049a27cda): exit 0 in 174 s, stderr `limit 1800 s`, margin 1626 s; load
  23.1 at start and 15.0 at end.
- No run held a 1-min load of at least 24 at both ends, so the greenspotter
  ticket stays open for that measure.
- greenspotter 0.24.0 on this tree: `greenspotter sync --check` exit 0,
  `greenspotter check .` exit 0, `make lint-tools` exit 0. The checksum was
  read from the release's `SHA256SUMS` and matched the downloaded asset.
