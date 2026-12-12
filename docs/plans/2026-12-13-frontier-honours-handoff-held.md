---
status: open
plan-id: p-01M9P9SF7NWJN1E44FESSCZ3TP
branch: prog/follow-ups/f106-frontier-ignores-handoff-held
repos: [relais]
ticket: relais:follow-ups/f106-frontier-ignores-handoff-held
---
# The frontier honours a ticket's `held:` Handoff line

## Review panel

👉 **Decide:** none — approve if a `held:` Handoff line should keep a ticket off the frontier.
📍 relais · 1 phase · next: implement Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** cli files and `StatusView`/`Counts.held` named; parse rules and output line stated.
**Verdicts:** 4 approve-with-changes in rounds 1 and 2; round-2 mediums carried (frontier held lines on stderr, 50-char cut with `...`, ticket path in the next step, claim outranks Held test); no backend re-run on the last edit.

## Picture

```
ticket.md --parse--> handoff_held
  --standings--> Held(reason) --x--> frontier
```

A `held:` Handoff line turns the ticket into Held, so it never reaches the frontier.

## Goal

Answer of the ticket's question: today the frontier reads only `blocked_by`,
branches and claims, so t44 (afk, `blocked_by = []`, `held:` in its
`## Handoff`) is startable by the next tick. Make a `held:` line under a
ticket's own `## Handoff` keep it off the frontier.

## Approach

- `parse.rs`: read the first `held:` line of a ticket's `## Handoff` section
  into `Ticket.handoff_held: Option<String>`. The section runs to the next
  `## ` heading; the match is case-insensitive at line start; fenced lines
  are ignored; an empty reason counts as held (`held`), so a malformed line
  never fails open; a trailing `\r` is stripped.
- `analysis.rs`: an open, unblocked, unclaimed ticket with `handoff_held`
  stands as the new `Standing::Held(reason)`, not `Frontier`; every exhaustive
  match (`counts`, `relations`, `frontier::ready`, and the matches in
  `cli/programme.rs`, `cli/native.rs`, `cli/coordinator.rs`) treats it as not
  ready. `Counts` gains a `held` field, and `open` = frontier + blocked + in_flight +
  held, so totals still add up. `StatusView` in `cli/programme.rs` gains a
  `Held` variant (serialized `"held"`), covered by a `status --json` test;
  existing `Ticket` test literals get `handoff_held: None`.
- Output: `relais programme frontier` and `status` print a line per
  Handoff-held ticket, `<id> held (handoff): <reason>`, with the next step
  (remove the `held:` line from its `## Handoff`); plain text, same without a
  TTY; the reason is cut to its first line, control characters dropped,
  about 60 characters. The frontier's exit code is unchanged.
- Tests: parse (held / no section / held outside Handoff / inside a code
  fence / empty reason / case / CRLF); standings (`blocked_by=[]` + `held: X`
  gives `Held("X")`, absent from `ready`; blocked wins; closed unaffected;
  counts sum to the ticket total); a hermetic `frontier::ready` test.
- Docs: the ticket-format note says a `held:` Handoff line holds a ticket
  until the line is removed.
- Ticket Resolution: lists other prose-only holds found under
  `docs/programmes/`, each filed as a follow-up ticket.



## Phases

- Phase 1 — `crates/relais/src/programme/parse.rs`,
  `crates/relais/src/programme/model.rs`,
  `crates/relais/src/programme/analysis.rs`,
  `crates/relais/src/programme/frontier.rs`, `crates/relais/src/cli/programme.rs`,
  `crates/relais/src/cli/native.rs`, `crates/relais/src/cli/coordinator.rs` and
  `docs/programmes/follow-ups/f106-frontier-ignores-handoff-held.md`.

## Verification

`cargo test -p relais programme::` through `greengate slot run`; `relais
programme frontier docs/programmes/fleet-orchestrator` no longer lists t44.
Rollback: revert the PR.

## Non-goals

- No new `held` key in front matter; no change to claims or `blocked_by`.

## Code review
- relais: backend, lang:rust (unix, tui left out: no tui crate or syscall touched)

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=5148fbf6b132 -->
