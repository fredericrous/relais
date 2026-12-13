+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Do the registered-tool tool.call catch answers hold in a live session?

## Question

f28 measured, in `claude plugin test` (Claude Code in the checkout), that a
thrown `tool.call` hook on `mcp__relais__onboard`, `trust`, `trust_holdouts`,
`decide` and `feedback` answers its caller with its `.catch`. CI pins Claude
Code 2.1.291; that version was not checked live. Does a live session on 2.1.291,
with the relais plugin installed, give the same answer?

## Look at

- `claude-plugin/tests/catch-answers.test.ts`: the five tests and the probe
  shape they use.
- f28's Resolution and f25's probe (a throwing hook with a `.catch` returning
  a marker, asserted through `$.tool.call`).
- A live session of the plugin: trigger one hook throw per tool in a scratch
  repository and read what the caller received.

## Answer looks like

For each of the five tools, the live caller gets the `.catch` answer. Where
one does not, the hook catches its own failure inside its body, as f25 did,
and the test change is filed with it. A live result that differs from the
plugin test is a finding in this map, not a silent edit.

## Resolution

gist: on a live Claude Code 2.1.291 session a thrown registered-tool hook answers its caller with its `.catch`, for all five tools; no change.

Measured 2026-12-13 with `claude -p` 2.1.291 (installed from npm into a scratch
directory, in a scratch git repository) and the plugin loaded with
`--plugin-dir` from a copy of `claude-plugin/` whose five hooks (`onboard`,
`trust`, `trust_holdouts`, `decide`, `feedback`) throw `probe` before their body.
The model called each tool; what the caller received:

- `onboard`, `trust`, `trust_holdouts`: `declined: relais could not ask the person (internal error). Nothing was written or allowed.` (`CONSENT_FAILED`).
- `decide`: `relais decide failed inside the plugin (internal error); whether the answer was recorded is unknown: ...`.
- `feedback`: `relais feedback failed inside the plugin (internal error); whether the outcome was recorded is unknown.`

The same live session with the unmodified plugin reached the tools (`unknown
run run-1`), so the plugin loads and the tools are registered there. This
matches `claude-plugin/tests/catch-answers.test.ts`; no hook or test changes.
Not covered: 2.1.346 (the installed version) was not run; a throw from a real
`process.run` failure, as opposed to an injected one, was not provoked (the
plugin host resolved `relais` despite a stripped PATH).
