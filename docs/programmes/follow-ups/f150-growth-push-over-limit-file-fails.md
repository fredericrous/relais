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

gist: f88's claim holds only in part — growth that takes a file over 1000 lines is reported red by both size gates, but growth in an over-limit waived file (every one on main) is silent on both, and neither gate blocks a push (ADR-0089: warn, never deny).

Probed 2026-12-14 in a throwaway worktree from origin/main 6e630b188
(greenspotter 0.22.1); the probe branch was reset and nothing was pushed.

- **Every file over 1000 production lines on main carries a waiver.**
  `size --tree` lists 32 files over the ceiling and each has `holds-until:`
  in its leading comment lines, so the ticket's case (growth in an over-limit
  file) is a waived file.
- **Growth in a waived over-limit file: silent.** 250 lines added to
  `crates/relais/src/cli/mod.rs` (line 1 `holds-until: 2027-01-06`):
  `greenspotter size --staged` prints nothing, exit 0. The count does not move,
  so the ratchet is silent too. With the waiver line removed and the same 250
  lines added, `--staged` prints `cli/mod.rs:1 growth +1079 lines in 30 d
  (limit 200)`: the waiver alone mutes it. f88's "a push that adds lines to an
  over-limit file still fails" is wrong for these files.
- **Growth that crosses the ceiling: red on both.** 250 lines added to
  `crates/greenlift-admission/src/admission/native.rs`, about 750 production
  lines before (tests excluded), over 1000 after. `size --staged` exits 1:
  `native.rs:1 growth +1017 lines in 30 d (limit 200)`. `greengate run
  pre-push-greenspotter-size-tree` ends `greenspotter-size-tree failed, runner
  exit 1` after `files over 1000 lines: 33 at HEAD, 32 at the merge-base: the
  count rose`.
- **Neither gate blocks.** Both are `warn` (`greengate.conf:110-111`). The
  commit printed `1 check(s) reported a problem but are set to warn:
  pre-commit-greenspotter-size` and landed (rc 0).
- **Not probed: growth in an unwaived over-limit file.** None exists on main.
  From the `--staged` rule it would be red on `--staged` and silent on the
  ratchet (count unchanged); that row is inferred.
- No gate change or waiver is filed. The silence comes from the waiver, which
  ADR-0089 decides, and that answers the "growth passes" branch: renewing or
  splitting the waived files is f149 and the relais-modularise programme.
  Making the signals blocking is a design change of ADR-0089, the person's call.
