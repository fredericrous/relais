---
status: active
branch: prog/follow-ups/f78-conformance-feature-builds-alone
repos: [relais]
adrs: []
ticket: relais:follow-ups/f78-conformance-feature-builds-alone
plan-id: p-01M9JPB0R4C5PSCJ1HAZTHCXZN
---
# Conformance feature builds alone

## Review panel

👉 **Decide:** none — approve if one manifest line and one 83 s lint step are a fair price for a client build that cannot break unseen.

📍 relais · 1 phase · 1 release · next: Phase 1. Panel: backend, lang:rust, platform, tui, unix, architect, po (sonnet), codex.

**Changed by review:** `adds=contract` and a backend code-review seat; the check never uses `--all-targets`, runs bare, and announces itself; `conformance` is for `[dev-dependencies]` only.

**Verdicts:** round 1 5 approve-with-changes; round 2 4 approve, 3 approve-with-changes; codex approve-with-changes; 13 carried; words 749 → 929 (×1.24); remove 0, merge 0.

📄 Full reviews: [2026-12-11-conformance-feature-builds-alone.reviews.md](2026-12-11-conformance-feature-builds-alone.reviews.md)

## Picture

```
 today                              after this plan
 -----                              ---------------
 closed client                      closed client
   relais, feature `conformance`      relais, feature `conformance`
        |                                  |
        v                                  v
 shared_state::conformance          shared_state::conformance
   uses core's test_support           uses core's test_support
        |                                  |
        v                                  v
 greenlift-core, `testing` OFF      greenlift-core, `testing` ON
   --> E0432, does not compile        (the feature now enables it)
   (client adds a dev-dependency)     --> compiles; `make lint` and
                                      CI's lint job build it alone
```

The `conformance` feature of `relais` turns on the one feature its suite
needs in the crate below, and a check that builds `relais` with only that
feature keeps it so.

## Goal

A crate that depends on `relais` with `features = ["conformance"]` and
nothing else compiles. Today it fails with three errors, because
`shared_state::conformance` uses `greenlift_core::test_support`, which
greenlift-core builds only under its `testing` feature. The closed
`relais-primary` client (homelab an-t137) carries a dev-dependency on
greenlift-core to work around it. A lint step builds that exact feature set,
so the next such break fails a pull request here and not a client's build.

## Non-goals

- No change to the conformance suite, its cases or `shared_state::fake`.
- No move of `test_support` out from behind `testing`, and no new temp-dir
  helper in `relais`.
- No release: the fix ships in the next tag someone cuts. The other half of
  the ticket (a tag after v0.107.0 with the an-t23 and an-t27 cases) is
  checked against v0.108.0 and recorded, not built.
- No change in the homelab repository: dropping the client's dev-dependency
  is that programme's step once it pins a tag with this fix.
- No new greengate gate or `relais.toml` profile command.

## Code review

- relais: backend, lang:rust, platform (unix and tui left out: no command-line behaviour and no output of the binary changes)

## Behaviour

- `conformance = ["greenlift-core/testing"]` in `crates/relais/Cargo.toml`.
  With the feature on, greenlift-core's `test_support` (scratch directories)
  is built, and with it the rest of what `testing` gates there: the
  thread-local storage-full failpoints and the PTY helpers. A failpoint
  fires only on a thread that armed it, so a conformance build that arms
  none behaves as a plain build. Without the feature nothing changes: the
  default build and relais's own released binary do not enable `testing`.
  A client enables `conformance` from `[dev-dependencies]` only, since it
  now builds greenlift-core's test helpers; the comment above the feature
  and the `changes/` fragment say so.
- `cargo check -p relais --no-default-features --features conformance`
  exits 0. It is a new line of `make lint`, after clippy, and the same
  command is a new step of the `lint` job in `.github/workflows/ci.yaml`,
  after its clippy step. Both run the bare command, with no pipe, no `-`
  prefix and no `|| true`, so cargo's exit status is the step's. Neither
  uses `--all-targets` or `--tests`: the dev-dependency on greenlift-core
  with `testing` would then be built and hide the break; a comment at both
  says so. In `make lint` an `@echo` before it, and in CI the step's
  `name:`, say that this is the conformance feature alone, that it takes
  about 1.5 min, and where to look when it fails. Measured locally with dependencies already
  fetched: 1 min 23 s, since greenlift-core and every crate above it are
  checked again under the other feature set.
- The comment above the feature says what it enables and names the check.

## Phases

- [ ] Phase 1 — the feature enables what the suite needs, and lint builds it alone: `crates/relais/Cargo.toml`, `Makefile`, `.github/workflows/ci.yaml`, `changes/f78-conformance-feature-builds-alone.md` (what a client gains: the `conformance` feature builds on its own, so it needs no dev-dependency on greenlift-core), `docs/programmes/follow-ups/f78-conformance-feature-builds-alone.md` (the ticket's Resolution); one or two commits

## Decision log

- 2026-12-11 — the feature enables `greenlift-core/testing` instead of ungating `test_support`, because the ticket asks for it, it is one line, and the module's own comment says `testing` is how a crate above reaches it.
- 2026-12-11 — the check sits in `make lint` and CI's `lint` job, not in a greengate gate, because the ticket accepts a CI step and a new gate would need a `relais.toml` profile line and a stamp for an 83 s build on every commit.
- 2026-12-11 — approved by the programme: the follow-ups map is `standing`, and a driver started this ticket session (no ExitPlanMode).

## Verification

- Before the change, `cargo check -p relais --no-default-features --features conformance` → expected: fails on `greenlift_core::test_support` → observed 2026-12-11 on `0ecbe45c7`: 3 errors (E0432, E0433 twice) at `crates/relais/src/shared_state/conformance.rs` lines 28, 54 and 634.
- After the change, the same command → expected: exit 0 → (to record).
- After the change, `make lint` → expected: exit 0, and its output shows the feature-only check running → (to record).
- Revert only the `Cargo.toml` line, run the feature-only `cargo check`, then `make lint` → expected: both fail, the output names `greenlift_core::test_support` (E0432), and in `make lint` the failing line is the new one → (to record).
- `git merge-base --is-ancestor 2e2395a6f v0.108.0` (the rev the closed client pins, where its suite passed) → expected: exit 0, so v0.108.0 is the tag past v0.107.0 the client can pin → observed 2026-12-11: exit 0.
- `cargo tree -p relais -e features -i greenlift-core` → expected: no `testing`; with `--features conformance` → expected: `testing` → (to record).
- The command in `ci.yaml` and the one in the Makefile's `lint:` differ only by `$(CARGO)` for `cargo` → (to record).
- CI's `lint` job on the pull request → the new step is green and the job stays under its 15 minute timeout (read from the PR checks, not recorded here).

## Outcome

(filled at close)

<!-- panel: repos=relais adds=contract reviewers=backend,lang:rust,platform,tui,unix,architect,po,codex body-sha=6e5ffc3a72e3 -->
