+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# size-tree gate warned on the closed-stderr push and nothing explains it

## Question

Filed from the leftovers of [sour-snail](sour-snail-stranded-and-reclaim-notes-survive-a-closed-stde.md) (greenlift PR #1853, merged as 9bb142b2c8). Its push ran the `pre-push-greenspotter-size-tree` gate, which failed in warn-only mode, and the session's search of the gate's output for the changed file names matched nothing. Nobody has read the gate's output for its cause. Why does the gate warn on this push, and is the warning a real size problem in the changed files or a false positive of the gate?

## Look at

- The gate's output from the push of 9bb142b2c8's branch (the `greengate` push hook log) and the `pre-push-greenspotter-size-tree` configuration in the greenlift repository.
- The changed files of PR #1853, to compare the gate's file list with them.

## Answer looks like

A reason for the warning is named from the gate's output: either a size breach in one of the changed files, with the file and its measure, or a false positive, with the rule that misfires. If it is a breach, the answer names the file for a follow-up. If it is a false positive, the answer names the gate rule to fix.

## Resolution

gist: a real size breach, but in none of PR #1853's files: `greenspotter size --tree` reads the whole tree and fails on two unwaived package groups already on main, `migrate` (2201 lines) and `actor_denials` (323 lines), limit 300.

Read 2027-01-01 with greenspotter 0.25.0. No code changed.

- **What the push recorded.** The session's `greengate land` of `5220451d35` (the PR's merged head) printed only `gate pre-push-greenspotter-size-tree did not pass (failed)`. The gate had already run on that tree, so the land did not repeat its findings. No log of the original gate output was found, so the findings below come from running the gate's command again on the same commits.
- **The gate.** `greengate.conf` runs `greenspotter size --tree` at pre-push with severity `warn`. It reads the whole committed tree, not the changed files. That is by design ([f88](../follow-ups/f88-size-tree-gate-on-untouched-files.md)).
- **Its output on `5220451d35`, base `4cae36825c`: exit 1.**
  - `crates/greenlift/src/migrate/mod.rs:1 group migrate 2201 lines (limit 300)`
  - `crates/greenlift/src/actor_denials.rs:1 group actor_denials 323 lines (limit 300)`
  - `warn: shell directory scripts: 869 lines (>= 800)`. This is a warning line; a shell directory fails the gate only when it was under the limit at the merge-base, and this one was not.
- **Not caused by the PR.** The base `4cae36825c` alone gives the same three findings and exit 1, as do the branch's first pushed head `786b80fb48`, its base `52d1a66e83`, and origin/main at `f7cc2727db`. Files over 1000 lines: 37 on both the PR head and its base, so the file ratchet holds.
- **Compared with PR #1853's files.** It changed `disk_floor.rs`, `programme.rs`, `drive/pass.rs`, `reclaim.rs`, `stranded.rs`, `stranded/repository.rs`, three test files and docs. None is in a flagged group or in `scripts/`, which is why the session's search for their names matched nothing.
- **Not a false positive.** Both groups are over the limit and neither has a `holds-until:` waiver, so no gate rule needs a fix. Until they are split or waived, every push that runs this gate warns the same way.
- **Follow-up.** The open [avian-hawk](../follow-ups/avian-hawk-size-warnings-on-migrate-and-actor-denials-and-s.md) already covers all three findings, with [obtuse-gull](../follow-ups/obtuse-gull-actor-denials-over-size-tree-limit.md) on `actor_denials.rs` and [neat-geyser](../follow-ups/neat-geyser-scripts-directory-over-the-size-tree-shell-limit.md) on `scripts/`. Nothing new to file.
