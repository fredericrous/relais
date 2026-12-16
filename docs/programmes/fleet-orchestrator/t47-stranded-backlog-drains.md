+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t45-transient-held-comes-back", "t46-stranded-in-flight-becomes-event"]
repos = ["relais"]
+++
# The stranded backlog of 2026-12-14 drains

## Question

Once [t45](t45-transient-held-comes-back.md) and
[t46](t46-stranded-in-flight-becomes-event.md) are released and installed,
does the backlog found on 2026-12-14 drain on its own? That backlog is 71
open tickets that had a `ticket_held` line, plus 8 in-flight tickets that
never had an event.

What is left must be only holds that are the person's, each of them paged. A
backlog that does not drain is a defect in t45 or t46. File it as a ticket
here and do not clear the backlog by hand.

## Look at

- `~/.local/state/relais/orchestrator/events.jsonl` (`ticket_held`,
  `session_given_up`) and `notify.json` (`offset`, `paged`).
- The two scans in t45's and t46's Questions.
- The install step in this map's Handoff. The installed relais was 0.110.0 on
  2026-12-14, so the drain cannot start before a release that holds t45 and
  t46 is installed. That step is the person's. When the installed version
  lacks them, hold with that reason.

## Answer looks like

The Resolution gives, for each of the 79 tickets, whether it is closed,
relaunched or held for the person, with the hold's reason, and the count of
open, unattended in-flight tickets that t46's scan now reports. That count
must be zero, or every ticket left must be a paged person hold. It also
states whether the notifier's backlog went out once the webhook existed
(t19), and how many pages that was in one burst.

## Handoff

held: installed relais is 0.112.0, which has neither t45 nor t46. Tags v0.113.0 and v0.114.0 hold both (cb0dd2a06, bb062039a); the person installs one, then t47 can drain the backlog.
