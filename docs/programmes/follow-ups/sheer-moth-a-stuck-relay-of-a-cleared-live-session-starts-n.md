+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a stuck relay of a cleared live session starts no duplicate

## Question

On 2026-12-27 at 20:34 `programme watch` started a headless `claude -p /loop …`
(session c017a77c, named `root/relay`) beside the person's own, live, attached
session (pid 32011, ttys006), which was still running the same loop. The
clear-relay log `4a8a451a….jsonl` ended in a `failure` (greenbelay
`late-buckle`: a slash prompt), so `stuck_relays` read it as stuck, and
`left_to_the_person` looked the log's session id up in the registry. A `/clear`
had given pid 32011 a new id (0459698b); the old one was nowhere in the
registry, so the session read as gone and a duplicate started. Its pending
wakeup would have run the loop twice.

With autoclear clearing sessions unattended to stay under 200k, every relay log
names an id that its live process no longer carries. How does the watch tell
that a stuck relay's session is still alive before it starts another?

## Look at

- `crates/greenlift/src/cli/programme/watch/roots.rs`: `stuck_relays`,
  `left_to_the_person`.
- `crates/greenlift-programme/src/programme/watch/roots.rs`: `stuck`,
  `StuckRelay`.
- `~/.claude/sessions/32011.json`: `sessionId`, `sessionSince`, `formerNames`
  (written only when the name changes, not on every clear).
- greenbelay `late-buckle`: the relay log's new `successor` field.

## Answer looks like

`stuck()` reads the failure's `successor` (and the `clear` line's) when the log
has one; `left_to_the_person` is asked for the successor too, and either one
left to the person starts nothing. A test in `programme_watch.rs` shows a
stuck relay whose successor is live and attached starts no session; one with no
successor behaves as before.

## Resolution

gist: the stuck-relay fallback asks the cleared session's successor too; a live, attached successor starts nothing (greenlift#1540, merge `045c64c`, released in v0.127.0).

decided-by: agent (plan relay-follows-its-cleared-session); reopen: set status = "open" in docs/programmes/follow-ups/sheer-moth-a-stuck-relay-of-a-cleared-live-session-starts-n.md
