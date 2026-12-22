---
status: approved
branch: prog/follow-ups/f57-relais-claim-rejects-a-path-slug
repos: [relais]
ticket: decisions:follow-ups/f57-relais-claim-rejects-a-path-slug
plan-id: p-01M9KTY3A0CEX8DBY2G576VQ99
---
# Programme commands take a slug, or a path that reduces to one

## Review panel

👉 **Decide:** none — approve if reducing a path to its slug at the clap parser is right.
📍 relais · 1 phase · 1 PR · next: Phase 1 (code written; verify, review, push). Panel: backend, rust, tui, unix (sonnet).
**Changed by review:** a clap-tree test for every slug site (eight at #867); foreign-path message and reduced-slug output stated; help text names the path form.
**Verdicts:** 4 approve-with-changes; edge-case list from unix carried into the unit test.

## Goal

`relais programme claim docs/programmes/session-boundaries t08` took the path
as the slug and wrote a claim key `docs/programmes/session-boundaries`, so a
claim under `session-boundaries` did not see it. Every `<slug>` argument of
the programme commands is now parsed once, by clap, into a slug: a bare slug
passes; `[<dir>/]docs/programmes/<slug>[/]` reduces to `<slug>`; anything else
with a `/`, empty, `.` or `..` is a usage error (exit 2) whose message states the rule (a slug is one name, not empty, `.` or `..`); `/`, `docs/programmes/` and `docs/programmes/..` are tested. Writers and readers
all see the reduced slug, so one ticket has one claim key.

## Phases

### Phase 1 (one PR, relais)

- `crates/relais/src/cli/mod.rs`: `programme_slug` value parser on `claim`,
  `launch`, `launches`, `wait`, `release` (positional) and `watch`, `drive`,
  `rearm` (optional); `programme_from` on `next --from <repo>:<slug>`, which
  reduces the slug half as `programme_slug` does and refuses text without a
  `<repo>:<slug>` shape (exit 2).
- Tests: unit test of the parser (`a/docs/programmes/p` reduces; `docs/programmes/..`, `docs/programmes//x`, `docs/programmes/x/y`, `docs/programmes/x/map.md`, `a//b` and `/` are refused); `next_from_reduces_the_slug_half` (`alpha:docs/programmes/p/` → `alpha:p`, `alpha:p` unchanged, `alpha:a/b` and `alpha` refused); a clap-tree test that every `slug` positional under `programme` (eight when #867 landed, 11 now with `relaunch`, `replay` and `reap`) reduces `docs/programmes/x` to `x` (`--all` without a slug is covered by the drive and watch tests, `programme_drive.rs`, `programme_watch.rs`); `programme_claims.rs`: a path (relative,
  trailing slash, absolute) and the slug refresh one claim, another session by
  path is refused (exit 3), no second claim file, a foreign path exits 2.

## Verification

`cargo test -p relais --test programme_claims` and the cli unit test; `cargo clippy`. Observable checks (input → expected): `claim docs/programmes/x t08` → claim key `x`, exit 0; `claim /abs/docs/programmes/x/ t08` → key `x`; `claim x t08` from a second session after the path claim → exit 3, one claim file; `claim a/b t08`, `claim ..`, `claim ''` → exit 2, no file written; `next --from alpha:docs/programmes/p/` → the same as `--from alpha:p`; `next --from alpha:a/b` → exit 2.
The claim output names the reduced slug. The `--help` text of `claim`, `relaunch`, `launch`, `launches`, `wait` and `release` mentions the path form and wraps at 80 columns; the optional slug of `watch`, `drive`, `rearm`, `replay` and `reap` does not.
Fog: an already-written path-keyed claim file is left to expire; none is
migrated.

## Code review

backend

Omitted profiles: cli (no new flag or output, only a value parser on existing arguments), ops, ui, contract (the claim key format is internal to relais).

<!-- panel: repos=relais -->
