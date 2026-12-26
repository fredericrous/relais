---
id: review-a-candidate
code:
  - crates/greenlift/src/runner/review/
  - crates/greenlift/src/runner/tests/review_repair.rs
  - crates/greenlift/src/runner/tests/review_stop.rs
  - crates/greenlift/src/runner/tests/review_parts.rs
  - crates/greenlift/src/runner/tests/review_retry.rs
  - claude-plugin/agents/greenlift-reviewer-*.md
---
# Have a separate reviewer read a candidate that passed its checks

## Scenarios

### review-dispatched

**Trigger.** A change candidate has passed every check and its review level requires a reviewer.
**Outcome.** A reviewer reads the candidate and its findings are recorded on the run.

### review-in-parts

**Trigger.** A person answers review-parts to a run stopped because the patch is over the review budget.
**Outcome.** The patch is reviewed in parts and the findings are combined.

### review-answer-retried

**Trigger.** A reviewer answer cannot be read and the review is asked again.
**Outcome.** The review is asked again, and the run stops when the answer stays unreadable.

## Rules

- A candidate that has not passed every check is not sent to a reviewer.
- The reviewer's findings are reported on their own, apart from the checks.
- A patch over the review budget stops the run and waits for a person's answer before it is reviewed in parts.
- A reviewer that ends without a readable terminal result is asked once more, then the run stops needing a person.
- A reviewer never edits the candidate.
- A review the level does not require is not run, unless a person answered review-parts.

## Notes

A separate reviewer agent reads a candidate that passed its checks and reports findings on their own, in parts when the patch is too large.

After, per Scenario (the source of `depends_on`):

- `review-dispatched`: run-a-task-verified
- `review-in-parts`: run-a-task-verified
- `review-answer-retried`: dispatch-run-agents
