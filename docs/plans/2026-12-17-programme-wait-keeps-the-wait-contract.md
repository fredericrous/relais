---
status: open
branch: prog/bounded-waits/t13-programme-wait-meets-contract
repos: [relais]
ticket: decisions:bounded-waits/t13-programme-wait-meets-contract
plan-id: p-01MA2D6ZPMSZT6QG6DNVCJ7PG9
---
# `relais programme wait` keeps the wait contract

## Review panel

👉 **Decide:** none — approve if the fixed 200 ms local poll, stated as an exception, is acceptable.
📍 relais · 1 PR · next: implement Steps 1 to 10. Panel: backend, rust, unix, tui, architect, po (sonnet).
**Changed by review:** exit-status settle inside the cap; `exit` is the verb's, old keys under `detail`; split `wait_command`.
**Verdicts:** 6 approve-with-changes, backend delta approve-with-changes; 5 carried into implementation; words 627 → 851 (×1.36, fixes exempt).

## Goal

G3 of the programme bounded-waits: one wait contract (ADR-0114,
`harness.wait-contract`) and every wait verb keeps it. This ticket is the
`relais programme wait <slug> <id>` verb. Today it gives up after 8 hours
(`WAIT_BOUND`), which the Bash tool's 10-minute kill ends first, and its
exits disagree with the contract (no report 4, no launch record 10, give-up
1 with two `next:` lines). Rules: `reliability.every-wait-is-bounded`,
`reliability.retries-are-bounded` (ADR-0031); `cli.compat.interface-is-public`
(exits change).

## Steps

Files: `crates/relais/src/cli/programme/launches.rs` (`wait_command`, `WAIT_BOUND`, `POLL`), `crates/relais/src/cli/programme/launch.rs` (`print_end`), `crates/relais/src/cli/outcome.rs`, `crates/relais/src/cli/mod.rs` (the `Wait` arguments).

1. **Cap.** `--wait SECONDS` (default 540; above 570 is a usage error, exit 2;
   0 reads once). Measured on a monotonic clock from the first line of the
   verb; the last sleep is cut to the time left. Replaces `WAIT_BOUND`. The cap covers the whole verb: the exit-status settle after the session ends (`EXIT_SETTLE`, 30 s) is cut to the time left and checks for a signal while it runs.
2. **Exits.** DONE 0; HELD 10 (a HELD report is read by name, not just "a
   report was present"); ended with no report 11 (was 4); cap reached 75
   (was 1); no launch record 3 (was 10); launch unreadable 1; 130 and 143 on
   SIGINT and SIGTERM. New `CliOutcome` variants (`WaitUnknown`, `WaitBad`, `WaitBlocked`, `WaitPending`) carry 3, 10, 11, 75; like the signal variants they stay out of the injectivity list, since those codes are the wait's own (ADR-0114). `outcome.rs` docs and README gain them.
3. **Last line.** At 75, 130 and 143 the last stderr line is
   `rerun: relais programme wait <slug> <id> --dir <dir>` (`--dir` only when
   given, `--wait N` only when not 540, shell-quoted). No other exit prints it.
   The old two `next:` lines on a give-up go. Exit 3 keeps `run: relais programme launches <slug>`; exits 1 and 11 from failed reads keep the "lost sight of session" warning and the `claude --resume <session>` hint (no `rerun:` there).
4. **Signals.** `interrupt::defer()`; the loop checks `pending()` each poll,
   prints one "stopped waiting" line and the rerun line, exits 130 or 143. The
   session and its claim are left alone, as today.
5. **`--json`.** One object on stdout whatever the exit: `verb`, `target`,
   `state`, `exit`, `elapsed_s`, `cap_s`, `polls`, `detail`, and `rerun` on
   75/130/143. `detail` carries the old keys (`repo`, `slug`, `ticket`,
   `session`, `driver`, `report`, `result`, and the session's own exit status
   as `session_exit`); the old top-level duplicates go and `exit` is the
   verb's exit. CHANGELOG names this as breaking; the only consumers found
   are this repo's tests. Progress heartbeat stays on stderr, at most one line
   per 30 s.
6. **Reads.** The first read is immediate. A failed read of the launch record, the claim holds or the observation
   is retried at the next poll (a missing record file keeps today's tolerance); 5 in a row end the wait: 11 when an earlier
   read had succeeded, 1 when none had.
7. **Poll interval: a stated exception (the ticket allows it).** The verb reads a local file and
   process table, not a remote host, so it keeps its fixed 200 ms `POLL`
   (no growth, no jitter): there is no host to spare. Stated in `--help`,
   the module comment and the Resolution, which t11 may cite.
8. **Callers, same release.** In `crates/greenlift-programme` (also `cargo test -p greenlift-programme`), `launch.rs` briefs (number only; t04 owns the loop wording): `Bash timeout set to 540000
   ms` becomes 600000 (lines 161 and 647, test needle included);
   `resume.rs` prompt names `relais programme wait` with "75 means run the
   `rerun:` line again". `install/mod.rs:1583` only asserts a gone phrase and no live skill text names the verb: no change (stated in the Resolution). `claude-plugin/tests/programme.test.ts` is checked and changed only if it reads these exits.
9. **Size.** `wait_command` is split into a poll step and a pure exit mapping, unit-tested.
10. **Docs.** `--help` text, CHANGELOG Unreleased, the exit table in
   `outcome.rs` and README.

## Non-goals

- Whether it becomes `relais wait ticket` (t04's). No change to what an agent does once the wait ends (N1).

## Code review

- relais: backend, lang:rust, unix, architect (tui left out: a CLI verb with no screen)

## Verification

Tests (`tests/programme_clear.rs`, which already drives the verb with a
fake session): `--wait 0` on a running session exits 75 with `rerun:` last on
stderr and `--json` carrying the contract keys; `--wait 571` exits 2; a short
`--wait 1` ends 75; DONE 0; HELD 10; no report 11; no launch record 3;
unreadable launch 1 (5 failed reads, none ever succeeded); 5 failed reads after a success 11; `exit` is the verb's code and `session_exit` the session's; `--wait 1` ends within 2 s (process start included); SIGINT and SIGTERM give 130 and 143 with the rerun line
and leave the session running; `rerun:` absent on 0/10/11/3. Unit tests for
the rerun-line quoting and the cap check. `cargo test -p relais`, clippy,
fmt, and the repo's own checks before push.

After release the Resolution names the release; a Bash-tool kill of the verb is a rollback trigger.


## Full reviews (reference)

- backend: approve-with-changes (files named, callers, tests); delta: carried that a cap hit during the settle is read by the report, a missing record on the first read is 3, one that vanishes later keeps the last record read.
- rust: approve-with-changes (`exit_code` injectivity: new variants stay out of the list like the signals; size split; retry covers holds and observe).
- unix: approve-with-changes (cap covers the settle; heartbeat; last-line hints).
- tui: approve-with-changes (heartbeat stderr only; breaking `exit`; hints kept at exits 3, 1, 11).
- architect, po: approve-with-changes (poll exemption recorded in the Resolution; callers in `greenlift-programme`; post-release measure).

<!-- panel: repos=relais adds=contract -->
