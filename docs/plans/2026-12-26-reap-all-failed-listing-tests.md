---
status: active
branch: prog/fleet-orchestrator/noble-dingo-reap-all-exit-code-has-no-test-for-a-failed-list
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/noble-dingo-reap-all-exit-code-has-no-test-for-a-failed-list
plan-id: p-01MAS35KD6BM7PMVGRXD834YGH
---
# reap --all failed listing tests

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** the unit test runs with `--bin`, not `--lib`; its root holds one stub repository.
**Verdicts:** 4 approve after round 2, codex approve-with-changes; 1 carried; words 411 → 452 (×1.10); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-26-reap-all-failed-listing-tests.reviews.md)

## Picture

```
reap_collect(args)                       production: load::programmes_of
  `- reap_collect_from(args, list) <---- unit test:  a fixed `Listed`
       `- list_maps(gate, root, list)
            Err(..)            -> failed -> exit 1   test 1 (real binary)
            out_of_files: [wt] -> failed -> exit 1   test 2 (unit)
            neither            -> exit 0             test 2's control
```

Both failures set the one `failed` flag; each test reaches it by one of
the two branches and reads the outcome of the whole reap.

## Goal

`greenlift programme reap --all` exits 1 when a repository's whole listing
fails, and when a checkout is skipped because too many files are open. A
regression that turns either into exit 0 fails a test.

## Non-goals

- No change to what `reap` does, prints or exits with.
- No fault-injection variable or flag in the shipped binary.

## Code review

- relais: backend, lang:rust (unix, tui left out: no output, flag or exit code changes)

## Behaviour

Unchanged. Two tests are added:

1. **Failed listing**, through the real binary. The `git` wrapper of
   `programme_repos.rs` fails `git status` in `alpha`'s main checkout, so
   `programmes_of` returns an error. `reap --all` exits 1 and stderr names
   the repository's path and git's words.
2. **Skipped checkout**, a unit test in `reap.rs`. A wrapper cannot make a
   spawn fail with EMFILE, and a low `ulimit -n` fails every git call of the
   repository, which is case 1. So the listing of one repository becomes a
   parameter: `reap_collect(args)` calls
   `reap_collect_from(args, &load::programmes_of)`, which hands it to
   `list_maps`. The test gives a `Listed` with one path in `out_of_files`
   and nothing in `unreadable` (what a skipped linked worktree gives), and
   expects `CliOutcome::OperationalFailure`. The same test with an empty
   `Listed` expects `Accepted`, so the fixture alone is not the failure.
   Both pass `slug: None` and `root: Some(<temporary directory>)` holding one
   stub repository (`alpha/.git/` and `alpha/docs/programmes/`), so the
   closure is called once and no real repository or
   `GREENLIFT_PROGRAMME_ROOT` is read.

## Phases

- [ ] Phase 1 — the parameter and the unit test:
  `crates/greenlift/src/cli/programme/reap.rs`; the wrapper test:
  `crates/greenlift/tests/programme_repos.rs`; the ticket's Resolution:
  `docs/programmes/fleet-orchestrator/noble-dingo-reap-all-exit-code-has-no-test-for-a-failed-list.md`

## Decision log

- 2026-12-26 — the listing is a parameter instead of a test-only failpoint
  in `greenlift-programme`, because its `OUT_OF_FILES` switch is
  `cfg(test)` of that crate and per thread, and `programmes_of` reads linked
  worktrees on other threads. decided-by: agent (ADR-0080).

## Verification

- `cargo test -p greenlift --bin greenlift reap` and
  `cargo test -p greenlift --test programme_repos reap` → pass, and each
  output names its new test (both names contain `reap`) → pending
- Mutation A: drop `failed = true` in `list_maps`' `Err` arm → test 1 fails
  with exit 0 → pending
- Mutation B: drop `|| !listed.out_of_files.is_empty()` → test 2 fails →
  pending

## Outcome

Pending.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=be7c40ead2f9 -->
