---
status: done
branch: prog/fleet-orchestrator/oaken-ranch-a-tick-on-unmigrated-state-sees-no-claims-and-co
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/oaken-ranch-a-tick-on-unmigrated-state-sees-no-claims-and-co
plan-id: p-01MB3ZQHEV19RW5S1KXTZ6PQSE
---
# A tick on unmigrated state starts nothing

## Review panel

👉 **Decide:** none — approve if a refused pass beats a warning (ADR-0080, agent).
**Changed by review:** `doctor` names the refusal; `migrate` sets launchd's log aside; stronger test controls.
📍 relais · 2 phases · 1 release · 656 words · next: Phase 1. Panel: backend, lang:rust, tui, unix, codex.
**Verdicts:** 2 approve, 2 approve-with-changes; 3 carried (backend, unix, 2 codex low/medium); words 424 → 656 (×1.55).
📄 Full reviews: [sidecar](2026-12-30-tick-refuses-unmigrated-state.reviews.md)

## Picture

```
~/.local/state/relais/     live claims, not migrated
~/.local/state/greenlift/  absent, or without them

greenlift programme tick | drive
        |
        v
relais dir beside the default one, no override?
   yes -> say why, exit 3, write and start nothing
   no  -> the pass runs as today
```

The picture shows where the new check sits: before anything a pass does.

## Goal
A greenlift tick on a machine whose state was not migrated sees none of the claims in
`~/.local/state/relais` and could start tickets already being worked. It now refuses the
whole pass, says why, and exits 3.

## Non-goals
- No change to `claim`, `launch`, `relaunch`, `watch` or `stranded` run by hand.
- No claim is read from the relais directory (ADR-0073: state moves once).
- `doctor` changes only its `tick` line; `migrate` changes only in what it counts as scratch.

## Code review
- relais: backend, lang:rust, unix (tui left out: a few stderr lines, checked by unix)

## Behaviour
- `greenlift programme tick` and `greenlift programme drive`, `--dry-run` included, check first:
  a real `relais` directory beside the default greenlift state directory, with no
  `GREENLIFT_STATE_DIR`. This is the test the claim refusal already uses
  (`unmigrated_state_lines`).
- When it holds: stderr prints `greenlift: refused: programme <tick|drive>: relais state is not
  migrated; nothing started` (under `--quiet` too), then the existing lines
  (both directories, `next: greenlift migrate --dry-run`); exit 3 (`Blocked`).
- The check comes before the heartbeat, the disk guard, the fleet, the watch, the stranded
  run, the sweep and notify. Nothing is written: a state directory created here would make
  `greenlift migrate` refuse.
- Under launchd the job's stderr is `watch/launchd.err` in the greenlift state directory, so the
  refusal lines land there. `migrate` counts a `watch/` holding only the regular file
  `launchd.err` as scratch (`crates/greenlift/src/migrate/stray.rs`), and sets it aside.
- A refused tick touches no heartbeat, so `doctor`'s `tick` line would advise a restart. When the
  same test holds and a map is driving, it says instead that the tick refuses unmigrated state,
  with `next: greenlift migrate --dry-run` (`crates/greenlift/src/doctor/tick.rs`).
- It refuses whether the greenlift directory is empty or not: with claims on both sides the
  relais ones are still unseen.

## Phases
- [x] Phase 1: the refusal and its test: `crates/greenlift/src/cli/programme/drive/tick.rs`,
  `crates/greenlift/src/cli/programme/claim_cli.rs`, `crates/greenlift/tests/programme_claims.rs`,
  `crates/greenlift/src/doctor/tick.rs` (with a unit test of the unmigrated `tick` line),
  `crates/greenlift/src/migrate/stray.rs`, `crates/greenlift/src/migrate/tests.rs` (a greenlift
  directory holding only `watch/launchd.err` is set aside; any other `watch/` entry refuses).
  The test puts an approved map in a scratch world, claims a ticket as a drive pass
  (`GREENLIFT_DRIVE_PASS=1`) with `GREENLIFT_STATE_DIR` set to a scratch
  `~/.local/state/relais`, then runs `tick`, `tick --dry-run` and `drive --all`, each with
  `--root` at that world, that `HOME`, `GREENLIFT_STATE_DIR` removed (`World::command` sets
  it) and a fake `claude` first on `PATH` that logs every call: exit 3, the lines, no
  greenlift state directory, no launch. A second case creates an empty greenlift state
  directory first: the same refusal, and the directory stays empty.
  Controls on the same fixture, which has a ready ticket: with `relais` a symlink to the
  greenlift directory (as `migrate` leaves it), and with `GREENLIFT_STATE_DIR` set, the pass is
  not refused and `--dry-run` lists that ticket.
- [x] Phase 2: the drive's documentation and the release note:
  `claude-plugin/skills/programme/SKILL.md`, `changes/tick-refuses-unmigrated-state.md`; the
  ticket's Resolution in
  `docs/programmes/fleet-orchestrator/oaken-ranch-a-tick-on-unmigrated-state-sees-no-claims-and-co.md`.

## Verification
- Real `relais` directory, no override: `tick`, `tick --dry-run`, `drive --all` → exit 3, the
  refusal lines, file tree unchanged. Before the change the same input does not exit 3.
- `relais` as a symlink, or `GREENLIFT_STATE_DIR` set → no refusal, the ready ticket is listed.
- `make` gates of the repository through the commit and push hooks.

Observed on 2026-12-30, debug build, scratch `HOME` holding only a real relais directory:
- `tick` and `drive --all --dry-run`: `rc=3`, first stderr line `greenlift: refused: programme
  tick|drive: relais state is not migrated; nothing started`, ending `next: greenlift migrate
  --dry-run`; afterwards the tree still held only `.local/state/relais/claims`.
- With a live claim there, the same for `tick`, `tick --quiet`, `tick --dry-run`, `drive --all`
  and `drive --all --dry-run`, the whole tree unchanged, no `claude` call; with `relais` a
  symlink or `GREENLIFT_STATE_DIR` set, `t2` is listed and nothing is refused.
- With the refusal disabled, that test failed at its exit-code assertion.
- `doctor` with a driving map prints the refusal line and `next: greenlift migrate --dry-run`;
  `migrate` sets aside an empty `watch/` or one holding `launchd.err`, and refuses the others;
  a refused `tick` emptied a `launchd.err` over 1 MiB. `programme_claims` 54 passed, `migrate`
  and `doctor` unit tests 149 passed.

## Decision log
- 2026-12-30: refuse, not warn and start nothing: a non-zero exit is what the tick loop and a
  hand caller can see. decided-by: agent (ADR-0080)
- 2026-12-30: exit 3, the code `migrate` itself uses for a refusal by the environment.
  decided-by: agent (ADR-0080)
- 2026-12-30: implementation review added to scope: a refused `tick` that is not a dry run
  empties a `watch/launchd.err` over 1 MiB (the one write), because `prune` is never reached;
  the unmigrated test moved to `greenlift::migrate`; `docs/cli.md` and the feature files say it.

## Implementation review
- implementation-review: approve-with-changes, 3 rounds; findings fixed; 1 low deliberate (leftover: dry-run cap test). 230k, 133 s.
- backend: approve-with-changes, 3 rounds; log cap and doctor test fixed; same low deliberate. 119k, 96 s.
- lang:rust: approve; constants, module move, placement fixed. 107k, 60 s.
- unix: approve; exit 3 documented, log-cap exception stated; wording deliberate. 113k, 85 s.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=6f5632c727ec -->
