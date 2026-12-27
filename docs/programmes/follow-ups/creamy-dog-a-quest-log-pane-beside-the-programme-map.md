+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["quaint-candle-a-held-ticket-names-its-reason-and-stops-bouncin", "grey-grouse-programme-views-share-one-view-crate"]
repos = ["relais"]
+++
# A quest log pane beside the programme map

## Question

Filed 2026-12-27 by the person. The map (`relais programme graph`) shows what
blocks what. It does not show what can be acted on now or why a ticket is
stuck: on homelab `agents-many-nodes`, 19 open tickets sit among 295 closed.
The 2026-12-26 map readability plan
(`docs/plans/2026-12-26-programme-map-quick-readability-fixes.md`) kept a
"quest log" view as a separate, later decision; this ticket is that decision.

The quest log is its own command, in its own crate, and depends on the shared
view crate from [grey-grouse](grey-grouse-programme-views-share-one-view-crate.md),
never on the map. herdr shows it in a pane beside the map, so the person can
see both at once.

Decided by the person on 2026-12-27 (the plan carries these, no question left):

1. **What it lists:** working (with the session's age), ready, held with its
   reason class and text from
   [quaint-candle](quaint-candle-a-held-ticket-names-its-reason-and-stops-bouncin.md),
   due tickets with their date, and tickets closed recently. The plan picks the
   "recently" window (proposed: the last 24 hours) and the section order.
2. **Names:** the command is `relais programme quests`, the crate
   `greenlift-questlog`.
3. **herdr:** the programme tab opens the quest log pane automatically, next
   to the map (beside `MAP_COMMAND` in
   `crates/greenlift-programme/src/programme/herdr.rs`).

## Look at

- The plan's non-goals and decision log: "No quest-log/status view", "No
  'held because…' reason in the panel: `GraphTicket` carries no cause".
- [f269](f269-stranded-tickets-view.md) (held tickets with an open PR, their
  checks and hold reason): the same rows, possibly the same view; settle whether
  f269 closes as this ticket or stays a `--json` listing it reads.
- [hollow-pillow](hollow-pillow-a-held-ticket-clears-or-surfaces-when-its-cause.md):
  `held_on`, the named outside cause of a hold.

## Answer looks like

A merged relais PR that adds the quest log command in its own crate on the
shared view crate. It has `--once` and `--ascii` like the map and golden frames
on a fixture with one working, one ready and one held ticket with a reason.
A live check in a herdr pane beside the map, on homelab `agents-many-nodes`,
is recorded in the plan's Outcome.
