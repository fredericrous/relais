---
status: done
branch: prog/follow-ups/nutty-moth-orphaned-yes-processes-leaked-by-an-under-load-t
repos: [relais]
adrs: []
ticket: relais:follow-ups/nutty-moth-orphaned-yes-processes-leaked-by-an-under-load-t
plan-id: p-01MANFD8VCHH24T4RK7K3EV5RE
---
# CPU load dies with its command

## Review panel

👉 **Decide:** none — a load that watches its command cannot be leaked by a trap that fails.
📍 relais · 1 phase · next: implement. Panel: backend, lang:rust, tui, unix (sonnet).
⚠ codex: usage limit until 2026-12-26, no review.
**Changed by review:** double fork; tests own a process group; burners found by argv, never by `yes`.
**Verdicts:** 4 approve-with-changes, 2 after the delta; 3 carried into implementation; words 636 → 801 (×1.26); merge 1.
📄 Full reviews: [2026-12-25-load-dies-with-its-command.reviews.md](2026-12-25-load-dies-with-its-command.reviews.md)

## Picture

```
 scripts/under-load.sh 4 cargo test ...
        |
        +-- starts 4 burners, each told pid P (the script's own)
        |
        +-- exec cargo test ...      same pid P, own signals and exit code
                 |
                 P ends: exit, panic, timeout, kill -9
                 |
   burner: "is P alive?" -- no --> burner exits by itself
```

The picture shows that each burner watches the command, so nothing has to
remember to stop it.

## Goal

A session that checks a test under CPU load leaves no load process behind,
however the check ends. No test in the tree spawns `yes`: the four orphans of
2026-12-17 came from a command a session typed.

Evidence. At 11:41:14Z the four `yes` were 4:30:08 old, so they started at
07:11:06Z. At 07:11:05Z the session of ticket f197 ran, in the Bash tool:
`trap 'kill $(jobs -p) 2>/dev/null' EXIT; for i in $(seq 4); do yes >/dev/null & done; …`
The tool runs zsh, where `$(jobs -p)` is a subshell with no jobs, so the trap
runs `kill` with no argument and `2>/dev/null` hides the error. Reproduced on
this host: 4 of 4 survive a normal exit. A trap on saved pids also leaves 4 of
4 when zsh gets TERM without a signal trap.

## Non-goals

- The lease and red-candidate tests (f195, f196): they spawn no `yes`.
- Recipes in closed tickets and plans: they are history.
- A greenbelay guard against a hand-typed burner in every repository: a
  leftover for greenbelay's own map.

## Code review
- relais: backend, lang:rust, unix (tui left out: one usage line and one stderr notice)

## Behaviour

`scripts/under-load.sh <burners> <command> [args...]` runs the command while
`<burners>` processes each keep a CPU busy.

- The script starts the burners, then `exec`s the command, so the command keeps
  the script's pid, its signals and its exit code. No trap is involved.
- A burner is a shell loop that checks the command's pid between short spins,
  and exits when that pid is gone. This holds after `kill -9` too, which no
  trap survives. "Gone" is the answer `No such process`, as in
  `scripts/test-tmpdir.sh`: a refused signal keeps the burner running. A zombie
  counts as present until its parent reaps it.
- A burner is started as `( burner & )`, so it is not a child of the command
  (which could otherwise wait for it), and holds none of its stdin, stdout
  or stderr, so a pipe reading the command's output still ends with it.
- Before the `exec`, one line on stderr says how many burners run. Stdout is
  the command's alone.
- No command, or a burner count that is not a positive integer: usage on
  stderr, exit 2, nothing started. A command that does not exist: the shell's
  own status (127, or 126 from macOS's `sh`), and the burners end.
- `-h` or `--help`: usage on stdout, exit 0.
- A burner that cannot start: a non-zero status, and the command does not run.
- `AGENTS.md` (Tests) names the script as the way to load the CPU, in place of
  a hand-typed `yes &`.

## Stock option

- `stress-ng --timeout`: not installed here nor on a CI runner, and it stops
  at a time, not when the command ends.
- `timeout N yes`: bounds the leak but does not end it with the command, and
  coreutils is not stock on macOS.
- `greengate slot run` with parallel suites: the first choice when the load
  can be real tests; it gives no fixed CPU load beside one small test.

## Phases

- [x] Phase 1: the script, its tests and the pointer to it:
  `scripts/under-load.sh`, `crates/relais/tests/it/under_load.rs`,
  `crates/relais/tests/it/main.rs` (`#[cfg(unix)] mod under_load;`), `AGENTS.md`,
  and the ticket's Resolution, closed:
  `docs/programmes/follow-ups/nutty-moth-orphaned-yes-processes-leaked-by-an-under-load-t.md`

## Verification

A burner is a forked `sh` that keeps the script's arguments, so `pgrep -f`
finds it by a marker in them. The tests start the script in its own process
group with a guard that kills the group on drop, so a red run leaks nothing.
They reap the command, then poll for burners up to a 30 s deadline.

| Input | Expected | Actual |
|---|---|---|
| `cargo test -p relais --test it under_load` | the asked number of burners while the command runs, none with the command as parent; none after exit 0, exit 101 and SIGKILL; status kept; a missing command gives 126 or 127 and no burner; bad usage (no command, `0`, `x`) exits 2; `--help` exits 0; the output pipe closes while the burners run | 6 of 6 pass; 20 of 20 runs beside 12 burners, slowest 2.68 s, host load up to 179. A missing command: 126 with macOS `sh`, 127 with dash |
| the same tests with the burner's pid check always true | red within the deadline, and no burner left | 3 tests red in 30.6 s, 0 left. Also red with 0 left: a burner run in the foreground (4 tests), a burner holding the output (1 test) |
| f197's check, from zsh: `scripts/under-load.sh 4 cargo test -p greenlift-programme owner_record` | 4 burners during the run, each busy in `ps -o %cpu`; tests pass; none after | 4 burners, 33 to 35 % CPU each on a host at load 30, parent launchd; 4 tests pass; 0 after; no `yes` |
| the same, killed with `kill -9` mid-run | 4 burners before the kill, none a few seconds after | 4 before, status 137, 0 after 2 s |
| Ctrl-C in a terminal (a pty), 3 burners around `sleep 60` | the command ends by SIGINT, no burner left | 3 during, SIGINT, 0 after 1 s |
| the same tests with `/bin/dash` as the script's shell | pass | the first version failed here and on ubuntu CI: dash kept a copy of the output pipe in the burner. With the redirect as an `exec`, 6 of 6 pass |
| `ulimit -u 5`, then the script | the command does not run, no burner left | macOS `sh`: fork refused, status 128, 0 left |

## Implementation review

- implementation-review (opus): approve after 2 deltas; 7 findings fixed: bounded waits, `--help`, reasons on discards, plan wording (149k tokens).
- code-review-backend (sonnet): approve after 1 delta; bounded waits, a burner that cannot start (80k tokens).
- code-review-language, lang:rust (sonnet): approve after 1 delta; bounded waits (66k tokens).
- code-review-unix (sonnet): approve after 1 delta; `--help`, exit statuses in the header (63k tokens).

## Decision log

- 2026-12-25: ubuntu CI was red on the output-pipe test. The redirect moved from the call to an `exec` in the subshell.
- 2026-12-25: written by hand, not through a relais run: one small script and its test.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=94c0ee6c5c3d -->
