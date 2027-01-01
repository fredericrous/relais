---
status: done
branch: prog/fleet-orchestrator/dotted-lamp-a-signal-during-the-board-fetch-s-rev-parse-stil
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/dotted-lamp-a-signal-during-the-board-fetch-s-rev-parse-stil
plan-id: p-01MB9A7M8T0GGEHPXZNQXGNKQN
---
# Signal during fetch rev-parse

## Review panel
📍 relais · 1 phase · 391 words · next: implement Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Verdicts:** 4 approve; codex approve-with-changes, 1 carried; words 333 → 391 (×1.17).
👉 **Decide:** none — approve if a pending-signal check before the fetch is enough.
**Changed by review:** the test now fails on unfixed code; it pins which `rev-parse` hung.

## Picture
```
git rev-parse --git-common-dir   <- signal lands here
        |
        v
signal pending? -- yes --> return Interrupted, no fetch starts
        |
        no
        v
git fetch (as today)
```
A pending signal now stops the run between the two git processes.

## Goal
A Ctrl-C or SIGTERM that lands while `programme stranded` runs `git rev-parse --git-common-dir`, just before the board fetch, no longer starts that fetch.
Today the cancelled `rev-parse` is kept as "no git directory" and the fetch starts anyway.

## Non-goals
- The ref-lock sweep, the fetch's grace and its wall are unchanged.
- Signals during any other command of the pass.

## Code review
- relais: backend, lang:rust, unix (tui left out: no output line changes)

## Behaviour
In `fetch_board`, after `common_git_dir` returns and before the fetch is spawned, a pending deferred signal returns `CommandError { program: "git", argument: "fetch", end: CommandEnd::Interrupted }`.
No `git fetch` process starts, no ref lock is looked for (none was taken), and the run ends as an interrupted fetch does today: exit 128 + signal, `greenlift: interrupted; no further step was started`, no `failed` or `next:` line.
The check reads `interrupt::pending()`, so it also covers a signal that lands after `rev-parse` ended and before the fetch's spawn; one that lands after the check is ended by the fetch's own cancel, as today.

## Phases
- [x] Phase 1 — return interrupted before the fetch, with a test through the binary: `crates/greenlift/src/cli/programme/stranded/repository.rs`, `crates/greenlift/tests/programme_stranded.rs`, `features/stop-a-running-command.md`, `changes/stranded-no-fetch-after-signal.md`

## Verification
- New test in `programme_stranded.rs` (SIGINT and SIGTERM): a stub `git` on `PATH` hangs when its arguments are exactly `rev-parse --git-common-dir` and logs every `fetch` call to a file before passing it on; greenlift is signalled by its pid alone (`signal_once_hung`). Expected: exit 130 / 143, the hung stub gone, `widget: fetching origin` (so the hung call is the one before the board fetch), the `interrupted` line, no `failed`, no `next:`, no `could not look for ref locks` line, no fetch logged, `assert_nothing_mutated`.
- The same test run against the unfixed `repository.rs` fails on the `could not look for ref locks` line. The fetch log alone proves nothing: the unfixed fetch is spawned with the cancel already raised and may get SIGTERM before the stub logs it.
- `cargo test -p greenlift --test programme_stranded` and clippy pass; the workspace suite is the push gate's and CI's.

Observed 2027-01-01: the new SIGINT and SIGTERM tests pass; with `repository.rs` from before the fix both fail on `could not look for ref locks` (run before the rebase). On main at `ebc01d5782` plus the fix, 29 of 29 tests pass. The relais run `run-66406df333541-139e` ended `budget_exhausted` with `pre-commit-cargo-test` still queued, so the session that held it left the landing to a relaunch, which reran the file (pass) and landed the candidate by hand.

Observed on `f907f81bc6`: `programme_stranded` 29 of 29; `cargo clippy -p greenlift --all-targets -- -D warnings` clean; the commit gate passed 30 checks. With the pending-signal check disabled on the rebased `11e86f695b` plus the constructor change, both new tests fail on `could not look for ref locks`.

## Implementation review
- implementation-review: approve-with-changes, then Delta approve-with-changes; count, wording and path fixed; plan record added here. 97k + 35k.
- backend, lang:rust, unix: approve-with-changes (low wording and naming), then Delta approve. 174k + 61k.
- Relaunch, final tree: implementation-review approve-with-changes, Delta the same; comment fixed, plan closed, gate results recorded. 134k, 71s.
- Relaunch: backend, unix approve; lang:rust approve-with-changes (one constructor), fixed, Delta approve. 178k, 81s.

## Full reviews (reference)
- backend round 1: approve-with-changes (test did not discriminate; prove the hang point). Round 2: approve. 54k + 40k tokens.
- lang:rust round 1: approve-with-changes (test did not discriminate). Round 2: approve. 51k + 44k.
- tui round 1: approve-with-changes (Picture quoted an unprinted message). Round 2: approve. 34k + 17k.
- unix round 1: approve-with-changes (test did not discriminate). Round 2: approve. 51k + 17k.
- codex: approve-with-changes, one low: the unfixed run may fail on the ref-lock line or on a logged fetch, not on that line only. Carried into implementation.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=6e92c66dd04d -->
