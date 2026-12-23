---
status: done
branch: prog/follow-ups/f221-rearm-held-events
repos: [relais]
adrs: []
ticket: relais:follow-ups/f221-rearm-held-events
plan-id: p-01MAFP239JX8GEDNPF6TW3KN2Q
---
# A held event is judged again on request

## Review panel

👉 **Decide:** none — approve if one more judgement run per named held event is enough (decided-by: agent, ADR-0080).
📍 relais · 1 PR, after #1276 · next: re-arm t34 and t35 with the merged build. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** a failed relaunch gives its claim back; a mark with no event is dropped; the store comes from the map.
**Verdicts:** 3 approve, 2 approve-with-changes; 6 carried into implementation; words 861 → 1104 (×1.28, fixes of wrong statements); remove 0, merge 0.
📄 Full reviews: [sidecar](2026-12-22-rerun-held-event.reviews.md)

## Picture

```
 launch HELD/ended ─► event entry ─► judgement run ─► HELD person
                                                          │ final
 rearm --rerun --ticket T ─► entry.rerun = true ◄─────────┘
                                  │
 next pass: decide = Rerun ───────┴─► new judgement run, mark spent
                                        ├─ relaunch, close or hold
                                        └─ launch fails ─► HELD wait
```

The mark lets one finished entry run once more; the run that follows
replaces the entry, so the mark is spent.

## Goal

An event run that ends `HELD person` is final: its entry is `emitted` and
`decide` answers `Skip` for good. Entries held before f210 landed (their
runs could not relaunch) stay so: relais-modularise t34 and t35 today.
`rearm` resets only given-up events. `rearm --held` (f280, PR #1276, which
this branch is stacked on) restarts the *ticket* with no judgement; this
plan re-runs the *judgement*, which may close, relaunch or hold the ticket.

After this change `relais programme rearm <slug> --rerun --ticket <id>`
marks the ticket's held event and the next drive pass runs it again. A
relaunch whose launch fails, after its claim succeeded, ends the event run
`HELD wait`, which the tick retries by itself.

## Phases

### Phase 1 (one PR, relais, merge-after #1276)

- `crates/greenlift-programme/src/programme/drive.rs`:
  - `Entry` gains `rerun: bool` (`serde(default)`, omitted when false).
  - `Store::rerun(ticket)` looks at the ticket's newest entry by
    `started_at` and marks it when it is held: kind `Held` or `Ended`, state
    `started`, `emitted`. It returns the key, or a typed refusal: no event,
    not held, already marked, or released (a released launch makes no event,
    so the mark could not fire). A newer `Done` entry means not held.
  - `Store::release` clears the ticket's marks: the release wins.
  - `brief_with_main_red`: every brief that names `relais programme
    relaunch` (preview, merged, stranded, held/ended) adds one shared
    sentence: when it prints `"stopped":"launch_failed"`, change nothing
    and end with `HELD wait: launch failed`.
- `crates/relais/src/cli/programme/drive/read.rs`: `Pass::decide` answers
  `Rerun` for a marked entry that is not `event_run_busy`, before the wait
  and red rules (`drive::decide` is unchanged). After `read_stranded`, a
  mark whose key made no event (a newer launch, a moved branch tip) is
  dropped, and the pass says `re-armed <key>: no event to run, mark
  dropped`.
- `crates/relais/src/cli/programme/drive/runs.rs`: a marked rerun starts
  with `waits = 0`; the fresh entry drops the mark and `emitted`, so a
  ticket still held after it pages again. A failed spawn restores the
  entry, mark included.
- `crates/relais/src/cli/programme/drive/events.rs`: the pass says
  `re-armed, running it again` for a marked entry, not `HELD wait`; a dry
  run ends its `would run` line with `(re-armed)`.
- `crates/relais/src/cli/programme/relaunch.rs`: when `launch` ends in
  anything but `Accepted` after the claim succeeded, an `Err` included,
  release the claim this command took (never one the session held before),
  so the retry, a new session, is not refused as `claimed`; then print one
  JSON line on stdout, `{"repo", "slug", "ticket", "stopped":
  "launch_failed"}`. The exit code, the error and stderr stay the launch's
  own; a failed write of the line is ignored.
- `crates/relais/src/cli/programme/rearm.rs` and
  `crates/relais/src/cli/mod.rs`: `--rerun` requires a slug and
  `--ticket`, conflicts with `--all`, `--from`, `--to`, `--held`; `--dir`
  (requires `--rerun`) finds the map as `relaunch --dir` does. The slug is
  the map's; the store and lock are that map's own (`programme_dir` with its
  `repo_key`), never a slug match across repositories. Under the drive lock
  (`--dry-run` takes none) it refuses, writing nothing, on stderr, with
  `nothing re-armed` and a `next:` line:
  - a paused map: the pause line, exit 8, as `claim`;
  - a live claim on the ticket, whoever holds it: holder and age, exit 3,
    as `claim`;
  - a ticket not open, or not held: exit 2, naming the reason and the held
    tickets, and for a released ticket that the next pass starts it.
  An entry already marked prints `already re-armed <key> (<ticket>)`, exit
  0. A busy lock exits 1 with a retry line that keeps `--rerun --ticket
  <id>` and `--dir`. Success prints `<programme>: re-armed <key>
  (<ticket>); the next drive pass with a free run judges it again`; a dry
  run applies the same refusals and prints `would re-arm`. `--json` keeps
  the one envelope: the event goes in the existing `rearmed` list (empty
  when already marked), a busy lock in `skipped`. The `rearm` help gains a
  `--rerun` paragraph.
