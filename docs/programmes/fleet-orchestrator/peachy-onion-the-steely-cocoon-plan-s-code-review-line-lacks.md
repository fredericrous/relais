+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# the steely-cocoon plan's Code review line lacks a repository prefix

## Question

The plan that steely-cocoon landed for greenlift PR #1894 has a `## Code review`
line without a repository prefix, so the implementation-review brief read the
profiles as not declared. Correct the line to `- relais: backend, lang:rust`,
then check that a rerun of the brief reads them as declared.

## Look at

- The plan under `docs/plans/` whose front matter names
  `ticket: relais:fleet-orchestrator/steely-cocoon-...`, and its `## Code review` section.
- The code-review profile rule in the worktree-task skill (how a prefixed line is read).

## Answer looks like

The plan's `## Code review` line carries the repository prefix, the change is
merged on green, and the review brief reads the declared profiles.

## Resolution

gist: the steely-cocoon plan's Code review line reads `- relais: backend, lang:rust`, and the review brief declares both profiles

`docs/plans/2027-01-01-refused-report-local-branch.md` now carries the
repository prefix. `greenbelay review-brief` was run on a scratch worktree of
the PR #1894 head, with `--base ffb4a45a6b^1`: the old line printed
`Declared code review for relais: not declared`, the corrected line printed
`Declared code review for relais: backend, lang:rust`. No profile review was
launched for the already merged change.
