---
status: done
branch: prog/follow-ups/f367-relais-drain-unclaimed-child-guard
repos: [relais]
adrs: []
ticket: decisions:follow-ups/f367-relais-drain-unclaimed-child-guard
---
# A `holds-until:` line on the `drain` unclaimed-child guard

## Picture

```
startChild ──> drain(child, stream)
                 │ child.hooked ?  yes: process.spawn hook reads the chunks
                 │                 no : drain reads them (the guard)
                 └─ holds-until: the guard goes when the hypothesis is ruled out
```

## Goal

The `child.hooked` guard in `drain` (claude-plugin/hooks/runs.ts) carries a
`holds-until:` comment naming the condition that lets it go.

## Non-goals

A test of the guard (the test engine cannot spawn a child from inside a hook
frame), and any change of behaviour.

## Code review
- relais: none — a comment only

## Behaviour

Decided by the agent (ADR-0080): the ticket allows a test or a `holds-until:`
line; the engine cannot reproduce the case, so the line it is. relais#878,
which added the guard, is in v0.109.0 (and every release since), so no
release is owed.

## Phases

- [x] Phase 1 — add the `holds-until:` comment above the guard in `drain`.

## Verification

- `git diff --stat origin/main`: `runs.ts` +3 lines, all comment, and the plan.
- `make plugin` locally: 630 pass, 14 fail, all 5 s timeouts (tailRows in `transcript.test.ts`, observations in `routing.test.ts`, watcher and read-once cases in `tests/views/`), on a host with 17 jobs queued. None calls `drain`. Main was not run; the failures are load timeouts until the CI plugin job on this branch says `success`.

## Outcome

Comment added; no behaviour change. The cause of the unread pipe is neither
confirmed nor ruled out: no run can spawn a successor from inside a hook
frame in the test engine, so the hypothesis stays open and the guard stays,
with its `holds-until:` line.
