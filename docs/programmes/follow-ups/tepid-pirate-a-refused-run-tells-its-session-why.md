+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A refused run tells its session why

## Question

Filed from the final answer of fleet-orchestrator's lemon-cave (2026-12-24).
relais refused two runs of a `claude -p` ticket session before they had a run
id. The session was never told why: `mcp__relais__status` showed only
`starting-1 blocked`, and the plugin's message only an exit with code 3. By
that session's reading, `relais run` prints the `native_unpriced` text to
stderr and sends no `done` line with a code. It worked the cause out from
`relais doctor` and the source, and held the ticket on that reading.

A run refused before it exists should give its session the refusal's code and
text, in both the status answer and the plugin's message.

## Look at

- `crates/relais/src/native_pricing.rs` (the refusal) and the other refusals
  `relais run` can make before a run id exists.
- `claude-plugin/`: the outcome message and the status tool, and
  `claude-plugin/tests/outcome.test.ts`.

## Answer looks like

Tests in which a run refused before its run id, `native_unpriced` among the
cases, shows the refusal's code and text in the status answer and in the
message the session gets.
