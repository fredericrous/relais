---
status: done
branch: prog/follow-ups/timely-barn-the-host-session-cap-of-5-was-passed-10-ticket-s
repos: [relais]
adrs: [ADR-0021, ADR-0022, ADR-0024]
ticket: relais:follow-ups/timely-barn-the-host-session-cap-of-5-was-passed-10-ticket-s
plan-id: p-01MANVKPGM7ZTR48HMJ4AJ1DCD
---
# Every start path asks the host cap

## Review panel

none — approve if every start should take one of the host's places, and a refused relaunch should be queued.
📍 relais · 4 phases built · next: merge. Panel: backend, rust, tui, unix (sonnet); ⚠ codex: usage limit until 2026-12-26.
**Changed by review:** a refusal releases once; the lock never spans a session; other refusals come first.
**Verdicts:** 4 approve-with-changes, twice; 10 carried into implementation; words 1092 → 1397 (×1.28, tests and wrong statements); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-25-host-cap-on-every-start.reviews.md)

## Picture

```
 today                              after this plan
 -----                              ---------------
 drive walk --[host cap]--> start   drive walk --[host cap]--> start
                                         ^
 event run --relaunch-----> start        | released, same places
 hand launch -------------> start        |
              (no cap)                   |
 5 + 5 = 10 sessions, cap 5         relaunch, launch ------[host cap]
                                                     |        |
                                              place: start   full: refused
```

A relaunch used to start a session without counting the host; after this plan
it takes one of the same places, or is refused and the next free place starts it.

## Goal

At most `slot cap + headroom` ticket sessions live on the host (5 here),
whichever command starts them. A held ticket that finds no place is started by
the drive as soon as there is one, with no second model run.

What happened on 2026-12-25, from the launch records and run files:

| launched (Z) | ticket | `driver` of the launch record |
|---|---|---|
| 02:07:14 to 02:07:45 | nutty-moth, pearly-dusk, polite-pebble, square-donkey, stormy-stork | `bec96017`, one drive pass |
| 02:08:26 | lemon-cave | `da0772f9`, an event run |
| 02:08:39 | blue-quartz | `0dbab4c3`, an event run |
| 02:08:47 | blue-thorn | `53aec7d0`, an event run |
| 02:10:07 | beige-pear | `01b60fc8`, an event run |
| 02:10:18 | chilly-oak (homelab) | `7d4f9a1c`, an event run |

All five event runs started 02:07:46 to 02:07:48Z, 5 of 5, and each ran
`relais programme relaunch`, which reads neither the claims nor the load.

The 21 event runs were an artefact. The command was `pgrep -fl … | wc -l`;
`-l` prints the whole argument and an event brief has 21 lines. One process
carrying the brief of run `7d4f9a1c` gives `procs: 1, lines(-fl): 21`. By the
`.err` and `.exit` files, that run was the only one alive at 02:31Z. The event
run cap held.

## Non-goals

- No session is stopped. The cap's value, the event run cap and the start order
  do not change.
- `relais programme claim` alone starts nothing and is not gated.
- `programme watch --resume` revives a session whose claim is already counted,
  or a root session under ADR-0022's count. Not gated.
- The orchestrator stop is not lifted here: the ticket leaves that to the person.
- No flag to pass the cap: `RELAIS_DRIVE_SESSION_HEADROOM` already raises it.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

1. **The place.** Under `orchestrator/starts.lock` a start reads the cap and the
   load gate `programme capacity` reads, and the live claims without the ticket's
   own (left out by key and id inside the count, never by subtracting 1). The lock
   is polled for at most 60 s (a parameter, so a test shortens it; an interrupt
   ends it). When it is held, stderr says at once
   `relais: another drive is starting tickets; waiting up to 60 s`.
2. **`relais programme launch`** asks once every other refusal has passed and the
   driver's claim is confirmed, before the claim moves to the session. That claim
   is already on disk, so it lets go of the lock as soon as it has counted, never
   across the start or the session. Refused, it prints the reason and a `next:`
   retry that repeats the flags given, on stderr, exits 3, and the driver keeps
   its claim, as with the kill switch. Inside a drive pass it does not ask: the
   walk holds the lock and has counted the place.
