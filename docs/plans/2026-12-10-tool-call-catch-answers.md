---
status: done
branch: prog/follow-ups/f28-tool-call-catch-answers
repos: [relais]
adrs: []
ticket: relais:follow-ups/f28-tool-call-catch-answers
---
# Test the `.catch` answers of the plugin's registered tools

## Plan

One test per `.catch` of a registered MCP tool (onboard, trust,
trust_holdouts, decide, feedback): `process.run` throws inside the hook, and
`$.tool.call` must return the `.catch` answer. Tests only, in
`claude-plugin/tests/catch-answers.test.ts`; no hook changes. The `run` tool
has no `.catch`, so none to test.

## Code review

`lang:typescript`
