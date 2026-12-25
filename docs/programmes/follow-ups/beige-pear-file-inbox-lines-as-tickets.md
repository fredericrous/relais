+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: `relais programme file-inbox` files each inbox line as a committed ticket on one branch with one pull request; a line leaves the inbox only after its commit exists.

- The verb lives in `crates/relais/src/cli/programme/file_inbox.rs` and
  reserves through `greenlift_programme::programme::ids::reserve`, the public
  function of the allocator. It receives its git port; only
  `file_inbox_command` builds one.
- A line counts as filed when a committed ticket, on the default branch, a
  remote branch or the local inbox branch, holds its text (or its name, for a
  `new-ticket` line). An open reservation alone never removes a line: a rerun
  writes the ticket under this verb's own reservation, and never takes over
  another session's. decided-by: agent (ADR-0080); this is stricter than the
  dedupe key above, which would have dropped a line no ticket holds.
- Exit codes: 0, 1, 2, 3 (another run holds the inbox), 23 (forge unreachable,
  nothing filed), 25 (partly filed), 130 and 143 (a signal; a rerun resumes).
- Plan: [file-inbox](../../plans/2026-12-24-file-inbox.md). The pull requests
  that drain each repository's inbox need a release holding the verb.
