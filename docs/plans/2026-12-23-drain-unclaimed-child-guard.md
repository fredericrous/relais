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

- `git diff` touches only a comment; `cargo test` passes in the pre-push gate.

## Outcome

Comment added; no behaviour change.
