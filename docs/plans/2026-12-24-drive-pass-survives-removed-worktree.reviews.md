# Full reviews: drive pass survives a removed worktree

Plan: [2026-12-24-drive-pass-survives-removed-worktree.md](2026-12-24-drive-pass-survives-removed-worktree.md)

## Round 1
- backend: approve-with-changes (73k tokens, 125 s). 1 high: a relative `docs/programmes/<slug>` gives git an empty cwd (accepted). 2 medium: reload only when the worktree is gone (accepted). 3 medium: `reap --all` has the same defect (accepted). 4 medium: the real-host dry run is not a check (accepted: labelled smoke). 5 low: the Picture omits the listing changes (accepted).
- lang:rust: approve-with-changes (64k, 66 s). 1 high: same as backend 1. 2 medium: same as backend 2. 3 medium: live-worktree failure cases, and assert that the removal happened (accepted).
- tui: approve-with-changes (31k, 29 s). 1 medium: same as backend 2. 2 low: same as backend 4.
- unix: approve-with-changes (52k, 61 s). 1 high: same as backend 1. 2 medium: warn on stderr when a live copy is replaced (rejected: a live broken copy is never replaced, it stays a reported failure). 3 medium: test for `.git` after git fails, not before (accepted).

## Round 2
- backend: approve-with-changes (36k, 122 s). 1 high: `reap --all` must still read a map only a worktree holds (accepted). 2 medium: guards pass before the fix (accepted, it corrects a wrong statement). Re-run on the final body: approve (31k, 36 s), with a note: the worktree-only `reap --all` guard reaches the `running` probe only when the map has a closed ticket.
- lang:rust: approve-with-changes (31k, 99 s). 1 medium: same as backend 2. 2 low: name the `reap --all` assertions (accepted).
- tui: approve-with-changes (27k, 17 s). 1 low: same as backend 2.
- unix: approve (22k, 16 s).

## Codex
Not run: usage limit until 2026-12-26.