3. **`relais programme relaunch`** asks before it claims, after the pause,
   tick-driven and kill-switch refusals, which keep their output and exit codes.
   It keeps the lock until its claim is written, so the claims never pass the cap,
   then lets go and launches without asking again. A walk holds the same lock over
   its own claims. Refused, it claims and starts nothing, exits 3, says the reason
   and `next: relais programme relaunch <slug> <id> …` on stderr, and prints one
   JSON line on stdout:
   - `"stopped":"host_full"`, with `sessions`, `cap` and
     `"reason":"host full (5 of 5); see relais programme holders"`;
   - `"stopped":"load_high"`, with `load`, `limit` and
     `"reason":"load too high to start: load 36 >= 14"`;
   - `"stopped":"starts_busy"`, with
     `"reason":"another drive is starting tickets"`.
4. **No slot manager** gives a cap of 1, as for the walk. Claims that cannot be
   read are an error, never a count of 0.
5. **Event runs.** The brief says: on any of the three refusals change nothing
   and end with `HELD wait: no host place`. The next pass that reads that answer
   releases the ticket (the release `rearm --held` writes), so the ticket joins
   the walk's list at its usual tier and starts when a place is free. It costs no
   further run, spends no backoff and is not paged. An answer worded otherwise
   falls back to the ordinary `HELD wait` backoff. Each answer releases once: the
   event entry records in `events.json` that it did, before any `decide` on it, so
   an entry that outlives the next launch neither releases nor runs again. The
   pass prints one line per release.
6. **`relais slots`** gets a row under `event runs`:
   `ticket sessions: 4 of 5 running`, or `ticket sessions: 10 of 5, over the cap`.
   It is the count capacity uses, which is the number of `ticket` rows
   `programme holders` lists. A count that cannot be read shows
   `ticket sessions: not counted`, and `--once` says why on stderr.
7. **Wording.** The walk and the two commands print the host-full and load
   reasons through one function each.

## Phases

- [x] Phase 1 — the place: `launch` and `relaunch` ask for it, with the reasons' wording moved beside `judge`:
  `crates/relais/src/cli/programme/host_place.rs`,
  `crates/relais/src/cli/programme.rs`,
  `crates/relais/src/cli/programme/capacity.rs`,
  `crates/relais/src/cli/programme/relaunch.rs`,
  `crates/relais/src/cli/programme/launch.rs`,
  `crates/relais/src/cli/mod.rs`,
  `crates/relais/src/cli/programme/drive/queue.rs`,
  `crates/greenlift-programme/src/programme/capacity.rs`,
  `crates/greenlift-programme/src/programme/claim/store.rs`,
  `crates/relais/tests/programme_relaunch.rs`,
  `crates/relais/tests/programme_launch.rs`
- [x] Phase 2 — the refusal reaches the drive: the brief rule, the answer's
  reading and the release, with the backlog test:
  `crates/greenlift-programme/src/programme/drive/brief.rs`,
  `crates/greenlift-programme/src/programme/drive/rerun.rs`,
  `crates/greenlift-programme/src/programme/drive.rs`,
  `crates/greenlift-programme/src/programme/drive/store.rs`,
  `crates/relais/src/cli/programme/drive/read.rs`,
  `crates/relais/src/cli/programme/drive.rs`,
  `crates/relais/tests/programme_drive.rs`
- [x] Phase 3 — the row in `relais slots`:
  `crates/relais/src/cli/slots/mod.rs`, `crates/relais/src/cli/slots/view.rs`,
  `crates/relais/src/cli/slots/live.rs`, `crates/relais/tests/slots_once.rs`
- [x] Phase 4 — the record and the docs:
  `.adr/records/0024-every-start-path-asks-the-host-cap.md`, `.adr.yaml`,
  `.adr/records/HEADS.md`, `docs/cli.md`,
  `claude-plugin/skills/programme/SKILL.md`, `changes/host-cap-every-start.md`,
  and the ticket's Resolution

## Verification

