# Full reviews: Goal anchor and serves check

## Round 1 (body 82de1a54273f)

- backend (sonnet, 38k, 119 s): approve-with-changes. 1 high (optional section must not join MAP_SECTIONS), 2 medium (line fields), 3 medium (backfill after release), 4 medium (docs/SPEC.md), 5 medium (verification exit 2, other maps), 6 low remove `invariant` (rejected: its readers are the ticket's plan and implementation reviews and the an-t51 replay).
- lang:rust (sonnet, 35k, 32 s): approve-with-changes. 1 high (MAP_SECTIONS is the required list), 2 medium (type-check tests), 3 medium (id grammar), 4 medium (skill test unconditional), 5 low (status_line).
- tui (sonnet, 17k, 16 s): approve-with-changes. 1 medium (name the anchor's G ids), 2 medium (both fixes, backticks), 3 low (status_line).
- unix (sonnet, 31k, 39 s): approve-with-changes. 1 high (pilot under docs/programmes in a git repo, exit 2, --no-fetch), 2 medium (status_line), 3 low (--no-fetch on follow-ups).

## Round 2 (body 6bfc6cff038a)

- backend: approve; 7 low (Decision log line for `invariant`), carried into implementation.
- lang:rust: approve; 6 low (match the id by hand, no regex crate), 7 low (drop "naming one of" when no G id), carried.
- tui: approve. unix: approve.

## Codex (gpt, high effort, body 6bfc6cff038a)

approve-with-changes. 1 high: `invariant` needs a handoff into plan and reviews (accepted, without the an-t51 replay, which is the homelab backfill's acceptance). 2 medium: `blocked_by` cannot name a release (accepted as a wrong statement). 3 medium: an item with empty text (carried: `- G1:` with no text already fails the id grammar as an item without an id). 4 medium: `make plugin` in verification (carried: run at F2).

## Codex delta (body 46190d038a9c)

- backend: approve; 8 low (verification row for the protocol text), carried.
- lang:rust: approve (6, 7 still carried). tui: approve. unix: approve.
