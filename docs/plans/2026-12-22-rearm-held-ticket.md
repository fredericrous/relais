---
status: done
branch: prog/follow-ups/f280-relaunch-held-ticket-on-tick-map
repos: [relais]
adrs: []
ticket: relais:follow-ups/f280-relaunch-held-ticket-on-tick-map
plan-id: p-01MAFBVJ451HRVFWR7CBDZ0VJ5
---
# A released held ticket starts on the next drive pass

## Review panel

👉 **Decide:** none — approve if an explicit `rearm --held` release is enough to restart held tickets on tick maps.
📍 relais · 1 PR · next: implement and pilot on agents-many-nodes. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** clear the release only after a launch; parked tickets join `ready`; `Done` rows never suppressed.
**Verdicts:** 1 approve, 3 approve-with-changes, codex rework resolved; 9 carried; words 783 → 1212 (×1.55, high/blocking); remove 1, merge 0.
📄 Full reviews: [sidecar](2026-12-22-rearm-held-ticket.reviews.md)

## Picture

```
 launch ended HELD ─► event entry ─► pass: ticket `evented` ─► never ready
                                         ▲
 rearm --held --ticket T ─► store.released[T] = now
                                         │
 next pass: launches of T before now ────┘ skip: no event, no evented
            frontier offers T ─► pass launches T ─► newer launch clears it
```

Today a held launch pins its ticket out of the frontier for good; a
recorded release unpins the launches older than it, once.

## Goal

On a map the tick drives, a ticket whose newest launch ended `HELD` (or
ended with no report) never starts again: a pass puts it in `evented`
because its launch has an event entry (`drive/read.rs`, `read_launches`),
and a hand `claim`, `launch` or `relaunch` exits 8 ("driven by the tick"),
paused or not. On 2026-12-19 four homelab agents-many-nodes tickets the
person had released (homelab PR 2264), and five whose launches had ended in
error, sat for three days this way.

After this change, `relais programme rearm <slug> --held --ticket <id>`
records a release in the programme's `events.json`. The next pass stops
pinning that ticket to the launches that ended before the release: they make
no event and do not put it in `evented`, so the frontier offers it and the
pass launches it as any ready ticket (on its `prog/` branch when one
exists). The first launch after the release clears it.

## Phases

### Phase 1 (one PR, relais)

- `crates/greenlift-programme/src/programme/drive.rs`: `Store` gains
  `released: BTreeMap<String, i64>` (ticket → Unix second of the release;
  `serde(default)`, `skip_serializing_if = "BTreeMap::is_empty"`, so an older
  store reads and an unreleased store writes as before; an older relais that
  rewrites the store drops it, and the person releases again).
  `Store::release(ticket, now)` records it; `Store::covers(ticket,
  launched_at)` is true when a release exists and `launched_at <
  released_at` (strict: a launch in the release second is not covered; a
  launch with no time is covered, as an old record).
- `crates/relais/src/cli/programme/drive/read.rs` `read_launches`: for an ended
  `Held` or `Ended` row (never a `Done` row: its fold always runs) whose
  ticket is released and whose launch is covered, the pass still
  records it in `over` and `ended` and releases its claim, but inserts no
  `evented`, runs no `held_on_budget` and makes no event. The release is
  removed from the store (never in a dry run) only after a launch started:
  by the pass that launched it, and, should that write fail or the pass die
  after the spawn, by the next pass reading the new row, since every
  recorded launch carries its time (only an unrecorded live claim has none,
  and it counts as running). A refused claim or a failed launch keeps the
  release, so the next pass tries again. The pass
  says `released <ticket>: launched` once it starts it, and `drive
  --dry-run` says `released <ticket>: would launch` (or `: waits on a
  judgement run` while one is alive).
