---
status: done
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
- a launches directory that cannot be read: main says it already (PR #1688),
  once per programme, and this plan leaves that line as it is;
- a fence marker that cannot be read:
  `greenlift: stranded: fence marker not read: <path>: <error>; its ticket branch waits`.

The launches directory is shared by every repository and read once per
programme, so each distinct line is said once per pass: the set of lines said
lives in `Context`, beside the state directory, and `FleetHold` borrows it.
`FleetHold::say_once` is the one place that drops a line already said and prints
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
  path is on stderr exactly once.
- `cargo test -p greenlift --bin greenlift stranded`: unit tests check the lines
  said and that the answers are unchanged: a skipped record beside a readable one
  (`Some(false)`, said), a skipped one alone (`None`, said), a marker made
  unreadable by a file where the programme's directory belongs (`None`, said;
  unix only), nothing wrong (silent).
- The built binary over the real repositories with a throwaway state directory:
  the two lines on stderr, none when nothing is wrong.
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
- `fenced_here` does not return its lines, as the panel had asked: on main it is
  a method that already prints its read error, and it reads the records once per
  programme, so returned lines would need a second channel through that cache.
  `FleetHold::say_once` is the one place that prints them, and the unit tests
  read the set it fills. `decided-by: agent (ADR-0080)`.
- A permanently broken record is named again on each pass, in `stranded.log` too,
  as the pass's other causes are: it is what the ticket asks to see.

## Implementation review

- implementation-review (opus): approve-with-changes, 86k, 26 s. Fixed: observed runs recorded, mutation wording, stale plan sections, status, two doc comments.
- backend approve (61k, 29 s); lang:rust approve (49k, 19 s); unix approve (39k, 20 s): no finding.
- Delta after the fixes and a merge of main (opus): approve, 33k, 23 s.
- An earlier round, before the merge with main, had passed too.

## Outcome

The built `greenlift programme stranded --quiet --dry-run --repo relais`, state in
a throwaway directory, each exit 0:

| Input | Expected on stderr | Actual on stderr |
|---|---|---|
| `launches/bb02.launch.json` holds `not json` | the record, once | `greenlift: stranded: skipped launch record <state>/launches/bb02.launch.json: not read: expected ident at line 1 column 2; a ticket with no readable record waits`, once |
| a file at `drive/<key>-fleet-orchestrator` | the marker's path | `greenlift: stranded: fence marker not read: <state>/drive/<key>-fleet-orchestrator/fenced-aa07: Not a directory (os error 20); its ticket branch waits`, one line per ticket branch asked |
| neither | nothing | nothing |

- `cargo test -p greenlift --test programme_stranded`: 15 passed;
  `--bin greenlift stranded`: 19 passed; fmt and clippy exit 0.
- `say_once` made to neither print nor record: the binary test and both unit tests
  fail, no other. Made to print a line already said: the binary test fails.
  Restored.
- The two crates' full `cargo test` was cut at 20 min with no failure, inside
  `programme_clear`.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=efe9cdb670e2 -->
