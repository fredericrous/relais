+++
type = "task"
mode = "afk"
status = "open"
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