- `crates/relais/src/cli/programme/claim_cli.rs` `refuse_tick_driven`: a
  second `next:` line names `--rerun` when the ticket's event is held.
- `claude-plugin/skills/programme/SKILL.md` and
  `features/work-programme-tickets.md`: `--held` restarts the ticket,
  `--rerun` judges it again. A fragment `changes/rerun-held-event.md`.

## Verification

- Store tests: the newest held entry is marked; no event, a newer `Done`
  entry, a `HELD wait` entry (not emitted), a released ticket and a second
  mark each give their own answer; `release` clears a mark; an older store
  without `rerun` parses and an unmarked one is not serialised.
- `crates/relais/tests/programme_drive.rs`: a held entry is skipped by a
  pass; after `rearm --rerun` the next pass starts a new run for the same
  key, with `emitted` false, `waits` 0 and the mark gone; the pass after
  does not run it again. A rerun that ends `HELD person` appends a second
  `ticket_held`; a failed spawn keeps the mark; a mark with no event is
  reported and dropped. A live claim exits 3, a pause exits 8, a non-held
  entry exits 2, each leaving `events.json` byte-identical. A dry run
  writes nothing; a held lock exits 1.
- `crates/relais/tests/programme_relaunch.rs`: a launcher that cannot start
  prints `launch_failed` and exits 1. With the orchestrator stopped, and on
  an `Err` after the claim, it prints it too, leaves no claim on the ticket,
  and a second session can claim it. A brief test: all four relaunch
  briefs carry the `HELD wait: launch failed` sentence.
- `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, and the
  tests of both crates.
- Pilot on a copy of the live state: `rearm relais-modularise --rerun
  --ticket t34-chart-tool-rename-window`, then `drive relais-modularise
  --dry-run` prints `would run ended` for that event's key.
- After the merge, on the live state for t34 and t35: the merged build runs
  `rearm --rerun`, then at once one `drive relais-modularise` pass (the
  tick's code and lock). The installed relais is older and would drop the
  mark on its next store write, so the pass does not wait for the tick; no
  release is needed. Each entry then has a new session and no mark.

## Non-goals

- Restarting a ticket without a judgement (f280's `--held`).
- `--rerun` over every held event: each is re-judged by name, since each
  run costs a large-model call.
- Re-running `Done`, drained or root-session events.

## Code review

- relais: backend, lang:rust, unix (tui left out: the new lines are fixed in this plan and tested)

## Implementation review

- implementation-review (opus), backend, lang:rust and unix (sonnet): approve on tree 78a8efe7, after a round 1, its Delta and a confirming Delta.
- Fixed: a stranded event under a `held:` Handoff never reran (backend, blocking); a flag argument; exit codes in the help; launch-failure and word-pair tests.
- Deliberate: `RearmArgs` stays a struct, the flag shape #1276 merged; clap enforces the conflicts.
- Left for a follow-up, older than this branch: a launcher that cannot start releases a claim the session already held.

## Features

- `work-programme-tickets`: the `rearm` Outcome gains `--rerun`; its Rules gain the rerun of a held event, a `held:` Handoff included, and the launch failure that ends `HELD wait`.

## Outcome

| check | expected | observed |
|---|---|---|
| `cargo test -p relais -p greenlift-programme`, final code (69087623a) | pass | 3051 passed, 1 failed, below |
| in that run: `programme_drive`, `programme_relaunch`, `programme_claims`, `programme_launch` | pass | 42, 11, 46 and 27 passed |
| clippy `-D warnings`, `cargo fmt --check`, final code | clean | clean |
| the stranded `held:` test with its fix disabled | fails | fails: `no event to run, mark dropped` |
| pilot, copy of the live state: `rearm relais-modularise --rerun --ticket t34-chart-tool-rename-window` | marked | dry run `would re-arm d9f8ef67…`; `re-armed d9f8ef67…`; again, `already re-armed` |
| pilot: `drive relais-modularise --dry-run` | the event runs | `would run ended d9f8ef67… on opus (re-armed)` |

Deviations from Phase 1, from the code review:

- a mark is dropped only when its key is no longer listed or its ticket is not
  open, not whenever its key made no event. A budget hold, a session at work or
  a failed branch listing keeps it;
- a stranded event's run may hold its ticket with a `held:` Handoff, and the
  pass left such a branch out, so the mark never fired. `pass.rs` now keeps
  that branch head while its event is judged again
  (`Store::stranded_judged_again`), a due retry included.

The one failure is outside this change: `bounded_change_end_to_end…` fails the
same way, alone, on the base commit `609c27f20` built here, where CI passed:
`coordinator status` no longer lists the finished run. The likely cause, not
proved, is that the coordinator drops finished runs every 15 s and the test ran
longer than that. `a_session_with_no_pid_is_found_by_its_id_in_argv` failed once
in an earlier full run, passed 3 of 3 alone and passes in the final run.

Unplanned, from CI: the Windows leg overflowed its stack twice on this branch
(77ed8309e, c9ae8bffa) and on some runs of `main` (4c7d45b1f, 512faf6f4). clap
builds the whole command tree on the test's thread; with this branch's flags a
debug build needs between 1.8 and 2 MiB of the 2 MiB a Rust thread gets
(measured on macOS). `.cargo/config.toml` now sets `RUST_MIN_STACK` to the
8 MiB `build.rs` links for the Windows binary. Control: the same test overflows
with 1.5 MiB there and passes with 8 MiB; 399 relais bin tests pass.

The live re-arm of t34 and t35 needs the merged build, so its result goes in
the pull request.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=37bfc331fb48 -->
