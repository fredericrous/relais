---
status: done
branch: prog/fleet-orchestrator/salty-harbor-build-the-one-shot-job-that-switches-this-mac-to
repos: [relais]
ticket: relais:fleet-orchestrator/salty-harbor-build-the-one-shot-job-that-switches-this-mac-to
plan-id: p-01MB3JFGXSEF9KXFC3CYHH0W7Y
---
# A one-shot job that switches this Mac to greenlift

## Review panel
📍 relais · 4 phases · 1 release · 2 merge candidates · 1440 words · next: implement Phase 1. Panel: backend (sonnet-5-6).
**Verdicts:** 1 approve-with-changes; 19 carried; words 871 → 1440 (×1.65).
👉 **Decide:** none; the programme's approval covers it, and arming stays the person's.
**Changed by review:** resume and revert rules; fail-closed drain; `cancel`.

## Picture

```
 person: arm ─► stage + plist ─► launchd: run
                                    │
 stop ─► drain ─► freeze ─► clear ─► migrate ─► swap ─► verify ─► start
   │      │                  └─────────┴─────────┴────────┘         │
   │      └─ 12h wall: lift own stop   fails: revert, lift own stop │
   └─────────── receipt.json written before every phase ────────────┘
       migrate refused (runs, claims, socket): thaw, back to drain
```

The job waits for the Mac to drain, switches it, and reverts if a step fails.

## Goal

Build the job mild-goat's Resolution specifies ("The one-shot job", steps 1 to 9),
so that the person runs one command and this Mac moves from relais to greenlift,
or goes back to relais by itself. The job is not armed or loaded by this change.

Goals served (map anchor): none; the map has no `## Goal anchor`.

## Design

One file, `scripts/greenlift-cutover.py`, standard library only, run by
`/usr/bin/python3` (3.9). Three commands: `arm`, `run`, `cancel`. `cancel` leaves
a flag the job reads before step 4 only: it lifts the job's stop and ends
`cancelled`. Exit codes: 0 done, 1 not switched, 2 usage, 3 refused or the revert
failed and the stop is kept.

