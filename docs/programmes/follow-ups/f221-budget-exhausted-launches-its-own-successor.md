+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A `budget_exhausted` run with a candidate should launch its own successor

## Question

A run that stops on `budget_exhausted` with a candidate leaves the agent to
recover it with a `kind: verify` run, and its outcome text tells the agent to
ask the person about wall time. In the slots-viewer session this happened
twice, and the person said: full automation, no human in the loop, the LLM
judges. `timed_out_verify_queued` already launches its verify successor by
itself. Should `budget_exhausted` do the same, and, when that verify shows
unfinished work, launch a `change` successor with a raised per-run
`wall_seconds`? Setting `limits.wall_seconds` in the contract did not stop the
exhaustion either (7200 was accepted and ignored).

## Look at

- where `timed_out_verify_queued` is decided, and the `budget_exhausted` outcome text in the plugin
- the contract field `limits.wall_seconds`: where it is read, and why it did not raise the budget
- memory note `feedback_llm_judges_run_budgets` and ADR-0112 (`work.person-decisions`): the rule that run tuning is the agent's call, never the person's

## Answer looks like

A `budget_exhausted` run with a candidate ends with a verify successor started
without a question, a raised-wall-time `change` successor when the verify shows
unfinished work, outcome text that names no question to the person, and a test
for each branch. `limits.wall_seconds` either takes effect or is refused with a
reason.
