# Full reviews: launch brief names ticket plan

## Round 1

- backend (sonnet, 18k tokens, 15 s): approve-with-changes. Medium: Verification had no input, expected or observed result (accepted). Medium: the repository name in the key cited no resolver (accepted: `plan_holder::ticket_key` with `target.repo`). Low: the `<repo>` fallback had no test (accepted: fallback removed). Low: a comment under Outcome (rejected: it is the machine comment).
- lang:rust (sonnet, 17k tokens, 14 s): approve-with-changes. Medium: name the expression that derives the repository name (accepted, as above). Low: needle casing; needles go in the existing loop; the sentence needs a leading space in the `format!` literal (accepted).
- tui (sonnet, 13k tokens, 7 s): approve. Low: dangling arrow; fallback without a needle (accepted).
- unix (sonnet, 14k tokens, 10 s): approve-with-changes. Medium: the path-basename rule may not match the guards' name (accepted, as above). Low: fallback unverified; dangling arrow (accepted). Low: argument size is far below ARG_MAX (no edit asked).

## Round 2

- backend (sonnet, 16k tokens, 12 s): approve; every round-1 finding resolved.
- lang:rust (sonnet, 14k tokens, 9 s): approve; every round-1 finding resolved.
- tui (sonnet, 13k tokens, 8 s): approve; both resolved.
- unix (sonnet, 14k tokens, 10 s): approve; every round-1 finding resolved.

## Codex

- codex (high effort): approve-with-changes. Medium: the three needles pass even when "the first commit is the plan" is removed; assert the complete rendered sentence.

## Carried into implementation

1. backend, unix (low): the Picture and Goal show the placeholder `<repo>:<slug>/<id>` while the brief carries the filled key.
2. backend (low): every `BriefFacts` construction site gets `repo`.
3. lang:rust (low): a negative needle, the brief holds no literal `<repo>:`.
4. tui (low): the needle includes the backticks around the filled key.
5. unix (low): the test's `repo: "alpha"` cannot show that the launcher and `claim` pass the same value; note where both come from.
6. codex (medium): the test asserts the complete rendered sentence.
