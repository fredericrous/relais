+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A message to a session that has ended is caught before it is sent

## Question

Asked by the person on 2026-12-17 ("ListAgents drops sessions that have
ended, but we get a hook when a session drop !?"). A driver asked the
owner of PR #1152 a question through `SendMessage`, addressed to the peer
name `follow-ups/held`. That session ended soon after. The message stayed
unread for about an hour, and nothing told the sender.

The SessionEnd hook already runs `relais hook`, which appends
`"state":"ended"` with `at` and `cwd` to
`~/.local/state/relais/sessions/<session-id>.state`. The record has no
session name. The name the sender uses (`follow-ups/held`) lives only in
Claude Code's registry, `~/.claude/sessions/<pid>.json` (`name`,
`sessionId`), and that file is removed when the session exits. So the fact
"this name has ended" is written, but nothing can find it by name, and
nothing reads it before a send.

greenbelay misses the record too. On the same day its `work-overlap` hook
still listed `follow-ups/held` (`f006b0e9`) as a session working in relais,
"last seen 17m ago", after the last line of `f006b0e9-….state` already read
`"state":"ended"`.

What should record the name, and what should check it, so that a send to an
ended session is refused or warned about, with the end time, before it goes?

## Look at

- `crates/relais/src/hook/event.rs` (the `SessionEnd` event) and the writer
  of `sessions/<id>.state` (t26, "Each session writes its own state from
  hooks").
- `~/.claude/sessions/<pid>.json`: `name`, `nameSince`, `sessionId`, read
  while the session lives (at SessionStart and at each state write).
- `greenbelay board` and its `work-overlap` hook: the `owner` lines already
  carry a name and `live`, and must read `ended` from the same record.
  The same lookup could answer "ended at <time>".
- A greenbelay `PreToolUse` hook on `SendMessage`. It sees `to`, so it can
  look the name up.

## Answer looks like

- A merged change with a test. Each session state record carries the
  session's current name (and every rename, through `nameSince`).
- A lookup by name (`relais session <name>`, or a board line) that prints
  `ended at <time>` for an ended session.
- A `SendMessage` to a name whose newest record is `ended` gets a
  `PreToolUse` refusal or warning naming the end time, with the next step:
  read the board owner, or ask the person.
- A piloted check: start a session, name it, end it, then show the lookup
  and the hook answering before a send.

## Resolution

gist: each session state line now carries the session's name, and `relais find-session <name>` finds it, ended or not.

- Recording: `name` and `nameSince` are read from the registry while the session lives and written in every state line (the name cut at 500 bytes); an `ended` line, written after the registry file is gone, inherits both from the previous line. A rename is a new line's name.
- Lookup: `relais find-session <name> [--json]` prints one tab-separated line per match (name, session id, state, RFC 3339 UTC end time for an ended one), a session not ended first, then the newest; exit 10 with empty stdout when no state file carries the name. Sessions that ended before this ships carry no name and are not found: a miss does not prove a session never ended.
- Plan: `docs/plans/2026-12-17-ended-session-findable-by-name.md`. Piloted in `crates/relais/tests/find_session.rs`.
- Not done here, and still open: items 3 and 4 of "Answer looks like" (a `SendMessage` refusal naming the end time, and the piloted check of it) belong to greenbelay, which has the `PreToolUse` hook and the `work-overlap` board. Follow-up for the fold: a ticket in greenbelay's programme, or follow-ups, to call `relais find-session --json <to>` before a `SendMessage` and read `ended` in `work-overlap`.
