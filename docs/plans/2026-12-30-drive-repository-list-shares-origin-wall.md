---
status: done
branch: prog/fleet-orchestrator/lush-toad-the-drive-s-repository-list-reads-origins-outsid
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/lush-toad-the-drive-s-repository-list-reads-origins-outsid
plan-id: p-01MB2WXNXXTCK20MQ33XV73Y0J
---
# The drive's repository list shares the origin wall

## Review panel
📍 relais · 1 phase · 1 release · 752 words · next: Phase 1. Panel: backend, lang:rust, tui, unix.
**Verdicts:** 2 approve, 2 approve-with-changes; 3 carried; words 584 → 752 (×1.29, the growth fixes the blocking serial read).
👉 **Decide:** none — a programme ticket, landing on the map's approval.
**Changed by review:** listing reads side by side; the known-checkout skip is dropped; one phase.
📄 Full reviews: [2026-12-30-drive-repository-list-shares-origin-wall.reviews.md](2026-12-30-drive-repository-list-shares-origin-wall.reviews.md)

## Picture

```
drive pass (one gate, 30 s origin wall, one answer per checkout)
  1 Cloner::sync -> Repos::refresh   every checkout asked together (one 30 s)
  2 eligible -> load::origins        h1 h2 h3 known: nothing asked again
  3 claim / launch / capacity        told h1..h3: nothing asked
```

Before: step 1 asked each checkout through its own 20 s probe, outside the
gate, so a hung checkout was asked by the listing and again by step 2.

## Goal
A real `drive --all` lists its repositories (`Cloner::sync`, which writes
`orchestrator/repos.json`) by reading each checkout's origin with a plain
20 s probe, outside the gate whose 30 s wall the pass shares with its
`claim`, `launch` and `capacity` children (urban-hound). A hung checkout is
asked twice by the drive, and three hung ones cost the listing 60 s before
the pass's own wall. After this change the listing reads origins through
the pass's gate: one wall for the pass, each checkout asked at most once.

## Non-goals
- No change to the wall's value, its printed line or the fail-closed rule
  for names.
- `reclaim`'s own origin probe (`reclaim/repository/gates.rs`) and every
  path outside a drive's listing keep their probe.
- No change to what the list records. A symlink is still not listed.

## Code review
- relais: backend, lang:rust, unix (tui left out: no command line or output changes)

## Behaviour
- `Cloner::sync` takes the pass's gate. `Repos::refresh` takes the origin
  reader as a function of the checkout path; the drive passes one that reads
  through `load::origin_url(gate, path)`, which is `read_origin`: the shared
  wall, the per-command answer, the inherited unread checkouts.
- `refresh` reads every present checkout that is not a symlink, side by side
  (`par_map`, the reader is `Sync`), as `read_origins` does: a hung one no
  longer spends the wall before the others start, and every healthy answer is
  in the gate before the name resolution asks. It drops its skip of a known
  checkout whose `.git/config` is older than the list: the reads are cheap and
  memoised for the pass, and a checkout left unread is read again next pass
  instead of being dated over by the list.
- `load::origin_url` trims stdout and answers `None` for an empty URL, as
  `origin_of` does.
- A checkout whose read times out, is refused by the spent wall, or exits
  non-zero answers `None`: it keeps the entry it has, as a failed probe did.
- The checkouts the listing timed out on are in `gate.origins_unread()`, so
  the drive's one `origin reads stopped` line names them and the children
  are told them, as for a name read.
- Healthy checkouts read by the listing are not read again by the name
  resolution of the same pass.
- A deferred SIGINT or SIGTERM still ends the read under way (`cancel()` is
  the interrupt flag) and writes no list.

## Phases
- [x] Phase 1 — `load::origin_url`, `Repos::refresh` takes a reader,
  `Cloner::sync` takes the gate, tests, release note, ticket Resolution:
  `crates/greenlift-programme/src/programme/load.rs`,
  `crates/greenlift-programme/src/programme/load/origins.rs`,
  `crates/greenlift-programme/src/programme/repos.rs`,
  `crates/greenlift-programme/src/programme/repos/tests.rs`,
  `crates/greenlift-programme/src/programme/reclaim/repository/tests.rs`,
  `crates/greenlift/src/cli/programme/repos.rs`,
  `crates/greenlift/src/cli/programme/drive/tick.rs`,
  `crates/greenlift/tests/programme_drive.rs`,
  `changes/drive-repository-list-shares-origin-wall.md`,
  `docs/programmes/fleet-orchestrator/lush-toad-the-drive-s-repository-list-reads-origins-outsid.md`

