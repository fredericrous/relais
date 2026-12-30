A queued bump now leaves the queue only once a launch made after it has worked:
it reported `DONE` or `HELD`, it lived 5 minutes and left an exit status, or it
started a cluster actor. A launch that did none of these keeps the bump, and
the ticket starts again at most twice before it is judged as any ended launch.
`events.jsonl` gains `ticket_bump_spent` and `ticket_bump_kept`.
`programme bumps` shows a ticket a session or a branch works as `in-flight`
(`held` is now only a handoff hold or a review).
In `bumps --json`, `state` `held` no longer covers a ticket in flight: a script
that matches `held` should match `in-flight` too.