`arm` (the person's). Refuses with no terminal on stdin, with `CLAUDECODE` set,
when already armed, or when the directory of the binaries is not writable. It prints the nine steps, naming the plugin install and its two envelopes,
and asks for `yes`; anything else prints `not armed`. It keeps an earlier
receipt aside, so no old phase is resumed. Then it stages under `~/.local/state/greenlift-cutover/`:
the release (`gh release download`, or `--from <dir>`), checked against
`SHA256SUMS`; a copy of the installed binary; a copy of itself; `job.json`
(paths, limits, `PATH`). It refuses a set path override (`RELAIS_*_DIR`,
`GREENLIFT_*_DIR`, `CLAUDE_CONFIG_DIR`, `GIT_CONFIG_GLOBAL`, `XDG_CONFIG_HOME`):
the job runs on the default locations. It refuses when the staged ledger schema differs from
the installed one, or when the staged (stock) `doctor`, pointed at this Mac's
relais config directory and a scratch state directory, reports `shared_state`
failing, which is how it says coordination is `external`. It writes
`~/Library/LaunchAgents/greenlift.cutover.plist` (`RunAtLoad`, no `KeepAlive`,
`AbandonProcessGroup`, both log paths on `job.log` in the staging directory)
and bootstraps it. Its last lines name the receipt, the log and `cancel`.

`run` (launchd's). `receipt.json` is both the record and the phase file, written
atomically before each phase, on each change of holders and at the end; it leads
with `outcome`, `summary` and `next` (a command, or null). `run` holds an
exclusive lock. A phase may be entered again (a restart, or 5 back to 2): backups
and before-facts are written once, moved paths accumulate, and a stop carrying the
job's reason stays the job's. `SIGTERM`, `SIGHUP` and `SIGINT` only set a flag: a
running `migrate`, revert or install is left to finish, then the job thaws and
exits, keeping the plist and the phase, so the next login resumes (the plist's
`ExitTimeOut` leaves that child time). Entering the revert
is recorded in the receipt before its first step; a restart then continues the
revert, skipping the steps already done, and never re-enters a forward phase. A
restart in phases 4 to 7 freezes again first, then reverts. The phases:

1. stop: `relais orchestrator stop --reason "greenlift cutover"`, only when no
   `stop.json` exists; record whether the stop is the job's.
2. drain: the staged `migrate --dry-run` names open runs and held claims;
   `stranded.pid`, `sweep.pid`, `reap.lock` and `relais slots --once` name
   detached passes and event runs. Wall: 12 hours from the first drain, kept
   across a restart. At the wall: lift the own stop, outcome `drain_timeout`
   with the holders. Drained means: the dry run named no run, claim, unreadable
   store or held migrate lock, and no pass or event run is left. An unreadable
   dry run fails the job; it never counts as drained.
3. freeze: `SIGSTOP` the processes whose argv holds
   `<home>/.local/bin/relais-tick-loop`, wait (bounded) for their tick children to
   end or become zombies (a stopped parent cannot reap), then
   `relais coordinator stop`. `SIGCONT` on every exit path and start; before the
   first `SIGSTOP` a watchdog is forked that sends it when its pipe to the job
   closes, which covers `SIGKILL`.
4. clear: only while `~/.local/state/relais` is a real directory (never touches a
   migrated state). No process holds a file under `greenlift` (`lsof +D`, judged by its output), then
   rename it to the first free `greenlift.rolled-back[-n]`. Move aside a
   `-wt-` path the dry run calls no checkout and that has no `.git`, and the
   in-place markers of clean trees; a dirty tree fails and is named.
5. migrate: `--dry-run` exit 0, then `migrate`. A refusal a drain can fix (runs,
   claims, a socket) thaws and returns to phase 2; any other refusal fails at
   once, since 12 hours would not change it.
6. swap: keep `settings.json` (written once) and the shape of `relais` (a file or
   a symlink; the binary's copy is `arm`'s), rename copies of the new one over `relais` and
   `greenlift`, `greenlift install --claude --hooks --user --write` (0 or 13
   pass), then require `claude plugin list --json` to show greenlift enabled at
   the staged version and no relais plugin (13 also covers a failed plugin step).
   Verify also refuses a failing `doctor` `hook-live`.
7. verify, still stopped: both versions; `doctor` names the greenlift
   directories and the same repository grant count; the ledger's run count is
   not lower; the thawed loop finishes a pass (`watch/last-tick` takes two new values, the
   touch at a pass's start and at its end). With no loop running,
   one `greenlift programme tick --quiet`.
8. start: `greenlift orchestrator start`, only when `stop.json` still holds the
   job's own reason.

A failure in phases 4 to 7: freeze, coordinator stop, `migrate --revert` (a
refusal for live work thaws, waits and retries within 12 hours), then `claude
plugin uninstall` and `marketplace remove` of greenlift (no greenlift command, which
would write its state again), the old binary back (and `greenlift` removed if it
was not there, else the one `arm` saved), the old plugin, `settings.json` when nothing else changed it since
the swap (its hash is recorded after each swap write and compared on entering the revert, before any plugin command; the answer is kept in the receipt), the leftovers, thaw, lift the own stop. The revert has failed when the migrate
journal still exists after `--revert` (a skipped checkout exits 0), or when
`settings.json` still names the new `greenlift` binary. A failed revert keeps the stop;
the receipt says so and names what is in place. A failure before phase 4 lifts the
own stop. Every exit that does not switch (`cancelled`, `drain_timeout`, a failure), including one after 5 went back to 2, first puts back what clear moved. A failed `orchestrator start` does not revert: it is past the point of no
return. The job removes its plist when it ends, however it ends. The new regular
files stand where Homebrew links: the receipt says to remove them before `brew
install` (raw-fabric's part).

The script never opens `machine.toml` and grants no trust.

## Phases

### Phase 1: the job, its tests and the scratch run


- `scripts/greenlift-cutover.py`: the job.
- `scripts/greenlift_cutover_scratch.py`: the scratch-`HOME` harness, with the
  real installed binary and the real release; a fake `launchctl` and tick loop.
  macOS, run by hand.
- `scripts/test_greenlift_cutover.py`: the pure rules (refusal classes, stop
  ownership, plist, version and grant parsing); CI's lint job runs it.
- `.github/workflows/ci.yaml`: that one line.

## Non-goals

Arming or loading the job on this Mac; Homebrew, `chezmoi apply`, the trust grant
and the tap (raw-fabric keeps them); any change to `greenlift` itself.

## Verification

- `python3 scripts/test_greenlift_cutover.py` passes.
- The scratch harness, `env -i` with a short scratch `HOME`, shows: the whole
  switch with each phase in the receipt; a revert from a real failure in each of
  clear (dirty in-place tree), migrate (a step that cannot move), swap (`claude`
  refuses the plugin install) and verify (a wedged tick loop), each leaving the
  0.125.0 binary reading its state and lifting only its own stop; and the drain
  wall with `drain_timeout` and the holders. Also: `SIGKILL` and `SIGTERM` while
  frozen, then a restart; a failed revert keeping the stop; a failed
  `orchestrator start` not reverting; `arm` refusing with no terminal and with
  `CLAUDECODE`; `cancel` during the drain; `SIGTERM` inside a revert, then a
  restart that finishes the revert without migrating again; a migrate refusal then
  `cancel`, with every moved path back.
- On this Mac afterwards: no `greenlift.cutover` in `launchctl list`, no plist,
  the real tick loop not stopped.

## Stock option

`greenlift migrate`, `orchestrator stop|start`, `install`, `doctor`, `slots` and
`claude plugin` do the work. None of them sequences the drain, the freeze, the
swap and the revert: the job is only that sequence.

## Verification results

Run on 2026-12-30, this Mac, installed relais 0.125.0+fabric.1 and the v0.129.0
release checked against `SHA256SUMS`.

| input | expected | actual |
|---|---|---|
| `test_greenlift_cutover.py` under 3.15 and `/usr/bin/python3` | passes | 19 tests OK under each |
| scratch `switch` | switched, every phase recorded | switched, stop to start; marker and leftover set aside |
| scratch `clear` | reverted | dirty in-place tree: reverted, marker and stray state where they were |
| scratch `migrate` | reverted | locked ref: `migrate` exit 1 after moving state, reverted |
| scratch `swap` | reverted, `settings.json` unchanged | refused plugin install: reverted, same bytes |
| scratch `verify` | reverted, earlier `greenlift` kept | wedged loop: reverted, both binaries byte-identical |
| scratch `wall` | `drain_timeout`, holders | the held claim and the busy ticket slot named |
| scratch `cancel` | cancelled; a second arm switches | cancelled, then switched |
| scratch `cancel_after_bounce` | cancelled, moved paths back | marker, leftover and stray state back |
| scratch `signals` (KILL), `term` (TERM) | loop thawed, restart reverts | watchdog thawed; TERM kept the plist; both reverted |
| scratch `hung` | revert ends the tick | tick ended, reverted |
| scratch `bounce` | back to the drain, same deadline | drain twice, one deadline, switched |
| scratch `term_in_revert` | revert resumes | reverted after restart, `migrate` entered once |
| scratch `revert_fails` | stop kept | checkout moved away: `revert_failed`, exit 3, stop file kept |
| scratch `start_fails` | no revert | `start_failed`, stop kept, `next` names `orchestrator start` |
| scratch `refuses` | nothing armed | `CLAUDECODE`, an override, no terminal, `no`: no plist, no launchctl call |
| staged `migrate --dry-run` and `doctor` on the real state, read-only | parseable refusals | run, claim, socket, stray, leftover, marker refusals; schema 53, 39 grants, no `shared_state` |
| this Mac afterwards | nothing armed, loop running, no stop | no plist, label or cutover directory; loop running; no stop file |

All 16 scratch cases passed together on the final code (tree `fe878f64f093`).

The first scratch runs let their tick loop start in this worktree, so those ticks
read the maps under `~/Developer`. Checked after: 0 worktrees reaped, no branch
listed as stranded, no launch or claim written, every map merge refused. The
harness now sets the programme root to its own home and gives git no ssh.

## Implementation review
- implementation-review: approve-with-changes, five passes; bounded drain, whole disarm, reported undo failures fixed (last 69k, 57 s).
- backend: approve; lang:python, unix: approve-with-changes. One pass beyond the Delta bound, since the push needs the pushed tree.
- Built beyond Design: a path `revert` cannot put back ends `revert_failed` and keeps the stop.
- deliberate: low, after the Delta: `main` lacks `mac = None`, so Ctrl-C inside `mac_from_env()` under `arm` tracebacks; nothing armed yet.
- deliberate: phases and outcomes stay bare strings (receipt values); unit and scratch runs stand in for launchd and the tick loop.

## Code review

- relais: backend, lang:python, unix (platform left out: one CI line; tui left out: one printed prompt)

## Full reviews (reference)

Verdicts: every seat approve-with-changes in every round (backend, lang:python,
platform, tui, unix, and Codex). Findings and dispositions are in the ledger
(`greenbelay plan-review`). Carried into implementation:

- cancel: exit and message per case; `arm` clears an old flag; full command printed.
- drain: moved paths come back on wall, cancel and unreadable dry run; the revert
  has its own 12 h window.
- verify: one `programme tick` exits 0 before the thaw; `hook-live` is ok; lsof
  errors fail closed; `arm` saves a pre-existing `greenlift`.
- a `swap started` mark with no hash restores `settings.json` and keeps the
  replaced file; a failed revert leaves moved paths where they are and names them.
- tests: plist interpreter, 3.9 run, the cases those lines name.

<!-- panel: repos=relais adds= reviewers=backend,lang:python,platform,tui,unix body-sha=b917ce15ac14 -->
