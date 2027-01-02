+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# run the backend and lang:rust code reviews on the refused-report code merged in PR 1894

## Question

The steely-cocoon fix (greenlift PR #1894, merged as ffb4a45a6b) was checked
only by the implementation review of its plan. Its code has not had the
`backend` and `lang:rust` code-review profiles: the review brief read the
profiles as not declared, because the plan's `## Code review` line lacked its
repository prefix (peachy-onion corrected it on the plan, PR #1947). Run both
profile reviews on the merged code and report their findings.

## Look at

- greenlift `crates/greenlift/src/cli/programme/drive/fleet.rs`:
  `Pass::holds_local_branch` and `say_refused`.
- `docs/plans/2027-01-01-refused-report-local-branch.md` in this repository, and
  the steely-cocoon ticket it landed.

## Answer looks like

Both profile reviews run on the merged code, and each finding is either fixed
under its own ticket or filed.
