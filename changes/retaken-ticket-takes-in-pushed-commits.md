`greenlift programme launch` (and the drive and `relaunch`, which go through it)
now brings this host's `prog/<slug>/<id>` branch up to origin's pushed tip before
the session starts, so a retaken ticket does not build on a stale base. A branch
that is only behind is fast-forwarded. One with a dirty worktree or commits of
its own is set aside: its old tip is kept in `refs/set-aside/<slug>/<id>/<sha>`
and the worktree is left detached with its files. Each change or failure is a
`greenlift: catch-up:` line on stderr and in the session brief.
