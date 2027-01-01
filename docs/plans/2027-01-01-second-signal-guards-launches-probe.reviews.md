# Reviews: second signal guards the launches probe

## Full reviews (reference)
- backend: round 1 approve-with-changes (the drive tick's reap is guarded too, medium; test could pass past the grace, low), round 2 approve. 60k + 46k tokens, 93 s + 34 s.
- lang:rust: round 1 approve-with-changes (missed-window assert, medium; probe assert cannot fail, low), round 2 approve. 54k + 31k, 54 s + 31 s.
- tui: round 1 approve-with-changes (assert the partial-report line, low), round 2 approve. 36k + 20k, 29 s + 14 s.
- unix: approve, approve. 48k + 18k, 58 s + 12 s.
- codex (high): approve-with-changes. Medium, carried into implementation: `pty::alive` counts a zombie, and this `git` is an orphan, so the wait relies on init reaping it; if the test flakes on Linux, make that check skip zombies.
