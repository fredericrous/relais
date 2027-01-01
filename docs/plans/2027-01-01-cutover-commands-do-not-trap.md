---
status: active
branch: prog/fleet-orchestrator/gamy-reef-a-command-that-traps-the-logout-signal-still-end
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/gamy-reef-a-command-that-traps-the-logout-signal-still-end
plan-id: p-01MB8T9FRX00GPKKRZ78JRA114
---
# Cutover commands do not trap

## Review panel

📍 relais · 1 phase · 610 words · next: implement Phase 1. Panel: backend, lang:python, tui, unix (sonnet-5-6), codex.
👉 **Decide:** none — approve if a pinned probe beats a job change.
**Changed by review:** settle delay and bounded wait; reset signals; v0.125.0 read.
**Verdicts:** 3 approve, 1 approve-with-changes; 3 carried; words 436 → 610 (×1.40).
(pending)

## Picture

```
logout: signal reaches a command (stop, drain, freeze)

command (relais 0.125.0, greenlift 0.129.0)
 |- no handler: dies of the signal -> job: Signalled  (pinned)
 '- a handler:  exits non-zero     -> job: `failed`   (none here)
```

No command on these paths traps the signal; a probe run by hand on macOS
(not in CI) checks that.

## Goal

The question left by still-chalk is answered and checked by a hand-run macOS probe: none of the `relais` or `greenlift` commands the cutover job runs in `stop`, `drain` and `freeze` traps a logout signal, so each dies of it and the job resumes. (The job does not check how `coordinator stop` ended: `freeze` goes on either way.)

## Non-goals

- Any change to `scripts/greenlift-cutover.py` or to either binary.
- `programme tick`, which does defer `SIGINT` and `SIGTERM` and exits 130 or 143: the job runs it only in `verify`, and a failure there reverts, as still-chalk decided.
- `ps`, `lsof` and `git`, which are not `relais` or `greenlift`.
- No real logout is run.

## Code review

- relais: backend, lang:python, unix (tui left out: no command or terminal output changes)

## Behaviour

Read from source, at `v0.125.0` (the old binary), `v0.129.0` and main: handlers come only from `interrupt::defer` (`programme` verbs and `wait`) and `on_stop_signals` (the interactive `slots` view and `programme` waits). `doctor`, `orchestrator stop` and `start`, `coordinator stop`, `slots --once` and `migrate` install none. Read on 2027-01-01 for all three.

The `logout` scratch case gains a third part, in its own armed home. It probes these, with the job's own argv: `orchestrator stop --reason <r>`, `slots --once`, `coordinator stop`, `doctor --json` and `orchestrator start` on the seeded old `relais`, and `migrate --dry-run` on the new `greenlift` in `staged/` (never a bare `migrate`). For each, and for `SIGTERM`, `SIGHUP` and `SIGINT`:

- start it with those three signals reset to `SIG_DFL` and unblocked in the child, whatever the scratch run inherited, and with stdout and stderr on a pipe filled until a one-byte non-blocking write fails, then set back to blocking, its read end held open;
- wait 2 s, well past the time the command takes unblocked, so the signal does not land during startup, and check that it is still running;
- send the signal, and require within 10 s that it ends by that signal (a negative return code), which is what `Mac.check_signal` reads.

A command that exits by itself, ends any other way, or is still running 10 s after the signal (a handler that only records, with the write restarted) fails the case with its argv, signal and return code or `still running`; the probe then kills it. The case prints the third home's path on failure, as it does for `second home:`.

The probe signals a command while it writes, not at every point of its run: the source reading covers the rest.

## Phases

- [x] Phase 1: the probe and the third part of `case_logout`: `scripts/greenlift_cutover_scratch.py`.

## Verification

- `python3 -I scripts/greenlift_cutover_scratch.py --release <v0.129.0 assets> logout` passes, with one line per command probed. Actual: passes; six lines, old `relais 0.125.0+fabric.1`, new `greenlift 0.129.0`.
- The probe goes red on a command that traps: the same function, run once by hand against a Python child that handles `SIGTERM` with `os._exit(1)` and then `os.write(1, b"x")`, fails naming return code 1; against one whose handler only returns, it fails as still running. Actual: return code 1; still running.
- The `logout` case also passes under `nohup`. Actual: passes.
- `python3 scripts/test_greenlift_cutover.py` still passes. Actual: 52 of 52.

## Decision log

- 2027-01-01: decided-by: agent (ADR-0080): record and pin, no job change. Reading a non-zero exit as an interruption would hide real failures, and no command on these paths traps.
- 2027-01-01: the settle is three times the command's unblocked run, at least 2 s, not a fixed 2 s: `doctor --json` took about 6 s on the loaded host, so 2 s signalled it before it wrote (backend review).

## Full reviews (reference)

- Round 1: backend, lang:python, tui, unix all approve-with-changes; 18 findings accepted.
- Round 2: backend, lang:python, unix approve; tui approve-with-changes (1 low: print a line per command, carried).
- Codex: approve-with-changes, 2 medium, carried: check both binaries' versions; restore each command's preconditions (stop in force, coordinator up) before each trial.

## Outcome

Held on 2027-01-01, not merged. The relais run `run-6640300493aa4-ac8c` ended `budget_exhausted`: its `pre-commit-cargo-test` stamp ran 3285 s (load average about 25 to 37). The change is its candidate plus the review fixes, made by hand; the Verification actuals are from that result.

Left to do: the ticket's Resolution, PR and merge.

## Implementation review

- implementation-review: approve-with-changes, then Delta the same, 4 fixed; 97k 80 s, 42k 100 s.
- deliberate: Behaviour keeps "2 s" (Decision log has the change); the timing run's exit status is unread: the binary's signal disposition is the same on an error path.
- backend: approve-with-changes, then approve; lang:python the same; unix approve. All findings fixed.

<!-- panel: repos=relais adds= reviewers=backend,lang:python,tui,unix body-sha=198183b77839 -->
