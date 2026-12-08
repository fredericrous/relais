---
status: done
branch: prog/fleet-orchestrator/t16-move-the-follow-ups-pauses
repos: [relais, decisions]
ticket: relais:fleet-orchestrator/t16-move-the-follow-ups-pauses
plan-id: p-01M9AVJN99PT4XAB4JYRD1X4NP
---
# The two follow-ups pauses move into the pause key

## Review panel

👉 **Decide:** none; the pauses stay held, now until an-t42, the person's latest condition.
📍 relais, decisions · 2 phases · next: Phase 1. Panel: backend (sonnet-5-5), codex.
**Changed by review:** create decisions' front matter; verify the parked outputs; edit only with no ticket session live.
**Verdicts:** 4 approve-with-changes; 3 carried (gist line, watch before merge, check list's source).
📄 Full reviews: [sidecar](2026-12-08-follow-ups-pause-key.reviews.md)

## Context

The relais and decisions follow-ups maps are paused by a bold paragraph at the
top of `## Handoff`, which no tool reads. t13 added the `pause = { reason,
until }` key, released in relais v0.106.0 (installed here; neither repository
pins a relais version).

The ticket says `until` an-t41, or delete the paragraphs if an-t41 has closed.
It has closed, but the person then extended both pauses: each paragraph now
holds until homelab agents-many-nodes an-t42, which is open, and an-t42's own
Question names it "the person's condition for lifting the follow-ups pause".
Deleting would lift a pause the person extended, so the key takes the current
condition.

`until` names the full ticket file stem: `programme/pause.rs` reads
`docs/programmes/<slug>/<id>.md` with no prefix match, so a short `an-t42`
would hold forever as unreadable.

## Picture

```
before: map.md  front matter: status (relais), none (decisions)
                Handoff: "**Paused ...**"  (prose, no tool reads it)
after:  map.md  front matter: status, pause (until homelab an-t42)
```

Every relais reader of the two maps then holds on its own. The lift reads the
local homelab checkout's `origin/main`, so it takes effect after homelab is
fetched once an-t42 has closed.

## Phases

The key also refuses a session already on a ticket when it refreshes its claim
(`claim_command` checks the pause before the holder), where the prose let it
finish. So each map is edited only while `relais programme watch follow-ups`
on it lists no ticket session; both listed none on 2026-12-08.

- [x] Phase 1 — decisions: `docs/programmes/follow-ups/map.md`,
  `docs/plans/2026-12-08-follow-ups-pause-key.md` (a pointer plan)
- [x] Phase 2 — relais: `docs/programmes/follow-ups/map.md`,
  `docs/programmes/fleet-orchestrator/t16-move-the-follow-ups-pauses.md`

The relais map already has front matter (`status = "standing"`). The decisions
map has none, so create its `+++` block with `status = "standing"` (without
`status` the map is invalid); `list` then shows `standing` instead of `legacy`.
In each map, add to the front matter
`pause = { reason = "the laptop is saturated and ticket sessions still launch on it", until = "homelab:agents-many-nodes/an-t42-launch-ticket-session-in-actor" }`
and delete the `**Paused 2026-12-05 (the person).**` paragraph, nothing else.
Phase 2 also writes the ticket's Resolution with `status = "closed"`, linking
the merged decisions pull request.

## Non-goals

No code change. No other map's pause, no change to an-t42 or to any other
ticket.

## Code review

- relais: none — markdown only
- decisions: none — markdown only

## Verification

- `relais programme check` on each follow-ups directory exits 0.
- `relais programme list` shows both maps paused with
  `until homelab:agents-many-nodes/an-t42-launch-ticket-session-in-actor` and no
  `cannot be read` note.
- `relais programme frontier` on each lists no ready ticket, and stderr reads
  `follow-ups is paused: ... (until homelab:agents-many-nodes/an-t42-launch-ticket-session-in-actor)`.
- `relais programme next --from` on each prints `parked: paused` and exits 22.
- A new session's start hint in relais and in decisions does not list
  follow-ups as ready.
- After the merges, the same on `origin/main`.

## Outcome

Observed 2026-12-08, input → expected → actual:

- `relais programme check`, both follow-ups directories and fleet-orchestrator
  → exit 0 → exit 0.
- `relais programme list --json` → paused, nothing unreadable → both so; after
  decisions#548 merged, its row reads `source = "origin/main"`.
- `relais programme frontier` → no ticket, paused line → so, both.
- `relais programme next --from` → `parked: paused`, exit 22 → so, both.
- Session-start hook payload piped to `relais hook` → no follow-ups line →
  none, both repositories.
- `relais programme watch follow-ups` → no ticket session → none, both.

## Implementation review

- relais, implementation-review (opus, 50k, 31 s): approve-with-changes; phases ticked, results recorded, follow-up filed in the inbox.
- decisions, implementation-review (opus, 44k, 22 s): approve-with-changes; results recorded in its pointer plan.

<!-- panel: repos=relais,decisions reviewers=backend body-sha=d183ec5e25a8 -->
