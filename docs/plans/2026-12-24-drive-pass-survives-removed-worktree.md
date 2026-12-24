---
status: done
branch: prog/fleet-orchestrator/bare-farm-pass-survives-removed-worktree
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/bare-farm-pass-survives-removed-worktree
plan-id: p-01MAM1AYT7SES4BM6ZZ101Q12T
---
# Drive pass survives a removed worktree

## Review panel
👉 **Decide:** none — approve if driving from the main checkout, never from a ticket's worktree, is right.
📍 relais · 2 phases · 1 PR · next: Phase 1. Panel: backend, rust, tui, unix (sonnet-5-6). ⚠ codex: usage limit until 2026-12-26.
**Changed by review:** the argument is made absolute first; only a gone worktree falls back; `reap --all` is covered too.
**Verdicts:** round 1: 4 approve-with-changes; round 2: 2 approve, 2 approve-with-changes (applied, backend re-ran); words 778 → 1059 (×1.36, high findings and wrong statements exempt); remove 0, merge 0.
📄 Full reviews: [2026-12-24-drive-pass-survives-removed-worktree.reviews.md](2026-12-24-drive-pass-survives-removed-worktree.reviews.md)

## Picture

```
today                                after this plan
-----                                ---------------
list maps                            list maps
  '--> target = relais-wt-f179         '--> target = main checkout
          |                                    |
   (worktree removed)                   (worktree removed)
          |                                    |
pass: git in relais-wt-f179          pass: git in main checkout
          '--> drive failed                    '--> tickets launched

worktree removed during the listing itself (after this plan)
  choose:   git log fails, .git gone --> that checkout is skipped
  eligible: load fails, .git gone    --> main checkout's copy is loaded
```

A pass used to start its first git in the worktree the listing chose; after
this plan it starts in the main checkout, which no ticket teardown removes.

## Goal
A worktree removed while `relais programme drive --all` (the tick) lists or
reads the maps no longer costs its programme the pass: the pass drives the
programme's tickets from the main checkout and origin.

## Cause
Seen on 2026-12-22/23 in the tick's pane, kept in the transcript of session
d270da56: `relais/follow-ups: drive failed: programme: git failed in
/…/relais-wt-f179/docs/programmes/follow-ups: spawn: No such file or
directory`; the same for `relais-wt-t64` (homelab-offload) and
`greenbelay-wt-t100` (greenbelay follow-ups).

- `eligible` (`drive/eligible.rs`) lists the maps once per tick. For a map
  whose newest local work sits in a ticket's worktree it stores
  `one.dir()`, a path inside that worktree, as the pass's `Target.dir`.
- Passes run one after another, so minutes can go by. The ticket merges and
  its worktree is removed.
- `claim_target_read` (`claim_cli.rs`) then runs `main_checkout(&base)`: `git
  rev-parse --git-common-dir` with that path as its cwd. That is the read that
  fails. The path serves nothing else: the map is then read from the main
  checkout's `docs/programmes/<slug>`.

Two shorter windows, found by reading, lose the map in the listing itself:
- `choose` (`load/checkout.rs`) runs `git log` in the worktree
  (`local_work`), whose failure makes the slug `unreadable`;
- `eligible` loads the map from the worktree's files.

One more path to the same read: on 2026-12-13 `blue-factory/follow-ups`
failed in `<main checkout>/docs/programmes/follow-ups`, a map that origin
held and the main checkout's disk did not. The `launches` probe takes that
directory as `--dir`, and `claim_target_read` uses it as a cwd.

## Non-goals
- Who removes a worktree whose session still holds its claim (follow-ups
  linen-hive).
- One deadline over a pass's reads (t68), and killed probes' git children
  (t69).
- `list` and `next` on a worktree removed mid-read: they say so and the next
  call answers.
- Which copy of a map a pass reads: still the main checkout's resolution.

## Code review
- relais: backend, lang:rust (unix, tui left out: no flag changes; the lines `reap --all` prints go to stderr)

## Behaviour
- The pass gets the repository's main checkout as its directory, never a
  linked worktree.
- `claim_target_read` asks git for the main checkout from the checkout a
  `<checkout>/docs/programmes/<slug>` argument names, not from the programme
  directory, which may be absent on disk. The argument is made absolute
  (`std::path::absolute`) before it is split, since `drive <slug>` passes the
  relative `docs/programmes/<slug>`; an argument of another shape is used as it
  is. Which map is read is unchanged.
- A checkout whose local work cannot be read and whose `.git` is then gone
  (tested after the failure, never before the git call) is skipped, as `linked_worktrees` already leaves out one gone before the listing.
  A git failure in a checkout that still exists stays an error.
- A map whose worktree copy cannot be loaded because that worktree is gone or
  going (its `.git` is missing after the failure, or the failure is a file not found) is loaded again as the
  main checkout resolves it, which is what its pass reads. A copy still on disk
  that does not load is reported as today (`cannot drive <dir>: <error>`). Git
  out of file descriptors stays an error, and so does a failure of the main
  checkout.
