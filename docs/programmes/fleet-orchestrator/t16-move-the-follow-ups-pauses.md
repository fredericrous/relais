+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t13-pause-key-and-resolver"]
repos = ["relais", "decisions"]
+++
# The two follow-ups pauses move into the pause key

## Question

Once a relais release with t13 is pinned in relais and decisions, replace
the pause paragraph at the top of each follow-ups map's `## Handoff` with a
`pause` key whose `until` is `homelab:agents-many-nodes/an-t41`, unless
an-t41 has closed by then.

## Look at

- `docs/programmes/follow-ups/map.md` here and in decisions; the pinned
  relais version in each repository.

## Answer looks like

Two merged PRs; `relais programme list` shows both maps paused, and the
session-start hint no longer lists them ready. If an-t41 has closed first,
the two PRs delete the pause paragraphs instead, and `relais programme
list` shows both maps ready.

## Resolution

gist: both follow-ups pauses are now the map's `pause` key, held until homelab agents-many-nodes an-t42 (the person's later condition, not an-t41).

- an-t41 had closed, but the person extended both prose pauses to an-t42, which is open and calls itself the condition for lifting them. So the key takes an-t42; the paragraphs were not just deleted.
- `until` is the full file stem, `homelab:agents-many-nodes/an-t42-launch-ticket-session-in-actor`: a short `an-t42` reads as unreadable and never lifts.
- The decisions map had no front matter and gained `status = "standing"`: decisions#548, merged.
- Neither repository pins a relais version; the installed v0.106.0 holds t13.
- The pause lifts when homelab's local `origin/main` shows an-t42 closed, so a fetch of homelab is needed.
- Follow-up: unlike the prose, the key also refuses a claim refresh by a session already on a ticket of a paused programme. No such session was live at either edit.
- Plan: `docs/plans/2026-12-08-follow-ups-pause-key.md`.
