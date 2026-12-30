+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the origin-read plan's test notes read resolved; the feature file states path escaping and when no command is offered

- `docs/plans/2026-12-29-origin-read-review-nits.md`: the backend and tui notes
  on the `git failed in` prefix say PR #1668 resolved them; the backend note names the test,
  `the_git_error_prefix_escapes_control_characters`.
- `features/work-programme-tickets.md`: a Rule after the one on the `drive`
  line covers the messages about origin reads that were cut or refused. It was written from
  `shown_path`, `command_target` and `inherited_detail` in `load/origins.rs`.
  It leaves out the `could not read the origin of` line of an origin read that
  failed, which still prints its path unescaped; that is
  [stern-stork](../follow-ups/stern-stork-origin-exit-failure-message-escapes-control-char.md).
