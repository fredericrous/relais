# Full reviews: a feature file for actor denials

## backend (sonnet), round 1: approve-with-changes (27k tokens, 47 s)

1. [high] The third Unknown condition is about the run window: lines of the
   SAN outside it do not count as seen (`actor_denials.rs:270-289`, `:223`).
   Accepted.
2. [medium] A record of an unrecognised shape that names the actor is
   `Form::Other` and is not counted (`:297`). Accepted.
3. [medium] A codec error's target is inferred from the latest earlier tunnel
   and can belong to another connection (`:190-194`, `:292-295`). Accepted.
4. [low] The Trigger said "ended", but `run_end: None` is accepted. Accepted.

## backend (sonnet), round 2: approve-with-changes (24k tokens, 20 s)

Findings 1 to 4 resolved. One new [low]: the two skip Rules disagreed on an
unrecognised record with an unreadable time. Fixed in the feature file.

## codex

Not run: usage limit until 2026-12-26.
