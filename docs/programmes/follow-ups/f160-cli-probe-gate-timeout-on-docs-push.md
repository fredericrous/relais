+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The `greenspotter-cli-probe` gate timed out on a docs-only push

## Question

Filed from f85's session's final answer (PR #942). The PR changed only
documentation, but the local `pre-push greenspotter-cli-probe` gate built
`target/debug/relais` and ran past 600 s on a loaded machine, so the push
landed with that gate reported failed. The gate is `warn` and `heavy` in
`greengate.conf` (greenspotter pack, pattern `+greenspotter.toml`). Should it
run on a push that touches no code? If it should, is the fix in the gate (its
timeout, or reusing an existing build) or in relais's debug build time?

## Look at

- The `greenspotter-cli-probe` line in `greengate.conf`, and what a
  `+greenspotter.toml` pattern selects
- `greenspotter cli-probe` in `~/Developer/Perso/greenspotter`: what it builds
  and how its 600 s bound is set
- PR #942's description, which records the failed gate

## Answer looks like

A Resolution that says why the gate ran on a docs-only push and what bounds
its build. Either the change in relais (pattern, profile or build) with the
gate passing on a docs-only push, or the change filed in the follow-ups map of
greenspotter, the repository that owns the gate.

## Resolution

gist: the gate's `+greenspotter.toml` pattern has no file glob, so it runs on every push; the fix is greenspotter's pack line, filed as its follow-up f09.

`+greenspotter.toml` selects on the marker file alone, so any push to a repository holding `greenspotter.toml` runs `greenspotter cli-probe`, which builds `target/debug/relais` under a fixed 600 s `BUILD_DEADLINE` (`src/cli_probe.rs`). A docs-only push has no reason to build. The pack block in `greengate.conf` is generated, so relais does not edit it; the change is the pack line `*.rs,*.ts,*.tsx,*.go,*.py,greenspotter.toml+greenspotter.toml` (as `greenspotter-size-tree`), not a longer timeout. Filed in greenspotter's follow-ups map as f09 (greenharness/greenspotter PR linked from the relais PR).