- `crates/relais/src/cli/programme/drive/read.rs` `read_stranded`: a released ticket parked on its `prog/` branch (which the frontier never lists) makes no stranded event and joins `ready` directly, as a budget relaunch does, so its launch resumes the branch; running, a live claim or a judgement run under way still keep it out. A released ticket that is neither on the frontier nor parked (blocked, closed, or a `held:` line in its ticket's Handoff) does not start, and `drive --dry-run` says `released <ticket>: not startable`, then `  blocked, closed, or held in its Handoff` on its own line.
- `crates/relais/src/cli/programme/drive/read.rs` `read_frontier`: a ticket in `evented` leaves `ready`. A judgement run still alive or pending for
  the ticket keeps it `evented` through `under_way`, so a release never
  starts a second session beside a running one.
- `crates/relais/src/cli/programme/drive/runs.rs` `settle`: every release of a closed ticket is dropped, whether or not a launch record lists it, before the store is written, and the drop counts as a change, so it persists.
- `crates/relais/src/cli/programme/rearm.rs` and `crates/relais/src/cli/mod.rs`: `rearm --held` (requires `--ticket` and a slug, conflicts with `--all`,
  `--from` and `--to`; help: `--held` releases a held ticket and does not
  re-arm given-up events) records the release under the drive lock instead
  of re-arming given-up events. A busy lock exits 1 and its retry hint
  repeats `--held --ticket <id>`. A ticket that no `Held` or `Ended` event entry names
  (stranded entries included, `Done` ones not) is refused before any write, through its own
  error mapped to usage (exit 2): `relais: refused: no held event for
  <ticket> in <slug>`, `nothing released`, the ticket ids that have one,
  one per line, then `next: relais programme rearm <slug> --held --ticket
  <first id>`. A ticket already released prints `already released`, exit
  0, no write. Stdout: `<programme>: released <ticket>; the next drive
  pass starts it`, or `…; a judgement run is still under way, it starts
  after that run ends` when one is alive; a dry run prints `<programme>:
  would release <ticket>` and writes nothing. The stderr summary names the
  release instead of `re-armed N event(s)`; the dry-run stale-read note
  stays. `--json` keeps the one envelope (`dry_run`, `programmes`,
  `skipped`) and adds `"released": [{"ticket", "state"}]` to the programme
  object, `state` one of `next_pass`, `after_run`, `already`.
- `crates/relais/src/cli/programme/claim_cli.rs` `refuse_tick_driven`: when the
  programme's store holds an event for that ticket, the `next:` line is
  `relais programme rearm <slug> --held --ticket <id>` with the real slug
  and id, then the `pause` line; otherwise the `pause` line alone.
- `claude-plugin/skills/programme/SKILL.md`, Drive section: "a ticket held by
  its run stays held until …" names `rearm --held --ticket` as the way on a
  tick-driven map, and `relaunch` for a hand-driven (no front matter) map.
- A changelog fragment, `changes/rearm-held-ticket.md`.

## Verification

- Store unit tests: `covers` for an earlier launch, one in the release
  second, a later one and `None`; a store without `released` parses; an
  empty map is not serialised.
- Pass tests (the drive tests' `Recording` seam): a held ticket with a
  finished event entry is not ready; released, it is ready, the pass
  launches it and clears the release, and a launch at or after the release
  clears it on the next pass; a
  ticket with a judgement run alive stays out; a released ticket parked on
  its branch joins `ready` and makes no stranded event; a `Done` row of a
  released ticket still makes its fold event; a failed launch keeps the
  release; a closed ticket's release is gone after the store is read back.
  The pilot below runs the real frontier and launch path.
- CLI tests: `--held --ticket t1` writes the release; without `--ticket`
  exit 2; an unknown ticket exit 2 with the listed ids; `already released`
  exit 0; `--dry-run` writes nothing; a held lock exits 1 with a hint that
  keeps `--held --ticket t1`.
- `cargo test -p greenlift-programme -p relais programme`,
  `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.
- Piloted: after the release, on this machine, `relais programme rearm
  agents-many-nodes --held --ticket an-t225-actor-fork-sync-before-pr` with
  the built binary, then `relais programme drive agents-many-nodes
  --dry-run` prints `released an-t225-actor-fork-sync-before-pr: would launch`.

## Outcome

- Tests: greenlift-programme 591, relais lib 207, programme_drive 69 passed, 0 failed; clippy `-D warnings` and `cargo fmt --check` clean; round-1 fixes: 9 pass release tests, 3 rearm CLI tests, 4 store tests passed.
- Pilot (state copy, debug binary): `rearm agents-many-nodes --held --ticket an-t225-actor-fork-sync-before-pr` → `released …; the next drive pass starts it`; `drive --dry-run` → `released an-t225-actor-fork-sync-before-pr: would launch`, `pass: 1 launched`. As expected.

## Implementation review

- Round 1: implementation-review, backend and lang:rust approve-with-changes; unix approve. Fixed: `RunMode` for the test flag, judgement-run and after_run tests, `one_store` slice match, store read error printed, one test `Pass` builder.
- Delta: backend and lang:rust approve; implementation-review approve-with-changes, its remaining points being the plan wording fixed in this commit.
- Carried: a live pass prints nothing while a released ticket waits on a judgement run (only `--dry-run` says so).

## Non-goals

- Inferring a release from ticket edits on main: the hold's own fold edits
  the ticket too, so an edit cannot tell a release from a hold.
- Re-running a held event's judgement run (f221).
- Letting a hand `claim` through on a tick-driven map.

## Code review

- relais: backend, lang:rust, unix (tui left out: the new lines are fixed in this plan and tested)

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=46e292b229a0 -->
