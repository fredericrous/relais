+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Launch brief names the ticket plan as the first commit

## Question

On 2026-12-11 a drive ticket session (greenrack f22) implemented, reviewed
and committed its work but never wrote its plan file
`docs/plans/<date>-<slug>.md` with `ticket: <repo>:<slug>/<id>` front matter.
The push guards recognise a ticket only through that plan, so the push
preview guard refused the push and the session reported HELD.

The brief built by `brief()` in `crates/relais/src/programme/launch.rs`
(around lines 120-140) only points at the skill's protocol section. Add one
line that says the first commit is the plan `docs/plans/<date>-<slug>.md`
with `ticket: <repo>:<slug>/<id>` front matter, and that the push guards
recognise the ticket only by it.

## Look at

- `crates/relais/src/programme/launch.rs`, `brief()` and its tests.
- `crates/relais/tests/it/programme_skill.rs`, which checks the skill's
  protocol text the brief points at.

## Answer looks like

A merged PR that changes the brief. The brief test asserts the new line: the
first commit is `docs/plans/<date>-<slug>.md`, with `ticket: <repo>:<slug>/<id>`
front matter, and the push guards recognise the ticket only by it.
