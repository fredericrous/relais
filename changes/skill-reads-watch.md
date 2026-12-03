The `programme` skill's driver reads `relais programme watch` at every refill
(drive-only t21). It runs `watch --json --end-dead`, relaunches a ticket
whose session was `dead` and freed, even on its `prog/` branch, prints
`<ticket>: held: silent <n> min` or `held: watch unknown` with the
`claude --resume` command, and waits out a claim's 8 hours only for a session
`watch` reports `alive`. A relaunched ticket session continues in its
branch's existing worktree.
