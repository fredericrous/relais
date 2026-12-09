+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# programme next --claim skips a ticket with a live owner

## Question

Filed from the relais inbox (2026-11-24, session a8957506; greenbelay t02, f107). `relais programme next --claim` should consult `greenbelay board --json` (`worktrees[].owner`, state live or cleared) before it reserves a ticket, so that a live owner on a non-`prog/` branch is not handed over.

## Look at

- relais `programme next`.
- `greenbelay board --json`'s owner fields.

## Answer looks like

next skips a ticket whose worktree has a live owner, with a test, and falls back to today's rule without greenbelay.

## Resolution

gist: superseded, no change: `next --claim` no longer reserves anything, and `claim` already refuses a ticket that a plan on another branch names (ADR-0091); board owners carry no ticket key.

The inbox line (2026-11-24) asked `next --claim` to read the board's
`worktrees[].owner` before it reserved a ticket. Since then:

- `next --claim` is deprecated and reserves nothing: it prints one warning
  and lists the drive (`cli/programme.rs`, `next_command`). The driver now
  reserves each ticket with `relais programme claim`.
- Unless it is run with `--steal`, the ticket's own branch exists, or this
  session already holds the claim, `claim` asks `greenbelay board --repo
  <r>… --ticket <key> --json` once before it takes a ticket (`plan_holder`,
  ADR-0091). An active or done plan on an unmerged branch that is not the
  ticket's own `prog/<slug>/<id>`, and whose `ticket:` names the key, makes
  `claim` exit 3 with an `is held by` line. That covers a session on a
  non-`prog/` branch whose plan names the ticket, which a worktree-task
  plan always does (`ticket:` front matter). When greenbelay is absent, too
  old, slow or unreadable, `claim` prints one line and goes on under
  today's rule.
- The board's `owner` gives no safe key to skip on. Its `name` is the
  session's SendMessage name, free text (greenbelay t02, `owner claim
  --name`). Matching `<slug>/<id>` against it would hold a ticket on a
  naming coincidence. The ticket owner records (`greenbelay owner show
  --ticket`) mirror the observed `relais programme claim`, so they name
  the driver rather than the session the claim was handed to. On
  2026-12-09 this ticket's own record read driver `ad0edb32` while this
  session held the claim, so reading them would refuse a ticket session
  its own refresh. Also, `board --ticket` keeps only entries whose plans
  name the key, so an owner-only worktree never reaches `claim`. The
  greenbelay t02 Resolution records the same limit: a ticket worked on a
  feature branch with no ticket record is not found.

Tests: `tests/programme_claims.rs`:
`a_plan_on_another_branch_holds_the_ticket_and_claim_exits_3_with_the_holder_line`,
`a_pointer_with_the_same_plan_id_is_exempt_and_another_plan_id_holds`,
`the_sessions_own_worktree_and_its_own_claim_are_never_a_holder`,
`an_empty_board_lets_the_claim_through_and_steal_never_asks`,
`a_board_that_cannot_answer_prints_one_line_and_the_claim_goes_on`,
`entries_without_a_tickets_field_are_not_an_answer` and
`a_bad_board_timeout_warns_and_a_slow_board_is_stopped_at_the_deadline_with_no_orphan`.
Re-run on origin/main a5d16dad5 (2026-12-09): `cargo test -p relais --test
programme_claims -- board holder plan_on`, 8 passed. Five of those are the
board tests above; the other three are paused-map tests whose names hold
"holder".

Left open: a worktree with a live owner on a non-`prog/` branch and no plan
naming the ticket is not refused. Closing it needs a ticket key on
greenbelay's owner record that `board --ticket` also matches, which is a
greenbelay change. It is reported to the driver as a follow-up, to be filed
in greenbelay's follow-ups map.
