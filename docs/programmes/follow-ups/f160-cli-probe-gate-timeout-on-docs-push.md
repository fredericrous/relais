+++
type = "task"
mode = "afk"
status = "open"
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
