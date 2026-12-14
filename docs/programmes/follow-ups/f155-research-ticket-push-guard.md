+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Do the push guards refuse a research or grilling ticket with no plan?

## Question

Raised by the f79 session (PR #848). The skill's protocol text says a
research or grilling ticket lands its Resolution with no plan. The push
guards recognise a ticket only through its plan file
`docs/plans/<date>-<slug>.md` with the `ticket:` key. If the guards also
refuse the push of such a ticket, a research or grilling session has no way
to push its Resolution, which is a gap f79 did not touch.

## Look at

- The skill's `### The ticket protocol` text the launch brief points at.
- The push guards that read the `ticket:` key from a plan (the greengate or
  relais hook that recognises a ticket), and what they do when a push has no
  plan commit.

## Answer looks like

A written finding: a research or grilling ticket's push either goes through
with no plan, or is refused. If refused, a ticket for the fix (the guard
accepts a no-plan Resolution push, or the protocol text names a plan for
those tickets too), filed here with its own answer. If it goes through, the
protocol text is confirmed and this ticket closes with that as its
Resolution.

## Resolution

gist: no guard refuses a research or grilling ticket's Resolution push with no plan, so the protocol text holds and nothing needs fixing.

Read in greenbelay (the push guards live there, not in relais):

- `push-preview` (`preview.rs`, `push_preview.rs`): `needs_preview` asks
  `carries_ui` first; a push that changes only `docs/programmes/...` files has
  no interface path, so `standing` is `NoUi` and the rule stays silent ("no
  interface change"). The `ticket:`-from-plan lookup (`programme_of`,
  `missing_ticket_plan`) is reached only on the path of an interface change,
  so a missing plan blocks a UI push only.
- `implementation-review`: fires on "a push of a branch that carries a plan"
  (`docs/rules.md`). A research branch carries no plan, so it requires no
  review record.

Evidence from relais history: ticket-file-only PRs from `prog/follow-ups/*`
branches with no `docs/plans/` file merged through the same guards, for
example #1030 (f144), #1024 (f143), #999 (f126), #991 (f123) and #989 (f110).

So the protocol text stands: a research or grilling ticket lands its
Resolution with no plan. A UI change is the one case where a missing plan
refuses, and the launch brief and the drive already tell that session to add
the plan (f80). No fix ticket is filed.
