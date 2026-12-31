---
status: done
branch: prog/fleet-orchestrator/rosy-fennel-stop-a-running-command-wording-guarded-read-and
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/rosy-fennel-stop-a-running-command-wording-guarded-read-and
plan-id: p-01MB6ZXGS6R5BME18PVWY6JM79
---
# Narrow two stop-signal sentences

## Review panel
👉 **Decide:** none — approve if the two Rules can name what is guarded and what is not.
📍 relais · 1 phase · 412 words · next: Phase 1. Panel: backend (sonnet-5-6), codex.
**Changed by review:** probe forge reads are guarded; the session scan is Linux and macOS only.
**Verdicts:** 1 approve; 0 carried, codex 1 carried; words 373 → 412 (×1.10).

## Picture
```
first signal --> guarded read  : group SIGTERM, SIGKILL after 1 s
             --> other child   : group SIGKILL at once
             --> session probe : its group SIGKILL at once;
                                 rest of session SIGTERM, 500 ms, SIGKILL
```

The first signal stops three kinds of child in three different ways.

## Goal
Two Rules of `features/stop-a-running-command.md` claim more than the code does.
A reader of the feature map gets the behaviour the code has.

## Non-goals
No code, test or `code:` row changes; the other Rules and Scenarios stay.

## Code review
- relais: none — markdown only

## Behaviour
Facts the new wording states, from the code:

- Guarded means `run_read_with_timeout`, reached by `Runner::read` and the
  launch's catch-up. Its callers: `reap`'s fetches and `ls-remote`
  (`reap.rs`, `reap/lossless.rs`, `reap/push.rs`), `stranded`'s fetch and
  `ls-remote` before it acts (`stranded/act.rs`), the merge-line reads
  (`stranded/turn.rs`) and the forge client's reads (`stranded/forge.rs`).
- `stranded`'s opening fetch (`cli/programme/stranded/repository.rs`), its
  board read (`stranded/board.rs`) and its probes' own commands (`stranded/probe.rs`) call
  `Runner::run` on `RealProbes`: the signal kills their group at once. The
  forge client a probe opens (`probe.rs`, `Forge::open`) reads through
  `Runner::read`, so those reads are guarded, except `Forge::checks`
  (`greengate ci wait`), which calls `Runner::run`.
- A session probe (`run_session_with_timeout`): the cancel sends SIGKILL to the
  probe's own process group (`wait_then_kill`, `OnCancel::Kill`), then
  `kill_session` sends SIGTERM to the other processes of its session and
  SIGKILL 500 ms later.

The two sentences become:

- "A guarded read is a `git fetch` or `git ls-remote` that `reap`, or
  `stranded` while it acts on a branch, makes to be ended by a signal, a
  merge-line or forge client read (the drive's included), or a launch's
  catch-up call to the remote: its process group gets SIGTERM first, and what
  still runs 1 s later is killed. `stranded`'s opening `git fetch`, its board read
  and the commands its probes run themselves are not guarded reads; the forge client's reads during a probe are."
- "Every other child that watches the signal, the programme load's other `git`
  calls included, gets no SIGTERM and no grace: it is killed at once. So are a
  session probe and what runs in its process group; on Linux and macOS, what else runs in the
  probe's session gets SIGTERM, and what still runs 500 ms later is killed."

## Phases
- [x] Phase 1 — rewrite the two Rules: `features/stop-a-running-command.md`

## Verification
- `cargo test -p greenlift --test it feature_map`: passes.
- Each caller named above is read in the source.

## Outcome
- `greenbelay quiet -- cargo test -p greenlift --test it feature_map`: exit 0, 3 passed.
- Read in the source; `read` means SIGTERM then SIGKILL after 1 s, `run` on
  `RealProbes` means SIGKILL at once:
  - `read`: `reap.rs:562`, `reap/lossless.rs:619`, `reap/push.rs:186`,
    `stranded/act.rs:175,181`, `stranded/turn.rs:96`,
    `stranded/forge.rs:514,528,561,747`, `launch/catch_up.rs:268`.
  - `run`: `cli/programme/stranded/repository.rs:131` (opening fetch),
    `stranded/board.rs:126`, `stranded/probe.rs:173,480`,
    `stranded/forge.rs:921` (checks).
- Implementation review found the checks wait missing from the Rule; the Rule
  now excepts it. No code changes, per Non-goals.
- The Rule says the 500 ms counts from the probe's stop (Codex's medium finding).

## Implementation review
- implementation-review: approve-with-changes; checks wait excepted, callers recorded, status done. 111k tokens, 50 s.
- implementation-review delta: approve; all three resolved. 40k tokens, 36 s.

## Full reviews (reference)
- backend, round 1: approve-with-changes; 1 high (probe forge reads are guarded), 1 low (500 ms and platform), both applied. 58k tokens, 84 s.
- backend, round 2: approve; both resolved. 42k tokens, 41 s.
- codex: approve-with-changes; 1 medium (the 500 ms window is shared by the whole session scan, not per process), carried into implementation.

<!-- panel: repos=relais adds= reviewers=backend body-sha=51ef1816c095 -->
