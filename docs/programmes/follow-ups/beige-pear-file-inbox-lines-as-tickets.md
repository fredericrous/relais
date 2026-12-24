+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# file inbox lines as tickets

## Question

Add `relais programme file-inbox`: read `<git-common-dir>/greenharness/inbox.md`, file each line through `new-ticket` in a worktree from origin/main, commit, open one PR, and remove a line only after its commit exists. Exit 23 from the forge keeps the line.

Asked by the session that queued 147 inbox lines across 15 repositories while the allocator was not released.

## Look at

`crates/relais/src/cli/programme/new_ticket.rs`; worktree-task Handoff inbox filing

## Answer looks like

A merged `file-inbox` verb with tests; one PR per repository filing its inbox. The verb is idempotent: a second run over the same inbox files nothing new, and a kill between a line's commit and its removal is a test. A run claims the inbox atomically (renames it to a claimed file, or locks it) so two sessions sharing one `<git-common-dir>` cannot file a line twice. `-n/--dry-run` lists what would be filed and changes nothing; it never prompts, on a terminal or off one; it prints one line per filed ticket, and each kept line with its reason; a partly filed inbox exits non-zero with a documented code. It lives in its own module and reserves through the allocator's public function, never `new_ticket`'s internals. A run first resumes a claimed file left by an earlier run. A line counts as filed when its stem is on a branch or main, or a reservation for it is open; that is the dedupe key. Kept lines are appended back, never overwritten. Filed lines go to stdout and reasons to stderr; `--json` prints one object per line. A partly filed inbox exits with its own named code (for example 25), distinct from 8, 23 and 24. SIGINT exits 130 and names the claimed file, and a rerun resumes it. It is `blocked_by` salty-eagle, or names the public function it calls; it receives the git port, never constructs it. A new verb is additive (minor).

## Handoff

2026-12-24, second session, held again: the fix run run-66359d0244977-11e25 ended
`blocked (admission_wait_exhausted)` after 39 min in the host slot queue (load
260). No worker started, so no finding below is fixed. A rebase onto
origin/main b1291175d was clean and changed no patch; it was not kept, so that
the push stays a fast-forward. Next action: rebase, then launch a new `change`
run with the contract `.relais/tasks/35d9af70a43cd398.json` of this worktree (it
covers the findings below, except the two done by hand: the feature delta, a
`cli:relais programme file-inbox` scenario in `features/work-programme-tickets.md`,
and the plan's Verification rows with observed results), then F4b as a Delta.

First session:

2026-12-24, held mid-phase. Branch `prog/follow-ups/beige-pear-file-inbox-lines-as-tickets`
holds the reviewed plan (`docs/plans/2026-12-24-file-inbox.md`) and the
implementation commit `feat(programme): file inbox lines as tickets` (the
candidate of relais run run-66356507456cc-15f17, whose worker hit its wall time;
its verify run run-663575c6a638c-820c ended `blocked (admission_wait_exhausted)`
on a congested host, with no check failed). Pre-commit passed 30 checks; clippy
was deferred to CI by the busy host; the new tests have not run on this tree.

Implementation review of tree 9e658cfe5ccb (all six approve-with-changes);
fix on this branch, then re-run F4b as a Delta:
- implementation-review blocking: Ctrl-C during publish ignored (pass
  `interrupt::flag()` to push and `gh` waits, check `cancel()` after `publish`
  on success and error; also unix#1/#2, rust#3); `port.rs` `query` maps every
  git failure to "none" (return `PortError`, only proven absence is `None`; also
  rust#2, backend#2); `port.rs:112` discards a pipe read error; `tally`,
  `stopped`, `progress` are output parameters (return them).
- high: invalid map front matter counts as open (use `runnable()`; rust#1,
  architect#2); dry-run summary counts no would-file line (tui#1); `no open map`
  hint suggests `--slug` where it does nothing (tui#2); plan Verification rows
  need actual results, including the dry run over real inboxes.
- medium/low: dedupe matches the `# <name>` heading, compare the Question text
  only (backend#1); tests for same-name different text and a non-`gh` remote,
  and a real takeover marker (backend#3); move expiry/classification out of
  `held()` with `today` injected (architect#1); publish failure skips
  `conclude` (tui#3); name already-filed and duplicate lines on stderr (tui#4);
  `rerun:` after forge-kept lines (tui#5); exit tables rows 23/3/130/143 and
  `--help` name file-inbox (unix#3); `eprintln!` panics on closed stderr
  (unix#4); bound pipe joins (backend#4); `holds-until:` on the accepted append
  window (backend#5); `defer_signals` to a neutral module, adapter warning via
  `Talk`, marker-prefix stability note (architect#3-5); `due` as `NaiveDate`,
  `report` variants carry `Wanted`, canonicalize errors (rust#4-6); feature
  delta for `work-programme-tickets` (drift).
