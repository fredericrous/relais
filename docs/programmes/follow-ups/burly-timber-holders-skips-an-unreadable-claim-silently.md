+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# holders skips an unreadable claim silently

## Question

From decisions vertical-slices ample-flame-reap-the-slice-shape-worktree-once-its-claim-is
(closed 2026-12-29, decisions PR 1216), filed by its fold. During that session,
`relais programme holders` skipped an entry it could not read, a claim file or
programme directory: `follow-ups/f06-land-version-split-with-hook`. It said
nothing about the skip in its answer. A holders listing that drops an entry
can report that no claim is held while one is, and a session then reaps a
worktree on that answer. Find out why the entry is unreadable. Then make
`holders` name every entry it skips, and say that its answer is partial.

The entry on the host is
`~/.local/state/relais/claims/b57bddad78f3/follow-ups/f06-land-version-split-with-hook.toml`,
written 2026-11-22 (mode 0600). Its keys are `session`, `kind = "handoff"`,
`claimed_at`, `refreshed_at`, and `repo = "/Users/fredericrous/Developer/Perso/amont"`.
The ticket `f06-land-version-split-with-hook` is in greengate's follow-ups map,
not amont's, so the `repo` key may not match the claim directory.

## Look at

- The code that reads claims for `relais programme holders`: what it does when
  a file does not parse, has a key missing, or names a `repo` that does not
  match its directory.
- The claim file above: whether it is stale, and whether any session still
  holds it.

## Answer looks like

`relais programme holders` prints each entry it skips and why, or exits
non-zero. A test feeds it a malformed claim and checks that the skip is
reported. The stale f06 claim is either cleared or explained.
