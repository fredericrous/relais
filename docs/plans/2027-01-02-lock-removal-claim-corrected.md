---
status: done
branch: prog/fleet-orchestrator/vacant-harp-the-stranded-doc-comment-says-sigterm-always-rem
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/vacant-harp-the-stranded-doc-comment-says-sigterm-always-rem
plan-id: p-01MBA2VRGF2TAC1ASXNVWFDZC1
---
# Lock removal claim corrected

## Review panel

📍 relais · 1 phase · 424 words. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (gpt-6-astra).
**Verdicts:** 3 approve-with-changes, 1 approve; 4 carried (1 codex); words 363 → 424 (×1.17).
👉 **Decide:** none — the programme covers it (ADR-0080).
**Changed by review:** phrase count replaces grep; re-check after curly-yarn; SIGKILL wording.

## Picture

```
git fetch is signalled           lock files after git ends
  SIGKILL            ─────────▶  stay
  SIGTERM / SIGINT   ─────────▶  removed, EXCEPT one taken during the ref
                                 writes, which can stay as a 0-byte *.lock
```

Today the docs drop the "except".

## Goal

Every sentence that says git removes its lock files on SIGTERM or SIGINT also names the window
where one can stay: a signal during the ref writes can leave a 0-byte lock.

## Non-goals

- No behaviour change: only comments, prose and unreleased changelog fragments.
- Sweeping the load fetch's lock: ticket `curly-yarn`, in progress in another session.
- Test comments in `programme_stranded.rs`: they describe a hook at `prepared`, where git does
  remove the lock, so they are true.

## Code review

- relais: lang:rust (backend, unix, tui left out: comment and prose only)

## Behaviour

Evidence for the window: the closed ticket `zen-knoll` (greenlift PR #1888) signalled a plain
`git fetch` from a local bare origin at its first lock and found one empty lock in 17 of 50 runs
with SIGTERM and 20 of 50 with SIGINT.

Each corrected sentence says: git removes its lock files on SIGTERM and SIGINT, except that one of
these signals during its ref writes can leave a 0-byte lock; on SIGKILL it removes none. Where greenlift sweeps after
that fetch (board, reap and base fetches: they sweep after a death by a signal), the sentence may
say so. It says nothing new about a fetch greenlift does not sweep. "Each corrected sentence" is
edited in place; no paragraph is rewritten.

## Phases

- [x] Phase 1 — correct the sentences in
  `crates/greenlift/src/cli/programme/stranded/repository.rs` (`output`, `fetch_board`),
  `crates/greenlift-core/src/procs.rs`, `crates/greenlift-core/src/procs/session_kill.rs`,
  `crates/greenlift-programme/src/programme/fetch_locks.rs`,
  `crates/greenlift-programme/src/programme/reap/fetch.rs`,
  `crates/greenlift-programme/src/programme/load/fetch.rs`, `docs/SPEC.md` (the **Fetch.**
  paragraph), `features/stop-a-running-command.md`,
  `changes/stranded-fetch-stops-gracefully.md`, `changes/board-fetch-clears-stale-lock.md`,
  and write the ticket's Resolution.

## Verification

- Each corrected sentence contains the words "ref writes", kept on one line. `git grep -c "ref writes"`
  over the ten files Phase 1 names lists all ten, with at least 2 for `features/stop-a-running-command.md`
  (its guarded-read and board-fetch bullets). A missing file or a lower count is an uncorrected claim.
- Read each hit: it limits the removal to SIGTERM and SIGINT and says a 0-byte lock can stay.
- `git diff` on the `.rs` files shows comment lines only.
- Before merge, rebase on `origin/main`; if `curly-yarn` has landed, reread each corrected sentence
  against its sweep and rerun the count above.
- `cargo fmt --check` and `cargo doc -p greenlift -p greenlift-core -p greenlift-programme --no-deps` pass.
- `relais programme check docs/programmes/fleet-orchestrator` exits 0.

## Verification results

- "ref writes" count: all ten files listed; 2 each in `repository.rs` and the feature file, 1 in the others.
- `.rs` diff: 0 non-comment lines. `cargo fmt --check` and `relais programme check` exit 0.
- `cargo doc` (three packages) exit 0, with private-link and unresolved-link warnings in `greenlift`, `-core` and `-programme`.
- After the comment rewraps: same count, `cargo fmt --check` and `cargo doc` (three packages) exit 0.
- `curly-yarn` was not on `origin/main` at the check (2027-01-02); recount after it lands.
- relais `run-6640ce1a8d17d-5e2a` ended `budget_exhausted` in `pre-commit-cargo-test`. Relaunched session: rebased on `9b8af46275`, count, `.rs` diff, `cargo fmt --check` and `relais programme check` repeated with the same results; no successor run. Project mode `rnd` runs no test gate before the push.

- Read of the 12 hits in the ten files: each limits removal to SIGTERM and SIGINT and says a 0-byte lock can stay.

## Implementation review

- implementation-review: approve-with-changes, two Deltas, last approve (91k+33k+30k). Fixed: results, status, notes, commas.
- lang:rust: approve-with-changes, two Deltas, last approve (45k+19k+18k). Fixed: three spliced sentences, two commas.

## Full reviews (reference)

- backend (sonnet-5-6): approve-with-changes twice. Round 1: verification grep missed claims (high, applied); no re-check after `curly-yarn` (applied). Round 2: 2 hits for `repository.rs` (low, carried). 40k + 31k tokens.
- lang:rust (sonnet-5-6): approve-with-changes twice. Same grep gap; `cargo doc` left out `greenlift` (applied). Round 2: `repository.rs` count (carried). 41k + 31k.
- tui (sonnet-5-6): approve-with-changes, then approve. SIGKILL exception wording (applied). 30k + 17k.
- unix (sonnet-5-6): approve-with-changes twice. Same three findings; `repository.rs` count (carried). 34k + 29k.
- codex (gpt-6-astra): approve-with-changes. The map's keen-silo fold line and keen-silo's Resolution state the claim unqualified (medium, carried: dated records of one experiment, and a ticket session edits neither the map nor another ticket).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=0805556ffa7d -->
