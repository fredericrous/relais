+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A hand-over past its deadline writes no row

## Question

A hand-over that hits its deadline can still write the claim row afterwards,
which leaves the ticket tied to a session that never ran, with no warning and
no test. Make a hand-over past its deadline write nothing (or undo its write)
and say so. Needed before any node goes `shared_state = "external"`.

Filed by the fold of homey-quill (PR #1491), from its leftovers (second implementation-review round).

## Look at

- `crates/greenlift/src/cli/programme/hold.rs`: `hand_over_shared`.

## Answer looks like

A test where the hand-over's deadline passes before the row write: no row
names the unstarted session, and the pass prints a warning.

## Resolution

gist: A hand-over past its deadline is withdrawn, so no row names the unstarted session; when the primary does not answer the withdrawal either, the launch's warning says the row may still name it.

The launch that stops waiting raises a flag the call reads before it releases the driver's lease,
claims for the session and writes the row, then withdraws:
it claims the ticket again for the same session, which raises the epoch and makes a write
already sent stale, clears the row if it names the session, and releases. One
`was abandoned` warning says what is left: a failed release, that the hold lasts until it
expires; a withdrawal that failed or had no answer, that the row may still name the session
until this node starts the ticket again.

- Code: `Abandon` and `withdraw` in `crates/greenlift/src/shared_state/tick.rs`,
  `hand_over_shared` in `crates/greenlift/src/cli/programme/hold.rs`.
- Tests: the `abandoned_…` tests of `hold.rs` block the call at each step, before the row write included.
- Plan: [2026-12-27-late-hand-over-writes-nothing](../../plans/2026-12-27-late-hand-over-writes-nothing.md).

decided-by: agent (ADR-0080): withdraw with a fresh claim, not with a clear under the late write's own epoch;
reopen: set status = "open" in docs/programmes/fleet-orchestrator/fine-armor-a-hand-over-past-its-deadline-writes-no-row.md.
