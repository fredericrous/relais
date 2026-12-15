---
canonical: decisions:docs/plans/2026-12-15-ask-proposals-not-a-quiz.md
phases: [2]
status: active
branch: docs/programme-proposal-round
---
# Ask the person proposals, not a quiz (pointer)

This repository's slice of the canonical plan in decisions: Phase 2, the
programme skill's grilling rounds and charting step use the proposal round
of ADR-0112.

## Code review
- relais: none — markdown only: one skill's text, no Rust, CLI or contract change (backend, lang:rust, unix, tui, architect left out)

### Recorded: Phase 2 (tree 6af04ba7)

| Input | Expected | Observed |
|---|---|---|
| `relais programme check` on a scratch map whose closed grilling ticket's Resolution has a `gist:` line and answer lines ending `chosen`, `accepted` and `decided-by: agent` | exit 0 | exit 0, after the fixture gained the `## Notes` and `## Question` sections its first run asked for |
| `relais programme show` on the same map. `show` replaces the planned `frontier`, because a closed ticket is never on the frontier. | the ticket's gist | `Which shape does the store take (t01-shape): one store, keyed by repo` |
| End-to-end read of the grilling section | the proposal round, the Decided list, the reply guide, read-back, `accepted`/`chosen`, and `decided-by: agent` kept | as expected |
| The fresh-session Behaviour check (plan Verification) | — | not run in this PR: it needs a new session after the plugin refresh, so it is folded into f410's 12-28 count |

## Implementation review

- Round 1 (tree abd8b70b), approve-with-changes. Fixed: the bare `agent` tag became `decided-by: agent`; the 50/50 rule, the least-sure marker and the four-row guide were added; the paragraph was rewrapped. 62k tokens, 100 s.
- Delta (tree 6af04ba7), approve-with-changes: findings 1, 3 and 4 resolved, and 2 recorded here. 24k tokens, 29 s.
