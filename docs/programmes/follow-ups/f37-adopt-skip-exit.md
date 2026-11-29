+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Whether programme adopt exits 1 when it skips a ticket

## Question

Filed from the relais inbox (2026-11-24, session bf3a0ae7, found by the an-t18 agent). `relais programme adopt` (#561) exits 0 when it skips a ticket whose repository is unreachable or belongs to another repository. A relayed session then reads success while its ticket stays unheld. Should that skip exit 1?

## Look at

- `crates/relais/src/programme/` adopt (#561) and its exit codes.
- The clear-relay's handling of the adopt exit.

## Answer looks like

A decision (exit 1, or 0 with a named stderr line the relay reads), a test pinning it, and the relay's reading of it.

## Resolution

2026-11-29: adopt keeps exit 0 on a skip. Exit 1 would make the clear-relay
retry an unfixable skip for 2 h (claude-plugin/hooks/programme.ts: exit 1 is
`failed`, retried at each read). The relay already records exit 0 with a
` not adopted: ` stderr line as `not-adopted`. The one skip line that did not
match was the closed-ticket one, `skipped: the ticket is closed`, so the relay
read it as `ok`. It now says `not adopted: the ticket is closed`
(crates/relais/src/cli/programme.rs), and
adopt_takes_the_open_handoff_and_skips_the_one_on_a_closed_ticket pins it.

A ticket that another session holds when adopt takes it (a race: the handoff
is gone by the time the ticket is read) now prints
`not adopted: held by <holder> (<age> old)` and is recorded as
`not-adopted`. It is not pinned by a test, since the test harness cannot reach
that race without a seam.
