---
status: active
branch: prog/follow-ups/timely-barn-the-host-session-cap-of-5-was-passed-10-ticket-s
repos: [relais]
adrs: [ADR-0021, ADR-0022, ADR-0024]
ticket: relais:follow-ups/timely-barn-the-host-session-cap-of-5-was-passed-10-ticket-s
plan-id: p-01MANVKPGM7ZTR48HMJ4AJ1DCD
---
# Every start path asks the host cap

## Review panel

none — approve if every start should take one of the host's places, and a refused relaunch should be queued.
📍 relais · 4 phases · 1 release · next: Phase 1. Panel: backend, rust, tui, unix (sonnet); ⚠ codex: usage limit until 2026-12-26.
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

- [ ] Phase 1 — the place: `launch` and `relaunch` ask for it, with the reasons' wording moved beside `judge`:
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
- [ ] Phase 2 — the refusal reaches the drive: the brief rule, the answer's
  reading and the release, with the backlog test:
  `crates/greenlift-programme/src/programme/drive/brief.rs`,
  `crates/greenlift-programme/src/programme/drive/rerun.rs`,
  `crates/greenlift-programme/src/programme/drive.rs`,
  `crates/greenlift-programme/src/programme/drive/store.rs`,
  `crates/relais/src/cli/programme/drive/read.rs`,
  `crates/relais/src/cli/programme/drive.rs`,
  `crates/relais/tests/programme_drive.rs`
- [ ] Phase 3 — the row in `relais slots`:
  `crates/relais/src/cli/slots/mod.rs`, `crates/relais/src/cli/slots/view.rs`,
  `crates/relais/src/cli/slots/live.rs`, `crates/relais/tests/slots_once.rs`
- [ ] Phase 4 — the record and the docs:
  `.adr/records/0024-every-start-path-asks-the-host-cap.md`, `.adr.yaml`,
  `.adr/records/HEADS.md`, `docs/cli.md`,
  `claude-plugin/skills/programme/SKILL.md`, `changes/host-cap-every-start.md`,
  and the ticket's Resolution

## Verification

| check | expected | observed |
|---|---|---|
| test: `relaunch` with the cap taken by other claims | exit 3, `host_full` with the counts, no claim left, nothing started | |
| test: `relaunch` of a ticket its own session already holds, at the cap | started: its own claim is not counted twice | |
| test: `launch` by hand at the cap | exit 3, the reason and `next:` on stderr, the driver keeps the claim | |
| test: a load gate that is shut, judged on a given reading | `load_high` with load and limit | |
| test: `starts.lock` held past the wait | `starts_busy`, the waiting line at once, no claim left | |
| test: `launch` by hand without `--detach`, its session still running | `starts.lock` is free | |
| test: binary, two `relaunch` at once with one place left | at most one starts, live claims never above the cap | |
| test: `relaunch` at the cap with the kill switch set | the stop is reported, not `host_full` | |
| test: a refused stranded ticket, released, launched, then more passes with the tip unmoved | one release line, one launch, the new session's own event | |
| test: a `HELD wait` answer worded otherwise | ordinary backoff, no release | |
| test: `relaunch` with no slot manager and one claim | `host_full`, 1 of 1 | |
| test: `relaunch` with unreadable claims | an error, no claim left, nothing started | |
| test: `launch` inside a pass at the cap | starts: the walk counted it | |
| test: binary, 25 ended sessions behind a stop, event runs that relaunch, cap 5 | live work claims never above 5; the refused tickets start later with one event run each; red on origin/main | |
| test: `slots --once` against `programme holders` after that backlog | the same number | |
| pilot: the built binary on a scratch state with 5 claims | the refusal line as above | |
| `make lint`, the full test suite | green | |

## Rollback

Revert the change. A release already written in `events.json` is one an older
relais reads.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=3782a5bb9745 -->
