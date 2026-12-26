+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais", "skills"]
+++
# Drift and review judges are proven against known-bad cases

## Question

Filed 2026-12-26 by the person (high priority), from a review of the
multi-agent design-pattern article (MachineLearningMastery, 2026-12-24). It
says: when "the verifier approves weak output", the cause is that "acceptance
criteria are vague or incomplete", and the fix is to "define measurable criteria
that the verifier can check". It also says: "If you cannot state the criteria, a
verifier has nothing concrete to check."

Two of the drive's model judges have never been shown to say no:

- **The drift judge.** On 2026-12-26 the fold answers under
  `~/.local/state/relais/drive/*/` held about 141 `drift: serves` and 13
  `drift: widens`, and **0 `contradicts`**, over agents-many-nodes,
  mechanical-verbs, bounded-waits, blue-factory and rnd-ci-rollout. The
  event log also has 94 `drift_missing`. The brief asks the model to judge
  against the `## Goal anchor`, with no check a tool can run.
- **implementation-review.** The 2026-12-18 lean replay (skills t16) re-ran a
  real, later-fixed homelab-preview-operator blocker on Sonnet twice, and both
  runs approved it. The seat stays on Opus, and nothing re-tests it when the
  model changes.

Do:

1. **A checkable part of drift.** Each anchored ticket's `serves` must name a
   goal id of the anchor, and a fold's new tickets must name one too, or they
   are `widens` by rule. Code computes this before the model runs. The model
   judges only what the rule cannot (`contradicts` against an invariant).
2. **Known-bad cases.** Make a small, committed set of fold briefs that must
   come back `contradicts` or `widens`, and of past diffs with a known
   blocking finding (the homelab-preview-operator one first). Replay it with
   `relais programme replay` and the implementation-review agent, with
   `RELAIS_SESSION_ROUTING=off`. A judge that misses a case fails.
3. **When it runs.** The set runs when a judge's brief or model changes, and on
   a model family not seen before (ADR-0042 `harness.revisit-on-a-new-model`).
   Record the hit rate per model.

## Look at

- f73, f116, f163 and f286 (the drift line and its hold), and the `Done`
  fold brief.
- `relais programme replay` (prints the fold brief from a recorded answer).
- skills t16's lean replay, and memory `spend_breakdown_2026_12` for its
  outcome.
- ADR-0042 (`harness.retire-on-evidence`, `harness.revisit-on-a-new-model`).

## Answer looks like

A merged PR with the rule part of drift, a committed known-bad set of at least
three drift cases and two review cases, a command that replays it and exits
non-zero on a miss, and its first run's hit rate per model in the Resolution.
