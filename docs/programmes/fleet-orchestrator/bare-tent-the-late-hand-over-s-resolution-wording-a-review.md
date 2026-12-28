+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# the late hand-over's Resolution wording: a review point kept

## Question

The implementation review of PR #1543 (greenharness/greenlift) approved with
changes. The session fixed its findings except one low wording point in the
late hand-over's Resolution, which it kept on purpose. The point is not named in
its report. Read the PR's implementation review, find that wording point, and
decide: fix the Resolution's wording, or record why it stays.

## Look at

- The implementation review of greenharness/greenlift PR #1543.
- The Resolution in `docs/programmes/fleet-orchestrator/fine-armor-a-hand-over-past-its-deadline-writes-no-row.md`.

## Answer looks like

The point is named. Either the Resolution's wording is corrected, or the ticket
records why the wording stays, with the reason.

## Resolution

gist: The kept point was "a flag the call reads before each change it makes"; the Resolution now names the three changes the flag guards.

The point is finding 1 of the last implementation review of PR #1543
(round "Confirming implementation review delta", low): the sentence overstates
the checks, because `hand_over` calls `lease_of` before its first check, and
`lease_of` resumes the driver's lease, which makes a lapsed hold live again
(`crates/greenlift/src/shared_state/tick.rs:267-290`, `:383-384`). That resume
is a change the flag does not guard. The review's suggested text is exact for
the code: the flag is read before the driver's release (`:384`), before the
session's claim (`:388`), and before the row write (`:427`), plus once after
the write to give the late lease back (`:395`).

The wording is corrected in
[fine-armor](fine-armor-a-hand-over-past-its-deadline-writes-no-row.md): "a flag
the call reads before it releases the driver's lease, claims for the session and
writes the row". Only the wording changes; the code is as PR #1543 merged it.

decided-by: agent (ADR-0080): fix the wording rather than keep it, since the review's text matches the code and costs one line;
reopen: set status = "open" in docs/programmes/fleet-orchestrator/bare-tent-the-late-hand-over-s-resolution-wording-a-review.md.
