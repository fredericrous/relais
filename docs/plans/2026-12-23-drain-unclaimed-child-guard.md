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

A test of the guard (the test engine always routes the spawn through the hook, so
no child is unclaimed), and any change of behaviour.

## Code review
- relais: none — a comment only

## Behaviour

Decided by the agent (ADR-0080): the ticket allows a test or a `holds-until:`
line; the engine always routes the spawn through the hook, so the line it is. relais#878,
which added the guard, is in v0.109.0 (and every release since), so no
release is owed.

## Phases

- [x] Phase 1 — add the `holds-until:` comment above the guard in `drain`.

## Verification

- `git diff --stat origin/main`: `runs.ts` +3 lines, all comment, and the plan.
- `make plugin` locally: 630 pass, 14 fail, all 5 s timeouts (tailRows in `transcript.test.ts`, observations in `routing.test.ts`, watcher and read-once cases in `tests/views/`), on a host with 17 jobs queued. The diff changes only comments, so it cannot change their behaviour. Load is the suspected cause, unconfirmed; main was not run; CI run 51295717592 on head ffbd4d3: the plugin job (validate, test) `pass`, lint, msrv and programmes `pass`; `test (macos-latest)` was `cancelled`, not failed.

## Outcome

Comment added; no behaviour change. The cause of the unread pipe is neither
confirmed nor ruled out: the test engine always routes the spawn through the hook, so no unclaimed child exists to read, so the hypothesis stays open and the guard stays,
with its `holds-until:` line.