| check | expected | observed |
|---|---|---|
| test: `relaunch` with the cap taken by other claims | exit 3, `host_full` with the counts, no claim left, nothing started | `relaunch_at_the_cap_is_refused_and_claims_nothing` passes |
| test: `relaunch` of a ticket its own session already holds, at the cap | started: its own claim is not counted twice | `relaunch_does_not_count_the_tickets_own_claim` passes |
| test: `launch` by hand at the cap | exit 3, the reason and `next:` on stderr, the driver keeps the claim | `a_hand_launch_at_the_cap_is_refused_and_keeps_the_drivers_claim` passes |
| test: a load gate that is shut, judged on a given reading | `load_high` with load and limit | `a_shut_load_gate_is_load_high_with_its_numbers` passes: load 36.2, limit 14 |
| test: `starts.lock` held past the wait | `starts_busy`, the waiting line at once, no claim left | `a_lock_held_past_the_wait_is_busy_and_says_so_once` passes on the lock function; the busy refusal through `relaunch` was not run in this suite, so "no claim left" is read from the code |
| test: `launch` by hand without `--detach`, its session still running | `starts.lock` is free | `a_waiting_hand_launch_leaves_the_starts_lock_free` passes |
| test: binary, two `relaunch` at once with one place left | at most one starts, live claims never above the cap | `two_relaunches_with_one_place_left_start_one` passes |
| test: `relaunch` at the cap with the kill switch set | the stop is reported, not `host_full` | `relaunch_at_the_cap_says_the_kill_switch_before_the_host` passes |
| test: a refused stranded ticket, released, launched, then more passes with the tip unmoved | one release line, one launch, the new session's own event | `a_refused_stranded_ticket_is_released_and_launched_once` passes |
| test: a `HELD wait` answer worded otherwise | ordinary backoff, no release | `a_wait_worded_otherwise_keeps_the_ordinary_backoff` passes |
| test: `relaunch` with no slot manager and one claim | `host_full`, 1 of 1 | `relaunch_with_no_slot_manager_has_one_place` passes: 1 of 1, with why the slots gave no cap |
| test: `relaunch` with unreadable claims | an error, no claim left, nothing started | `relaunch_with_unreadable_claims_is_an_error_that_starts_nothing` passes |
| test: `launch` inside a pass at the cap | starts: the walk counted it | `a_launch_inside_a_pass_takes_no_second_place` passes |
| test: binary, 25 ended sessions behind a stop, event runs that relaunch, cap 5 | live work claims never above 5; the refused tickets start later with one event run each; red on origin/main | `a_backlog_of_relaunches_stays_under_the_session_cap` passes; with the same test on origin/main f998aab9bc it fails on `live_claims <= 5` after the first pass's event runs |
| test: `slots --once` against `programme holders` after that backlog | the same number | the same number, 5, after the first pass of that backlog, not after it drained; also 2 of 3 and 4 of 3 in `slots_once` |
| pilot: the built binary on a scratch state with 5 claims | the refusal line as above | `host full (5 of 5); see relais programme holders`, the `next:` line and the JSON line, exit 3, nothing started; `slots --once` said 5 of 5 and `holders` listed 5 |
| `make lint`, the full test suite | green | `make lint` exit 0; nextest over the workspace: 5124 of 5124 passed, 7 skipped, 2582 s |

## Rollback

Revert the change. A release already written in `events.json` is one an older
relais reads.

## Decision log

- 2026-12-25: files no phase names. `drive/runs.rs` and `drive/steps.rs` carry
  phase 2 (a released ticket is not paged; the release runs before the launches
  are read), `claim.rs` a test of phase 1's count, `tests/programme_clear.rs`
  pins the slot settings so the test host never reads the real load, and the two
  feature files hold the new rules.
- 2026-12-25: added in review: a refused `launch --json` prints the same JSON
  line as `relaunch`, and a refusal under the fallback cap of 1 says why the
  slots gave none.
- 2026-12-25: left as it is: a pause or stop that lifts between `relaunch`'s two
  reads makes `launch` ask for the place, and its refusal reads `launch_failed`.
  The event run then takes the ordinary backoff.
- 2026-12-25: `an_interrupt_during_the_wait_for_the_starts_lock_exits_130` and an
  older test in `programme_clear` fail when run from a shell's `&` job: it starts
  its children with SIGINT ignored, and relais keeps an inherited ignore. With
  SIGINT at its default, 60 of 60 runs passed, 12 at once.

## Outcome

Every start path takes one of the host's places. The five extra sessions of
2026-12-25 came from event runs that called `relaunch`; the same call is now
refused, and the drive starts the ticket when a place is free. The 21 event runs
were a line count, so the event run cap did not change.

## Implementation review

- implementation-review: approve-with-changes three times; the code findings are fixed, this record closes the rest (218k + 83k + 62k tokens, 102 + 61 + 37 s).
- backend: approve; its one low finding is deliberate, see the Decision log (138k, 173 s).
- lang:rust: approve on the Delta; the release line and a typed error fixed (79k + 31k, 60 + 16 s).
- unix: approve, no finding (85k, 57 s).
- tui: approve on the Delta; four findings fixed (73k + 37k, 48 + 22 s).

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=3782a5bb9745 -->
