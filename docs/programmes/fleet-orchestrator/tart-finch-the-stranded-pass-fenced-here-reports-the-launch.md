+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# the stranded pass fenced-here reports the launch records it skipped

## Question

From jade-grouse (greenlift PR #1634): the stranded pass's `fenced_here` does not report the launch records it skipped or could not read. Report them.

## Look at

- jade-grouse's Resolution and plan `docs/plans/2026-12-29-lapsed-lease-takeover.md`.

## Answer looks like

The change lands with a test or check that fails without it.

## Resolution

gist: the stranded pass names on stderr each launch record it skipped and a fence marker it could not read

- `fenced_here` says, with `--quiet` too, `skipped launch record <path>: <cause>`,
  once a pass whatever the number of repositories, and `fence marker not read:
  <path>: <cause>`. A launches directory that cannot be read was already said
  (PR #1688). Which branches are held is unchanged.
- Tests that fail without it: `each_skipped_launch_record_is_said_once_a_pass_whatever_quiet_says`
  in `crates/greenlift/tests/programme_stranded.rs`, and two unit tests in
  `crates/greenlift/src/cli/programme/stranded/repository/tests.rs`.
- Plan: `docs/plans/2026-12-30-stranded-says-skipped-launches.md`.
