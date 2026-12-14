+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Files a task writes through Bash are recorded in its files

## Question

A task's `files_json` records only the files its Edit and Write calls touch.
A file written through Bash (`python3`, `sed -i`, heredocs) is not recorded,
so a later `git checkout -- <path>` or `git revert` of that file finds no
overlap and the revert row misses. t13 found 7 of 14 new `revert` rows
naming files the task never recorded editing; several of their commands
wrote the reverted files through Bash (inferred from the commands, not
proven row by row). Should the hooks record Bash-written paths in
`files_json`, and if so, how do they get them without parsing every
command?

## Look at

- t13's Resolution: the 7 rows `ec8ab606`, `33da11eb` (x2), `20361a81`,
  `15263c97`, `85149a0f`, `ebead877`, and their commands.
- The plugin hooks that record Edit and Write into `files_json` (the
  `claude-plugin/hooks` routing hooks) and the t10 revert path resolution.
- Gate 4's missed-failure bound (t01, t02): a file-overlap miss that cannot
  see Bash-written files understates misses.

## Answer looks like

One rule, decided before gate 4 reads `files_json`:
- record Bash-written paths from the command's redirections and in-place
  edits where they are unambiguous, and count the rest as unknown; or
- leave `files_json` as Edit and Write only, and state in t02's miss query
  that Bash-written edits are not seen.

Either way, a count over revert rows written after the plugin carrying the
rule is installed: how many still miss, against t13's 7 of 14 (counted from
the 2026-12-03T22:30Z cutoff).

## Resolution

gist: record the paths a succeeded Bash command plainly writes (redirections, `tee`, `touch`, `sed -i`, `cp`/`mv` destination) in `files_json`; everything else stays unknown.

The rule, decided before gate 4 reads `files_json` (plan
`docs/plans/2026-12-14-bash-written-files.md`, panel of 4): the plugin's
`bashWrittenPaths` reads the command, cuts heredocs outside quotes, follows
`cd` and `( … )`, and adds absolute paths to the task's files (and open
correction windows) exactly as an Edit's `file_path` is. Skipped: any word
with `$`, a backtick, `~` or a glob, `/dev/*`, a directory destination
(`cp a dir/`, `-t`), the `mv` source, a `-i.bak` backup. Capped at 64 Bash
paths per task, deduped against Edit files. Interpreter code (`python3 -c`),
formatters, `perl -i` and scripts are not read: the task keeps `maybeWrote`,
so it labels `unknown`, never `answered` (extraction never clears it). Only a
call that succeeded records (not `deny`, `isError`, `run_in_background`); a
segment after `&&`/`||` that did not run may over-record, which is accepted.
It sets neither `hasEdit` nor `editedSinceCheck` and triggers no scope
growth.

t02's miss query therefore sees Bash-written files from the plugin carrying
this rule on; rows before it keep the old blindness. Known misses that stay:
`mv` sources, interpreter writes, `cp a dir` (a directory, never matches).

**Count after install: not measurable yet.** The plugin carrying the rule
is not released or installed. The count is filed as
[t16](t16-bash-files-live-count.md), due 2026-12-28: how many `revert` rows
written after the install still name unrecorded files, against 7 of 14.
