---
status: done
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

- [x] Phase 1 — the parameter and the unit test:
  `crates/greenlift/src/cli/programme/reap.rs`; the wrapper test:
  `crates/greenlift/tests/programme_repos.rs`; the ticket's Resolution:
  `docs/programmes/fleet-orchestrator/noble-dingo-reap-all-exit-code-has-no-test-for-a-failed-list.md`

## Decision log

- 2026-12-26 — test 1 lists a healthy `beta` after `alpha` (codex's finding),
  because one repository alone cannot show a later success clearing the
  failure.
- 2026-12-26 — the listing is a parameter instead of a test-only failpoint
  in `greenlift-programme`, because its `OUT_OF_FILES` switch is
  `cfg(test)` of that crate and per thread, and `programmes_of` reads linked
  worktrees on other threads. decided-by: agent (ADR-0080).

## Verification

- `cargo test -p greenlift --bin greenlift reap` → passes and names
  `a_reap_that_skips_a_checkout_for_too_many_open_files_fails` → 19 passed,
  that test among them.
- `cargo test -p greenlift --test programme_repos reap` → passes and names
  `a_reap_whose_listing_of_one_repository_fails_exits_1` → 4 passed, that
  test among them. It runs the real binary: exit 1.
- Mutation A: drop `failed = true` in `list_maps`' `Err` arm → test 1 fails
  → failed with exit 0 in place of 1; test 2 passed.
- Mutation B: drop `|| !listed.out_of_files.is_empty()` → test 2 fails →
  failed with `Accepted` in place of `OperationalFailure`; test 1 passed.
- Mutation C: `failed =` for `failed |=` → test 1 fails, because `beta`
  clears `alpha`'s failure → failed with exit 0 in place of 1; test 2 passed.
- Each mutation was applied alone, and the file was restored byte for byte.

## Implementation review

- implementation-review: approve, no finding; asked for mutation C in the Verification, added. 93k tokens, 26 s.
- backend: approve, no finding. 71k tokens, 44 s.
- lang:rust: approve, no finding. 48k tokens, 22 s.

## Outcome

Both tests are in, and `reap --all` behaves as before. The change was made by
hand, not through a relais run: two tests and one parameter.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=be7c40ead2f9 -->
