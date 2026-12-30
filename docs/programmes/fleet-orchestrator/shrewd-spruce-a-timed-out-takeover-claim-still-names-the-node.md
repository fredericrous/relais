+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a timed-out takeover claim still names the node it took from

## Question

From rural-nectar (greenlift PR #1685), filed by its fold.
If the `programme claim` call times out after the primary granted the takeover,
the drive starts the ticket but nothing says which node and session it was taken
from: the `taken over from` line rural-nectar restored is lost.

## Look at

- rural-nectar's Resolution and `a_takeover_says_the_node_and_session_it_took_the_ticket_from`.
- The claim's timeout path in the drive.

## Answer looks like

A takeover whose claim answer was lost still records its previous holder (read
back from the primary, or said unknown), with a test that fails without the change.

## Handoff

2026-12-30. Held on a budget, not on the work.

- Plan: `docs/plans/2026-12-30-lost-takeover-claim-names-node.md`, panel done.
- Implementation: committed with this note, from relais run
  `run-663dc2239c65c-343c` (`budget_exhausted`: wall clock, spent queued for a
  host slot). Its last `pre-commit-cargo-test` log names no failed test.
- First attempt's one failure:
  `closing_the_terminal_ends_the_viewer_within_a_second`
  (`crates/greenlift/tests/programme_graph_tty.rs`), a 1 s real-time wait this
  change does not touch.
- Next: verify (F2, including the first test failing without the change), fill
  the plan's Verification, write the Resolution and close this ticket, run the
  implementation review and profiles backend, lang:rust, unix, then land.
