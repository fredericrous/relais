+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The work-programme-tickets Rule says the brief names the plan commit

## Question

Raised by the implementation review of f79 (PR #848). The launch brief now
tells a ticket session that a code or config ticket's first commit is the
plan `docs/plans/<date>-<slug>.md` with the filled `ticket: <repo>:<slug>/<id>`
key, and that the push guards recognise the ticket only by it. No Rule in
`features/work-programme-tickets.md` states that. A later edit to the
brief could drop the sentence and no Rule would notice.

## Look at

- `features/work-programme-tickets.md`: the Rules on the ticket protocol and
  the plan commit.
- `crates/relais/src/programme/launch.rs`, `brief()` and the test
  `the_brief_names_the_ticket_both_sessions_and_the_last_line`.

## Answer looks like

A merged PR that adds a Rule to `features/work-programme-tickets.md` saying
the launch brief names the ticket's plan commit and its filled `ticket:` key,
with the feature's check (or the brief test) covering that it does. The
Rule's wording matches the sentence `brief()` renders.

## Resolution

gist: `features/work-programme-tickets.md` now carries a Rule that the launch brief names a code or config ticket's plan commit and its filled `ticket:` key; the existing brief test is its check.

- **Rule.** Added after "A launched ticket session holds the ticket's claim": the brief tells the session the first commit is `docs/plans/<date>-<slug>.md` with the filled `ticket: <repo>:<slug>/<id>` key, and that the push guards recognise the ticket only by it. The wording matches the sentence `brief()` renders (`launch.rs:156-157`).
- **Check.** `the_brief_names_the_ticket_both_sessions_and_the_last_line` already asserts that sentence with a filled key and that no `<repo>:` placeholder is left; the Rule names it. The Rule text itself is read by review, not by a test.
- **No fragment.** An internal feature Rule is no user-visible change.
