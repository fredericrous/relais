---
canonical: decisions:docs/plans/2026-12-05-relais-workers-carry-less-context.md
canonical-plan-id: p-01M93RYQBFV01CY7B51FWNDC76
phases: [2]
status: active
---

Slice: Phase 2, the worker's code rules as an index (ADR-0096, which
replaced ADR-0066 for `guidance.code-rules-in-dispatch`). Phase 3's script,
ticket and git config come in a later PR, at least 3 days after this
release.

## Code review

- relais: backend, lang:rust, lang:python (unix, tui left out: no command-line output or flag change, only the worker prompt text and a measurement script)
