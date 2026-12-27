+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A held ticket names its reason and stops bouncing

## Question

Filed 2026-12-26 by the person (high priority), from a review of the
multi-agent design-pattern article (MachineLearningMastery, 2026-12-24). Its
symptom table: when "agents repeatedly pass control back and forth", the cause
is "no limit on handoffs or no clear owner of control", and the fix is to "set a
maximum number of handoffs and track which agent currently owns control".
relais tracks the owner (the claim). Nothing caps a cycle of a hold followed by
a relaunch, and the hold's reason is not recorded.

Measured 2026-12-26 in `~/.local/state/relais/orchestrator/events.jsonl`
(2026-12-08 to 2026-12-26):

- 303 `ticket_held` events. 297 carry no `reason` field: 211 have only
  `at,event,kind,programme,ticket,title` and 86 add `pushed`. The 6 with a
  reason are all `HELD dirty worktree …`.
- 258 tickets were held: 222 once, 28 twice, 7 three times and 1 four times
  (`arch-dep-checks/t14-relais-ports-build`).
- A hold's reason cannot be told apart from a loop: a real blocker (a secret,
  sudo, a physical step) and a relaunch that fails the same way look the same.

Two changes:

1. **The reason rides on the event.** `ticket_held` carries the session's
   `HELD <reason>` text (truncated, secrets scrubbed as for other event text)
   and a reason class (`secret`, `sudo`, `physical`, `rework`, `budget`,
   `push-refused`, `dirty`, `other`), so the digest counts holds by class.
2. **A cap on holds.** At the Nth hold of one ticket (proposed N = 3, counted
   from its events), the drive stops relaunching it. It pages the person once
   with the reasons of every hold (`ticket_bounced`) and waits for a hand
   `relaunch`. A hold that names an outside cause stays out of the count
   ([hollow-pillow](hollow-pillow-a-held-ticket-clears-or-surfaces-when-its-cause.md)'s
   `held_on`).

## Look at

- Where the drive appends `ticket_held` and where it reads a session's
  `HELD` line.
- [hollow-pillow](hollow-pillow-a-held-ticket-clears-or-surfaces-when-its-cause.md)
  (live on 2026-12-26: hold expiry and named causes): share its reason field
  rather than adding a second one.
- [t45](../fleet-orchestrator/t45-transient-held-comes-back.md) (transient
  holds come back): its relaunches count toward the cap or are exempt; decide
  which.

## Answer looks like

A merged relais PR in which every new `ticket_held` has a reason and a class,
the Nth hold pages `ticket_bounced` and is not relaunched automatically, with a
test for each, and the digest line counting holds by class.

## Resolution

gist: every `ticket_held` carries a scrubbed `reason` and a `class` the digest counts, and a ticket's third counted hold pages `ticket_bounced` once and is not relaunched until `rearm --held` or `--rerun`.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/quaint-candle-a-held-ticket-names-its-reason-and-stops-bouncin.md

Plan: `docs/plans/2026-12-27-held-ticket-names-its-reason.md`.

- Holds are counted per launch in the programme's `events.json`, not by
  reading `events.jsonl`: the log is shared between repositories and its old
  lines carry no repository key.
- Not counted: stranded branches, the dirty-worktree line, a session's own
  `HELD wait:`, a ticket held on a still-open `held_on` cause, a size handoff,
  and a launch judged before this change.
- t45's re-runs of a judgement run are exempt: they are no new hold. A session
  one of them relaunches, which then ends held, counts.
- The hollow-pillow link is `held_on` itself: no second reason field was
  needed on the ticket, the reason rides the event.
