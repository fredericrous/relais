---
status: active
ticket: relais:fleet-orchestrator/tart-finch-the-stranded-pass-fenced-here-reports-the-launch
branch: prog/fleet-orchestrator/tart-finch-the-stranded-pass-fenced-here-reports-the-launch
repos: [relais]
adrs: [ADR-0122]
plan-id: p-01MB2J6JVKZDPM6HBM9RZ6AG3A
---
# The stranded pass says the launch records it skipped

## Review panel

📍 relais · 1 phase · 1 release · 487 words · next: implement phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6); codex (high).
**Verdicts:** 3 approve, 1 approve-with-changes; 2 carried, codex's 1 included; words 404 → 487 (×1.21).
none — approve if naming the unread file on stderr is the whole ask.
**Changed by review:** `fenced_here` returns its lines, `holds` prints; the skipped line says its effect; the feature file joins phase 1.
📄 Full reviews: [reviews](2026-12-30-stranded-says-skipped-launches.reviews.md)

## Picture

```
 launch record --read--> fenced_here --> held / free / unknown
                             |
          skipped or unread  +--> stderr, once per pass   (new)
```

A launch record the pass cannot read used to leave a branch unknown in
silence; after this plan it is named on stderr with its cause.

## Goal

From jade-grouse (PR #1634): `fenced_here` in
`crates/greenlift/src/cli/programme/stranded/repository.rs` answers `None`
(unknown) when the launch records cannot be read or one was skipped, and says
nothing, so nobody learns which file holds a branch back.

## Behaviour

The pass says on stderr, when `fenced_here` meets them, whatever `--quiet` says (as the pass's other
causes do):

- each record in `ProgrammeLaunches::skipped`, also when the ticket has another
  readable record, since the skipped one may be its latest launch:
  `greenlift: stranded: skipped launch record <entry>; a ticket with no readable record waits`,
  `<entry>` being the `skipped` string as `read_programme` wrote it (its path,
  then why);
- a launches directory that cannot be read:
  `greenlift: stranded: launch records not read: <dir>: <error>`;
- a fence marker that cannot be read:
  `greenlift: stranded: fence marker not read: <path>: <error>`.

The launches directory is shared by every repository and read once per ticket
branch, so each distinct line is said once per pass: the set of lines said
lives in `Context`, beside the state directory, and `FleetHold` borrows it.
`fenced_here` prints nothing: it returns its lines beside its answer, and
`FleetHold::holds` is the one place that drops those already said and prints
the rest.
What `fenced_here` answers does not change, nor do stdout and the exit code.

## Phases

- **Phase 1** (`crates/greenlift/src/cli/programme/stranded/repository.rs`,
  `crates/greenlift/src/cli/programme/stranded.rs`,
  `crates/greenlift/src/cli/programme/stranded/repository/tests.rs`,
  `crates/greenlift/tests/programme_stranded.rs`,
  `changes/stranded-says-skipped-launches.md`,
  `features/work-programme-tickets.md`): the lines above, their tests, the
  release note and, beside the feature's rule on a branch the pass cannot
  judge, that the pass names what it could not read.

## Verification

- `cargo test -p greenlift --test programme_stranded`: a new test runs the
  binary with `--quiet --dry-run` over two repositories, two ticket branches
  each, with one broken `*.launch.json` in the state directory: the record's
  path is on stderr exactly once. A second puts a file where the launches
  directory belongs: `launch records not read` is said exactly once.
- `cargo test -p greenlift --bin greenlift stranded`: a unit test of
  `fenced_here` checks the lines it returns and that its answers are unchanged: a skipped
  record beside a readable one (`Some(false)`, said), a skipped one alone
  (`None`, said), a marker made unreadable by a file where the programme's
  directory belongs (`None`, said; unix only), nothing wrong (silent).
- Without the change the new tests fail (the lines removed, then restored).
- `cargo fmt --check`, `cargo clippy -p greenlift --all-targets -- -D warnings`.

## Non-goals

No change to which branches are held, and none to `read_programme` or its
other callers.

## Code review

- relais: backend, lang:rust, unix (tui left out: three stderr lines, no screen)

## Decision log

- 2026-12-30: relais run `run-663d21eef0dfd-14089` ended `budget_exhausted`. Its
  candidate no longer applies: PR #1688 made `fenced_here` a method that reads a
  programme's records once. The change was ported by hand while merging main, so
  no `verify` run on the old candidate.
- The directory line is main's own (`<repo>: launch records of <slug>: <error>`,
  once per programme), kept as it is; this plan's wording and test for it are
  dropped. `decided-by: agent (ADR-0080)`.
- `fenced_here` no longer returns its lines: `FleetHold::say_once` is the one
  place that prints, and the unit tests read the set it fills.

## Implementation review

- Round 1 on the earlier tree (before the merge): approve-with-changes, its
  profiles approve. The merged tree is reviewed afresh.

## Outcome

On the tree merged with main:

- `cargo test -p greenlift --test programme_stranded`: 15 passed, 0 failed.
- `cargo test -p greenlift --bin greenlift stranded`: 19 passed, 0 failed.
- `say_once` printing nothing: the binary test and both unit tests fail, no
  other. `say_once` printing each time: the binary test fails. Restored.
- `cargo fmt --check` and clippy with `-D warnings`: exit 0.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=efe9cdb670e2 -->
