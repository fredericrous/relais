---
status: approved
branch: prog/follow-ups/f57-relais-claim-rejects-a-path-slug
repos: [relais]
ticket: decisions:follow-ups/f57-relais-claim-rejects-a-path-slug
---
# Programme commands take a slug, or a path that reduces to one

## Goal

`relais programme claim docs/programmes/session-boundaries t08` took the path
as the slug and wrote a claim key `docs/programmes/session-boundaries`, so a
claim under `session-boundaries` did not see it. Every `<slug>` argument of
the programme commands is now parsed once, by clap, into a slug: a bare slug
passes; `[<dir>/]docs/programmes/<slug>[/]` reduces to `<slug>`; anything else
with a `/`, empty, `.` or `..` is a usage error (exit 2). Writers and readers
all see the reduced slug, so one ticket has one claim key.

## Phase 1 (one PR, relais)

- `crates/relais/src/cli/mod.rs`: `programme_slug` value parser on `claim`,
  `launch`, `launches`, `wait`, `release` (positional) and `watch`, `drive`,
  `rearm` (optional).
- Tests: unit test of the parser; `programme_claims.rs`: a path (relative,
  trailing slash, absolute) and the slug refresh one claim, another session by
  path is refused (exit 3), no second claim file, a foreign path exits 2.

## Verification

`cargo test -p relais programme_claims` and the cli unit test; `cargo clippy`.
Fog: an already-written path-keyed claim file is left to expire; none is
migrated.

## Code review

backend
