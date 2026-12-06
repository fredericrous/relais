---
status: approved
branch: prog/fleet-orchestrator/t13-pause-key-and-resolver
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t13-pause-key-and-resolver
plan-id: p-01M959V7NCKFWFNMGEJFJT5MMH
---
# A map's `pause` key is parsed, resolved and honoured by every reader

## Review panel

👉 **Decide:** none. Approve if a held pause failing closed on unreadable repositories is right.
📍 relais · 1 PR · next: implement and land. Panel: backend, lang:rust, unix, tui, architect, po (sonnet).
**Changed by review:** local date, no fetch and causes stated; output lines and acceptance scenario added; `reason` rejects control characters.
**Verdicts:** 6 approve-with-changes; low findings carried into implementation (code-review reasons, picture stream wording); words 403 → 551.

## Picture

```
 map.md front matter       resolver, once per call
 +-------------------+     programme/pause.rs
 | status = ...      |     day    : lifted from that day
 | pause = {reason,  |-->  ticket : lifted when closed on
 |          until}   |       its repo's origin; unreadable
 +-------------------+       means held
          |
          v  Programme::paused(today)
 frontier, session-start : nothing ready
 list  : reason and until
 next  : --from prints "parked: paused"
 claim : exit 8
 watch --resume : "skipped <s>: paused"
```

One resolver decides held or lifted, and every reader asks it.

## Context

Ticket t13 of the fleet-orchestrator programme, from t03's Resolution:
a pause today is prose in a map's `## Handoff`, which no tool reads. The key
lives in the map front matter beside `status`; no fleet-wide pause.

## Behaviour

- Files: `crates/relais/src/programme/parse.rs`, `model.rs`, `pause.rs`, `load.rs`, `frontier.rs`, `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/programme/watch.rs`, `crates/relais/src/programme/watch/resume.rs`, `claude-plugin/skills/programme/SKILL.md`, `docs/SPEC.md`.
- `parse.rs` accepts `pause = { reason, until }`: a non-empty `reason`, an
  `until` that is a real `YYYY-MM-DD` day or `<repo>:<slug>/<id>` (the plan
  `ticket:` key grammar; no `/`, `:`, `..` or whitespace inside a part), and no
  other key. Anything else is a problem on the `pause` line and the map is
  invalid (so `relais programme check` reports it and an older binary holds).
- `model.rs` carries it as `MapDoc.pause`; `pause.rs` resolves it. A day
  holds while today is before it. A ticket holds unless it reads
  `status = "closed"` in `docs/programmes/<slug>/<id>.md` on the origin
  default ref of `<root>/<repo>` (root is the map repository's parent); a
  missing checkout, ref, file or an unparseable ticket holds and names why.
- Today is the local date, read once per command; tests use a past `until`
  (lifted) and a far-future one (held), never a clock change. The resolver
  never fetches: it reads the local origin ref, so a closure not yet fetched
  keeps the pause held, and each held line names the cause. `reason` may not
  hold control characters.
- Output: `frontier`, `claim` and `next` print `<slug> is paused: <reason>
  (until <until>)` on stderr; `claim` reuses exit 8 with empty stdout; `list`
  appends a sixth text field `paused: ...` and a JSON `paused` object (null
  when absent).
- Readers: `frontier::ready` (so the session-start hint and `capacity`
  wants stay as they are), `frontier`, `list`, `next`, `claim`, `watch
  --resume` (the programme's checkout is the repo path its claims record).
- The programme skill and SPEC learn the key and the `parked: paused` line.

## Acceptance

A scratch map with a held pause: `frontier`, `list`, the session-start hint
list nothing ready, `next --from` prints `parked: paused`, `claim` exits 8 and
writes no claim, and `watch --resume` prints `skipped <s>: paused`; once the
day passes or the ticket closes on its origin, each reader sees it ready.

## Out of scope

Moving the follow-ups prose pauses into the key (t16); a fleet-wide pause.

## Tests

`pause.rs`: a day before, on and after; a ticket open, closed, in an
unreadable repository, missing. `parse.rs`: each form and nine malformed
keys. `load.rs`: a held pause leaves `ready` empty beside a lifted one.
`tests/programme_claims.rs`: frontier, list (text and JSON), next, claim exit
8 for a day and a ticket. `tests/programme_watch.rs`: a dead driver of a
paused programme is skipped, then resumed once the day passes.

## Code review

backend, lang:rust, unix


## Full reviews (reference)

All six returned approve-with-changes in round 1; backend again in round 2
(approve-with-changes, low items carried). Architect's lookup-trait finding
was rejected as speculative; the rest were applied or carried.

<!-- panel: repos=relais reviewers=backend,lang:rust,unix,tui,architect,po body-sha=675b2888beb9 -->
