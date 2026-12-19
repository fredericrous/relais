---
status: done
branch: prog/fleet-orchestrator/t49-tick-writes-reap-report-to-log
repos: [relais]
ticket: relais:fleet-orchestrator/t49-tick-writes-reap-report-to-log
plan-id: p-01MA8974GRARPFEB0FY8Z99S44
---
# The tick writes reap's report to a log

## Review panel

👉 **Decide:** none — approve if one appended, bounded log is enough.

📍 relais · 1 PR · next: implement. Panel: backend, rust, unix, tui, po, architect (sonnet).

**Verdicts:** 6 approve-with-changes, all applied by hand; backend delta approve-with-changes (one check added).

## Picture

```
tick -> reap_collect -> append_log -> <state>/orchestrator/reap.log (-> reap.log.1 at 256 KiB)
```

## Goal

The launchd tick sends stdout to /dev/null, so `reap --all`'s report (what it removed, what it kept and why) is lost. Keep that report readable after the fact.

## Steps

1. In `crates/relais/src/cli/programme/reap.rs`, split `reap_with` into `reap_collect` (runs, returns outcome and `Reaped`) and the printing, with `render_text` shared.
2. In `crates/relais/src/cli/programme/drive.rs`, the tick's hourly reap calls `reap_collect` and appends the text report through `append_log` to `<state>/orchestrator/reap.log`, headed by an RFC 3339 time and the exit status. An empty clean pass appends nothing; a reap that fails (`Err`) appends one `reap failed: <error>` line. Each record is one `write_all`, so two writers do not interleave. A failed append is one stderr line naming the path and the error, never a tick failure.
3. The log is bounded: once it holds 256 KiB, the next append first moves the whole file to `reap.log.1` (replacing any older one), so both together stay under about 512 KiB plus one report (roughly 10 days at about 1 KiB a pass). A rotation that races another writer may drop one old log; accepted for an hourly tick. The log takes the mode of the orchestrator directory. The `relais programme reap` command is unchanged. Read the log with `tail -n 50 <state>/orchestrator/reap.log`.

## Non-goals

No change to `relais programme reap` output or to the plist.

## Verification

Unit tests in `reap.rs` (`cargo test -p relais log_tests`): two appends of a kept worktree with its gate give both under their own header and no ANSI escape; a log of 256 KiB rotates whole to `reap.log.1` and `reap.log` holds only the new report; an empty clean pass writes no file and a failure writes one line; a state directory that cannot be created returns an error. The tick's call is checked end to end: one tick against a temp state directory holding a kept worktree; `<state>/orchestrator/reap.log` then holds an RFC 3339 header with the exit status, and `tail -n 50` shows the kept worktree and its gate.

## Outcome

Observed: `cargo test -p relais --bin relais log_tests` passes 6 tests: two appends each get a header and the kept worktree with its gate (no ANSI); a 256 KiB log moves whole to `reap.log.1`; an empty clean pass writes nothing and a failure writes one line; an exit-1 pass logs `(exit 1)`; an uncreatable state dir returns an error; a rotation fault still appends. The tick's step is now `log_reap`, tested directly with `Ok` and `Err` results. A live launchd tick was not run.

## Implementation review

- implementation-review: approve-with-changes; blocking holds-until marker added, `CliOutcome` passed, header-count assert; fixed.
- backend: approve-with-changes; tick step extracted to tested `log_reap`, rename fault non-fatal; fixed.
- lang:rust: approve-with-changes; NotFound tolerated, `log_path` shared, `render_text` private; fixed.

## Code review

- relais: backend, lang:rust (unix, tui, architect left out: no command-line output change, one small module)

<!-- panel: repos=relais reviewers=backend,language,unix,tui,po,architect body-sha=2a0348aa46c8 -->
