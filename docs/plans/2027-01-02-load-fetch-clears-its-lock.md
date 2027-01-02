---
status: active
branch: prog/fleet-orchestrator/curly-yarn-a-signal-during-the-board-fetch-s-ref-writes-lea
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/curly-yarn-a-signal-during-the-board-fetch-s-ref-writes-lea
plan-id: p-01MBA283EQP7Y59DEQQZ14BZ6S
---
# Load fetch clears its lock

## Review panel

📍 relais · 1 phase · 600 words · next: verify and land (held). Panel: backend (sonnet-5-6).
**Verdicts:** 1 approve-with-changes; 3 carried; words 436 → 600 (×1.38).👉 **Decide:** none — the programme covers it (growth past ×1.25 is review fixes; ADR-0080).
**Changed by review:** failures printed from `fetch_all`; `--no-auto-maintenance`; exit-code test.
Counts: lang:rust, tui, unix in rounds 1–2; codex ran. 📄 Full reviews: `2027-01-02-load-fetch-clears-its-lock.reviews.md`

## Picture

```
git fetch dies of a signal in its ref writes: a 0-byte lock may stay
  board fetch   stranded/repository.rs   swept already (spicy-jar)
  step fetch    reap/fetch.rs            swept already
  reap fetches  reap/fetch.rs            swept already
  load fetch    load/fetch.rs            only named: sweep it (this plan)
```

The load fetch is the only one of the four that leaves the lock behind.

## Goal

When the programme load's `git fetch` dies of a signal and greenlift survives it (a command that
defers signals, its backstop, or `git` alone signalled), no ref lock is left to fail the next
fetch: greenlift removes it, and names any lock it could not remove.

## Non-goals

- The board, step and reap fetches: they already sweep. Nothing in them changes.
- `programme list`, `check` and `waits` do not defer signals, so a Ctrl-C ends greenlift together
  with its `git`: a lock can still be left there, and nothing sweeps or names it. Deferring there changes documented stop
  behaviour (`features/stop-a-running-command.md`); it is a leftover for its own ticket.
- `ids.rs` fetches, `reclaim`'s `quiet_git` fetch and `repos clone`: not among the ticket's four.

## Code review

- relais: backend, lang:rust, unix (tui left out: one stderr line in the wording reap already uses)

## Behaviour

`fetch_origin`'s `git` child that ends by a signal (its own SIGINT from a terminal, greenlift's
SIGTERM or SIGKILL at a deferred signal or the backstop, any other) has the ref locks modified since
2 s before it started removed by `fetch_locks::clear` (`refs/remotes/origin`, `refs/tags`,
`packed-refs.lock`, `packed-refs.new`), a concurrent git's included, as the reap's fetch does. A git
that exits with a code cleans up itself: nothing is removed.

SIGTERM and SIGKILL here reach `git` alone, so the load fetch also passes `--no-auto-maintenance`:
its one descendant that locks refs (`pack-refs`) never starts, and none outlives it to have its
lock removed. Repositories are still maintained by the person's own git commands.

The sweep runs in `fetch_process` right after its wait loop (before `classify` and `stderr_text`,
whose `?` returns early), under its `interrupt::reading()` guard, and writes nothing. The removed
count and `clear`'s failures return in `FetchFailure`; `fetch_all` (`cli/programme/check.rs`) says
them for every failure kind, in repository order, with no guard held:
`greenlift: <repo>: removed N ref lock(s) the stopped fetch left`, and per failure
`greenlift: <repo>: a ref lock may stay: <why>` (this covers `packed-refs.new`, which
`; lock left:` never lists), text control-escaped. An unresolved common git directory sweeps
nothing, as today.

## Phases

- [ ] Phase 1 — sweep the load fetch, test it, state it:
  `crates/greenlift-programme/src/programme/load/fetch.rs`,
  `crates/greenlift/src/cli/programme/check.rs`, `crates/greenlift/tests/programme_drive.rs`,
  `features/stop-a-running-command.md` (the sweep joins the repeat-signal trigger and Rules),
  `changes/load-fetch-clears-its-lock.md`, and the ticket's Resolution in
  `docs/programmes/fleet-orchestrator/curly-yarn-a-signal-during-the-board-fetch-s-ref-writes-lea.md`.

## Verification

- Unit tests on a real `git fetch` from a local origin, SIGINT and SIGTERM: a one-shot
  `reference-transaction` hook at `committed` (set by local `core.hooksPath`) creates an empty
  `refs/remotes/origin/main.lock` git does not know of (the tempfile race) and signals its parent
  `git`. Then the origin gets another commit and `fetch_origin` runs again. Expected: the first
  fails with no lock listed and one removed, no `*.lock` under `.git`, the second succeeds.
  Fails without the change.
- A third: the hook at `prepared` (git ignores its exit status at `committed`) creates
  `refs/remotes/origin/x.lock`, a ref git does not hold, and exits 1, so git exits with a code.
  Expected: `fetch_origin` fails with git's own error, none removed, `x.lock` listed and still there.
- The drive's up-front-fetch test also creates `refs/remotes/origin/x.lock`: exit 130, that file
  gone, the `removed 1` line said, `refs/held.lock` (outside the swept roots) still named.
- `cargo test -p greenlift-programme -p greenlift` passes.

## Implementation review

- implementation-review: rework (2 blocking: coded-exit sweep, `_` arm; 1 SPEC) fixed; delta approve-with-changes, 120k+53k.
- backend: approve-with-changes, delta approve. lang:rust: approve-with-changes, delta approve. unix: delta approve-with-changes.
- deliberate: `try_wait` branch unswept (carried); no test reaches "may stay" lines; silent sweep (plan panel).
- deliberate: wording, after the Delta: the change note names `list`, `check`, `waits`; `show`, `frontier`, `graph`, `claim`, `next` fetch the same way.

## Handoff

2027-01-02. Code is on the branch; Phase 1 still lacks the ticket's Resolution, and no PR is open.
Held: relais run `run-6640ccaf7d6eb-12cb1` ended `blocked (baseline_unrunnable)`: the base checks
passed the 1800 s wall on a loaded host. Its `plugin-test` had 1395 passed, 1 failed
(`ipc::tests::a_missing_endpoint_is_not_found_and_a_stale_one_is_refused`, which passes alone).

Observed so far:
- `cargo test -p greenlift-programme --lib load::`: 82 passed (SIGINT, SIGTERM and coded exit).
- drive up-front-fetch test: 1 passed.
- The full `cargo test -p greenlift-programme -p greenlift` was not run in full by this session.

Next: run the full checks, write the Resolution (board: spicy-jar #1887; step and reap:
`bbd72a98bf`; load: this branch), close the ticket, open the PR.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=2f03bd3bbd3b -->
