+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a red-main repair starts before bumped tickets

## Question

While main is red, the drive starts only `repairs_main = true` tickets on that
repository, "which goes first" in the words of the programme skill. The code
gives such a ticket the factory tier only, so a bumped ticket on another
repository starts before it. On 2026-12-28 at 02:11 the bumped
[ample-crate](../fleet-orchestrator/ample-crate-the-prune-deletes-in-bounded-batches-when-a-back.md)
(relais-fabric) took the one free host place, and the repair
[pearly-fjord](pearly-fjord-repair-red-main-since-aab9cb9c1-lint-test-window.md)
waited while every relais ticket was stopped. It was then bumped by hand.

Does a repair of a red main rank above bumped tickets (and above resumed ones),
or is the skill's text what changes?

## Look at

- `crates/greenlift/src/cli/programme/drive/queue.rs`: `candidate()`, where
  `repairs_red_main` sets `factory`, and the tier order it feeds.
- The programme skill's "main is red" paragraph.

## Answer looks like

A merged change with a test for the order chosen: with one free place, a bumped
ticket on a green repository and a repair of a red main, the test names which
one starts. The skill's text says the same.