## Decision log
- 2026-12-30 — Pass the reader as a function rather than the gate into
  `Repos::refresh`, so its unit tests keep their real-git runner and the
  list stays free of the load module. decided-by: agent (ADR-0080).
- 2026-12-30 — Round 1 (all four seats): a serial listing would let one hung
  checkout spend the wall for every other read. `refresh` reads side by side
  and no longer skips known checkouts, which also closes the dated-over case
  backend and tui raised without holding the list back. decided-by: agent
  (ADR-0080).

- 2026-12-30 — Also changed beyond Phase 1's paths: `docs/SPEC.md` (the
  list's paragraph) and `features/work-programme-tickets.md` (one rule), at
  implementation review's request. Both, and the code comment, state the
  limit the Behaviour leaves out: reads run eight at once (`par::PARALLEL`),
  so eight hung checkouts sorting first spend the wall and the checkouts after
  them keep their entries until a later pass reads them.

## Verification
- Phase 1: `cargo test -p greenlift-programme --lib repos` → the refresh
  tests pass with the runner wrapped in a reader; a real-git test of
  `load::origin_url` → the URL with no newline, `None` with no `origin`.
- Phase 1: `a_passs_children_ask_no_checkout_whose_origin_it_could_not_read`
  run with plain directories (no symlinks) → each hung checkout appears once
  in the fake git's log, asked by `programme drive`. Before the change the
  plain-directory case shows two entries per checkout. A healthy, unlisted
  checkout sorting after `h3` is asked once and is in `repos.json`.
- The four origin signal tests (`cargo test -p greenlift --test
  programme_drive origin`) still pass: a SIGINT during the listing's hung
  read ends the drive and its git, and writes no list. The listing cases no
  longer assert that `h2` is never asked: the reads are side by side.
- Clippy on both crates, `-D warnings`.

Observed, 2026-12-30, on the branch rebased over 3b6bdf36f1:
- `cargo test -p greenlift-programme --lib -- origin_url repos::
  reclaim::repository` → 65 passed, among them
  `origin_url_is_the_trimmed_url_read_once_per_command`; after the review
  fixes `… repos::` → 30 passed, with `a_checkout_left_unread_keeps_its_entry`
  and `a_changed_origin_is_listed_again` (config dated an hour before the
  list).
- `cargo test -p greenlift --test programme_drive -- origin hung_plain` → 7
  passed: `a_drive_asks_each_hung_plain_checkout_once`, the symlink case, the
  four signal tests and the dry-run wall test.
- Before: with the listing reading through a gate of its own
  (`Gate::new(4)`, outside the pass's wall), the plain-directory test fails:
  `h1` asked twice, both times by `programme drive`.
- `cargo clippy -p greenlift-programme -p greenlift --all-targets -- -D
  warnings` → clean; `cargo doc -p greenlift-programme` → no warning in the
  changed files.

## Implementation review
implementation-review: approve-with-changes, then Delta approve-with-changes; doc limit, test setup, SPEC and feature rule fixed; plan closed here (126k, 65 s; 51k, 25 s).
backend: approve-with-changes, then Delta approve; limit named, `None` keeps-entry test added (95k, 47 s; 20k, 19 s).
lang:rust: approve-with-changes, then Delta approve; doc reworded, private doc link removed (74k, 54 s; 17k, 14 s).
unix: approve-with-changes, then Delta approve; limit stated; deliberate: no unlisted-first order, eight hung unlisted would still block (74k, 49 s; 20k, 8 s).

## Outcome
The drive's list of repositories reads origins through the pass's gate, side
by side, and no longer skips known checkouts: each hung checkout is asked once
per pass, and healthy answers are reused by the name resolution. Not done:
a listing that reaches checkouts behind eight hung ones.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=768db1a7c26b -->
