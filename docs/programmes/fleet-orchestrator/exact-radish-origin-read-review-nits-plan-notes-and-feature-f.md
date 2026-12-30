+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# origin-read-review-nits plan notes and feature file delta

## Question

Two doc fixes after greenlift PR #1668:

- `docs/plans/2026-12-29-origin-read-review-nits.md` still lists the escaped
  `git failed in` prefix test as missing in its older backend and tui notes; PR #1668
  added that test. Mark those notes as resolved.
- The `work-programme-tickets` feature file (around line 218) should say that origin-read
  messages escape checkout paths and offer no command for a path that cannot be copied.

Filed by the fold of sacred-wigwam (greenlift PR #1668) from its leftovers.
