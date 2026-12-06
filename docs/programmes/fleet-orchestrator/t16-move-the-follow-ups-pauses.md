+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t14-readers-honour-a-pause", "t15-watcher-holds-a-paused-driver"]
repos = ["relais", "decisions"]
+++
# The two follow-ups pauses move into the pause key

## Question

Once a relais release with t13 to t15 is pinned in relais and decisions,
replace the pause paragraph at the top of each follow-ups map's
`## Handoff` with a `pause` key whose `until` is
`homelab:agents-many-nodes/an-t05`, unless an-t05 has closed by then.

## Look at

- `docs/programmes/follow-ups/map.md` here and in decisions; the pinned
  relais version in each repository.

## Answer looks like

Two merged PRs; `relais programme list` shows both maps paused, and the
session-start hint no longer lists them ready.
