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
