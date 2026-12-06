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

- relais: backend, lang:rust (lang:python left out of this PR: its only Python file, the measurement script, is Phase 3's PR, which seats it; unix, tui left out: no command-line output or flag change, only the worker prompt text)

## Decision log

- 2026-12-06: `tool_checked_ids` moved from `prompt.rs` into the test module, against Phase 2's "leave it alone": production no longer calls it, and the module-cycles check refuses a top-level `#[cfg(test)]` item in `prompt.rs`.
- 2026-12-06: `indexed_ids` returns the ids `worker_code_rules_block` shows under the worker budget, so the `guidance_index` event never names a rule the budget dropped (implementation-review and backend, medium).
- 2026-12-06: the worker's code-rules block measures 16,223 B on this repository's rules, not the plan's "about 8k" (55 code rules, median index line 230 B, longest `cli.args.posix-syntax` at 829 B). The measurement test's bound is 20k instead of 12k. The same test measures the block before at 49,349 B, so the cut is about 33k B (about 9k tokens per turn at 3.6 chars a token), as the plan expected; the starting point was larger than its 40k median. Shortening statements would be a new decision, not this plan's.
- 2026-12-06: lang:python not seated on this PR: its only Python file, the measurement script, is Phase 3.
- 2026-12-06: the intro keeps both the plan's sentence and `greentopo_rule_instruction` (lang:rust low finding rejected): the instruction carries the `repo:` argument and the CLI fallback the plan's sentence lacks.
- 2026-12-06: the code was written by relais runs `run-661e815b8df8c-1329d` and `run-661eafd93df8d-1371a`; the second's candidate was applied by hand after its verify successor exited 4 on an overloaded host (load ~48).

## Implementation review

- implementation-review (opus): approve-with-changes; event ids follow the budget (medium, fixed); stale comments and a test name (low, fixed); plan departure recorded above (low, fixed). 63k, 59 s.
- backend (sonnet): approve-with-changes; the same event finding (medium, fixed) with an over-budget assertion on the event; event coverage for a judged rule is `a_run_journals_the_rules_its_worker_got_as_lines` (low). 45k, 20 s.
- lang:rust (sonnet): approve-with-changes; `tool_checked_line` doc (low, fixed, name kept: the reviewer calls it too); stale comments (low, fixed); needless clone (low, fixed); doubled fetch sentence (low, rejected above). 40k, 15 s.
- After the rebase onto d710884cc (tree f7cfc5ad8ab7): implementation-review (opus) approve, no finding; backend (sonnet) approve, two low: a second render of the block in `indexed_ids` (kept, pure and same budget) and a budget-cut event test (already `a_worker_code_rule_over_budget_is_a_run_event_and_a_receipt_guidance_line`, asserting no `guidance_index` line names `b.huge`); lang:rust (sonnet) approve-with-changes, three low, carried into Phase 3's PR: wrap one long test doc comment, pass `indexed` without the `Vec<&str>` copy, `trim()` before the empty-statement check.
