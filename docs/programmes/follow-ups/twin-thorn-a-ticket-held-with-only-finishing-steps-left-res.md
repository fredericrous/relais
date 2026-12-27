+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
blocked_by = ["svelte-dingo-a-ticket-whose-session-ended-without-merging-is"]
repos = ["relais"]
+++
# A ticket held with only finishing steps left restarts on its own

## Question

Three ticket sessions stopped HELD with their change committed and pushed and
only mechanical steps left, and each waited for a hand relaunch:

- starry-garden (`9f78a9ab`, 2026-12-26): run `budget_exhausted`, candidate
  pushed at `99095065`; leftovers were review findings, one test, the checks,
  the Resolution and the PR. Relaunched by hand, DONE #1501.
- wooden-sled (`95979882`, 2026-12-27): run `budget_exhausted (wall_clock)`,
  pushed at `f09d337f0`, review findings open. Relaunched by hand, DONE #1521.
- alpine-ridge (`576ed16e`, 2026-12-27): run failed on a test outside its
  diff, pushed at `8b40dd087e`, no PR.

None needed the person. Their reports end `HELD <run> ended <state>; …
pushed … no PR` and list `hold:` leftovers that are the ticket's own steps.

svelte-dingo makes such a ticket salvage. This ticket asks what the restarted
session is told: should the launch carry the previous session's report (its
`hold:` lines, the pushed sha, the run that stopped), so the new session
resumes from the branch instead of starting the ticket again? And should a
ticket that stops HELD this way N times in a row go to the person instead?

## Look at

- The launch prompt (`relais programme launch`) and the `resume` field of
  `<session>.launch.json`.
- The three launch records under `~/.local/state/relais/launches/`.
- The worktree-task Handoff's mid-phase `## Handoff` section, which a
  resumed session already reads.

## Answer looks like

A decision on what a restart after a HELD carries and when it gives up, and a
test: a ticket whose last report was `HELD` with only `hold:` steps of its own
is relaunched with that report in its prompt; after N such ends in a row it
is held for the person with the reports listed.