- `programme reap --all` collects the same paths and resolves them later. It
  still loads each from the listed directory, and from the main checkout's only
  when that worktree is gone, by the same test. Its `running` probe is always
  given the main checkout's directory, which is what the probe reads.
- `reap --all` prints what the listing skipped, and exits 1 when a map was left
  out for it.
- No new output line for a removed worktree: it holds no work to report. One
  only partly gone is named on stderr.

## Phases
- [x] Phase 1 — tests first, then the fix.
  `crates/relais/tests/programme_repos.rs`: `drive --all` with a `git` wrapper
  first on `PATH` that removes the ticket worktree at one chosen call: during
  `choose`'s `git log`, after it (so `eligible`'s load fails), and after that
  load's `rev-parse` (the observed failure). Each asserts exit 0 and
  `alpha/p: launched t1`, and that the worktree is gone, so the wrapper's
  trigger fired. Plus: a map that origin holds and the main checkout lacks;
  `drive p` without `--dir` from the checkout root; a worktree still on disk
  whose `git log` fails, and one whose copy cannot be read, each still
  printing `cannot drive` with a non-zero exit; and `reap --all` with the
  worktree removed after the listing, which exits 0 with no `relais: reap` error
  line, and on a map held only in a linked worktree, which still exits 0. Then
  `crates/relais/src/cli/programme/drive/eligible.rs`,
  `crates/relais/src/cli/programme/reap.rs`,
  `crates/relais/src/cli/programme/claim_cli.rs`,
  `crates/greenlift-programme/src/programme/load/checkout.rs`,
  `crates/greenlift-programme/src/programme/load/origins.rs`.
- [x] Phase 2 — `docs/SPEC.md` §31 (one sentence on a worktree removed while
  it is read), a fragment under `changes/`, and the ticket's Resolution in
  `docs/programmes/fleet-orchestrator/bare-farm-pass-survives-removed-worktree.md`.

## Decision log
- 2026-12-24 — the pass is given the main checkout instead of catching the
  failed spawn, because it reads nothing from the worktree path; a retry would
  keep the race. decided-by: agent (ADR-0080)
- 2026-12-24 — the missing programme directory (2026-12-13) is fixed here,
  because it is the same read in the same function.
  decided-by: agent (ADR-0080)
- 2026-12-24 — Phase 1 was written by hand: `relais run` refused it twice before
  starting (`native_unpriced`: no price for claude-opus-5-6; follow-ups f296).
- 2026-12-24 — the reload lives in `load/origins.rs`, beside `resolve`, because
  `child-cycles-programme` refuses the cycle it made in `load/source.rs`.

## Verification
- The removed-worktree, origin-only and removed-worktree `reap --all` tests
  fail on the code before the fix, the third race test with the observed
  `git failed in …/docs/programmes/p: spawn: No such file or directory` →
  observed: 5 failed, that message included; the 4 guards passed.
- They pass after the fix; the guards (a worktree still on disk, `drive p`
  without `--dir`, `reap --all` on a worktree-only map) pass before and after →
  observed: 24 of 24 in `programme_repos`, two more added by the review.
- `relais programme drive p --dry-run` from a repository root with no `--dir`
  → exit 0 → observed as the test `a_named_drive_reads_its_relative_default_directory`,
  and by hand on `fleet-orchestrator`: exit 0.
- Smoke check only (it does not reproduce the race): `relais programme drive
  --all --dry-run 2>&1` built from the branch, on this host's real root, prints
  no `git failed in` line → observed: exit 0, none. The orchestrator was stopped
  by the person, so it exercised the listing and not the passes.
- The project's gates pass at commit → observed: 32 checks passed;
  `greenspotter-size` warns on `eligible` (101 lines, as before this change).

## Implementation review
- implementation-review (opus): approve-with-changes, then approve-with-changes, then approve (117k + 52k + 42k tokens). Fixed: `reap --all` notes and exit code.
- backend (sonnet): approve-with-changes three times (78k + 34k + 33k). Fixed: half-removed worktree, note on fallback.
- backend, last low finding: no test pins `reap --all`'s exit 1 for a failed listing. Deliberate: raised by the confirming delta; reported as a follow-up.
- lang:rust (sonnet): approve-with-changes twice, then approve (60k + 39k + 26k). Fixed: `try_exists`, `MapRef`, typed path error.

## Outcome
Shipped: a drive pass and `reap --all` survive a ticket worktree removed under
them, and a map only origin holds is driven. The surprise: the failing read was
neither of the two found by reading the listing code; the tick's own line, kept
in a session transcript, named the directory. Not shown on this host: a real
tick pass over a removed worktree, since the orchestrator is stopped.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=71b3dbfa9c34 -->
