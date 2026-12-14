+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Check that a push adding lines to an over-limit file still fails

## Question

Filed from f88's Resolution (PR #868, 2026-12-12). f88 states that a push
which adds lines to an over-limit file still fails, through the 33-file
ratchet and the `size --staged` growth check. Its session did not run that
case. Does it fail as stated, and with what output?

## Look at

- f88's Resolution, and the ratchet and staged-growth checks of the
  `greenspotter-size-tree` gate in the greengate config
- In a throwaway worktree from origin/main, add a line to one of the 13
  waived files and run the gate's push path

## Answer looks like

A Resolution that shows the push red on that growth, with the command and
its output; or a finding that the growth passes, with the gate change or
waiver it needs filed in the repository that owns the gate.

## Resolution

gist: growth in an over-limit file is reported red by both size gates, but neither blocks a push — they are `warn` by ADR-0089, so "still fails" holds as a red report, not as a refusal.

Probed 2026-12-14 in a throwaway worktree from origin/main 6e630b188
(greenspotter 0.22.1); the probe branch was reset and nothing was pushed.

- **Staged growth, unwaived file.** 250 lines added to
  `crates/greenlift-admission/src/admission/native.rs`, `greenspotter size
  --staged` exits 1: `native.rs:1 growth +1017 lines in 30 d (limit 200)` and
  `waive: add // holds-until: … on line 1`. In `git commit` it prints `✗
  greenspotter-size failed`, then `1 check(s) reported a problem but are set
  to warn: pre-commit-greenspotter-size`, and the commit lands (rc 0).
- **Staged growth, waived file.** 250 lines added to `cli/mod.rs` (line 1
  `holds-until: 2027-01-06`): no output, exit 0. The waiver mutes growth until
  its date, as documented.
- **Tree ratchet.** The same commit, `greenspotter size --tree` and `greengate
  run pre-push-greenspotter-size-tree`: `files over 1000 lines: 33 at HEAD, 32
  at the merge-base: the count rose`, listing every file over the ceiling,
  `greenspotter-size-tree failed, runner exit 1`. The gate is `warn` in
  `greengate.conf:111`, so it is red but does not stop the push by itself.
- **Limit of the ratchet.** It counts files over the ceiling: it catches growth
  only for a file that crosses 1000 lines (here, production lines — tests
  excluded). Lines added to a file already over the ceiling leave the count
  unchanged, so only `--staged` growth (200 lines in 30 days, waivable) sees
  them.
- No gate change is filed: warn-only is the decided signal (ADR-0089), and
  raising it to blocking is a design change for the person.
