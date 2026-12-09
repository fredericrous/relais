---
status: done
branch: prog/fleet-orchestrator/t31-session-state-records-the-tty
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t31-session-state-records-the-tty
plan-id: p-01M9C1Z5FCKWW0TTCQYKK5KGQZ
---
# A dead terminal session is never resumed as detached

## Review panel

👉 **Decide:** none — approve if a recorded tty is enough to keep a dead terminal session the person's.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-5), codex.
**Changed by review:** a `true` sticks per process, also past a mid-hook exit; roots.json shows the tty evidence; ps parsing table-tested.
**Verdicts:** 3 approve-with-changes, 1 approve; 9 carried; words 593 → 725 (×1.22); remove 0, merge 0.
📄 Full reviews: [sidecar](2026-12-09-dead-terminal-session-never-resumed.reviews.md)

## Picture

```
hook (session-state)            tick (watch --all --resume)
  registry: pid, entrypoint       last line of sessions/<id>.state
  entrypoint != cli:              process alive?
    ps -o tty= -p <pid>             yes: ps -o tty=, else line's tty
  line += "tty": true|false|null    no:  line's tty
                                  attached = entrypoint cli or tty
dead sdk-cli, tty true ...... attached: left to the person
dead sdk-cli, tty false/none  detached: resumed as today
```

The hook keeps what only a live process shows, so the tick can still read it
after the process is gone.

## Goal

A terminal `claude` that inherited `CLAUDE_CODE_ENTRYPOINT=sdk-cli` registers
as `sdk-cli`. Alive, the tick's `ps -o tty=` marks it attached; dead, the tick
reads only the entrypoint and may resume the person's session headless. The
hook line records the tty, and the tick reads it for a dead process.

## Non-goals

- No change to the entrypoint rule (`cli` stays attached), the liveness
  judgement, the resume ladder or the stuck-relay path's registry lookup.
- The tick reads the last line only: it names the last process, the one
  judged (a resumed session gets a new pid and a new line).
- `tty: null`, or no field (lines written before), means unknown and keeps
  today's behaviour; a failed probe on a live process is a residual gap.

## Code review

- relais: backend, lang:rust, unix (tui left out: no prose output changes)

## Behaviour

- `relais native session-state` adds `"tty": true|false` to its line when the
  registry names a live process whose entrypoint is not `cli`, by the same
  `ps -o tty= -p <pid>` probe the tick uses; `null` when the entrypoint is
  `cli` (already attached), when there is no live process (an `ended` line),
  or when `ps` fails. A `true` sticks for the process: when the previous line
  names the same pid and process start with `"tty": true`, the new line keeps
  `true` whatever the probe says (a terminal closing under a live `claude` is
  still the person's session).
- The tick's evidence for a root session's terminal: for a live process (same
  pid and start), `true` when the live probe or the recorded `tty` says so,
  else the live probe, else the recorded value; for a dead one, the recorded
  `tty`.
- A dead `sdk-cli` session whose last line has `"tty": true` is attached: its
  plan is nothing, it is never resumed, and `roots.json` lists it
  `attached: true`, with a new `tty` field holding the evidence used
  (`true`, `false` or `null`). With `"tty": false` or no field, today's rule holds.

## Phases

- [x] Phase 1 — record and read the tty: `crates/relais/src/programme/session_state.rs` (HookLine and Record carry `tty`; `has_tty` moves here from the CLI, its `ps` output parsing split into a pure function with a table test), `crates/relais/src/cli/native.rs` (probe it when the entrypoint is not `cli`; keep a previous `true` of the same process, also when the process exits mid-hook: same pid, start no longer readable), `crates/relais/src/programme/watch/roots.rs` (pure `terminal()` choosing live or recorded evidence, tests), `crates/relais/src/cli/programme/watch/roots.rs` (use it), `crates/relais/tests/it/session_state_cli.rs` (the line carries `tty`), `changes/t31-session-state-records-the-tty.md`, `docs/programmes/fleet-orchestrator/t31-session-state-records-the-tty.md` (Resolution).

## Verification

| Check | Input | Expected |
| --- | --- | --- |
| unit | `cargo test -p relais --lib programme::watch::roots` | a dead `sdk-cli` `working` record with `tty: Some(true)` is attached and its plan is `Nothing`; with `Some(false)` or `None` it is detached and resumed; a live process with probe `Some(false)` and recorded `true` is attached |
| unit | `cargo test -p relais --lib programme::session_state` | `tty` round-trips through `append` and `last_record`; an old line without it reads `None`, as does a non-boolean value; the `??`, `?` and `-` sentinels read as no terminal |
| cli | `cargo test -p relais --test it session_state_cli` | a registry entry with entrypoint `sdk-cli` writes a boolean `tty`; one with `cli` writes `null`; the boolean equals what `ps -o tty=` says for the registered pid, and the `ps` parsing has its own table test (`ttys003`, `pts/0`, `??`, `?`, `-`, empty) |
| measure | `relais native session-state` wall time, 20 runs, before and after | under 20 ms added |
| piloted | worktree binary, scratch `RELAIS_STATE_DIR`: a state file whose last line is `working`, entrypoint `sdk-cli`, a dead pid, `"tty": true`; `relais programme watch --all --resume --json` | no resume line; `watch/roots.json` row `attached: true` |

## Outcome

Observed before the push (input → expected → actual):

- unit `programme::watch::roots`, `programme::session_state` → the rows above → 23 passed, among them the dead-terminal, live-terminal, sticky, odd-value and `ps` table cases.
- cli `session_state_cli` → `sdk-cli` writes the boolean `ps` gives, `cli` writes `null`, nothing printed → passed.
- measure, 40 runs each, debug build → under 20 ms added → median 26.6 → 36.6 ms, p95 30.6 → 40.7 ms (about 10 ms).
- piloted, isolated `RELAIS_STATE_DIR`, `RELAIS_CONFIG_DIR`, `CLAUDE_CONFIG_DIR`, `XDG_STATE_HOME`, `HOME`, registry files naming dead pids, kill switch on → attached fixture left alone, detached control would be resumed → no line for the `tty: true` session, `roots.json` `attached: true, tty: true, state: dead`; `would resume root …552` for the `tty: false` control.

## Implementation review

- implementation-review (opus): approve-with-changes (39k, 45 s) → Delta approve (16k, 13 s). Fixed: dated `holds-until:` ceiling on the sticky read-then-append race. deliberate: the sticky rule lives in `session_state::append`, not `native.rs` (better locus, Behaviour unchanged); the append test's start-time guard copies the existing one.
- backend (sonnet): approve-with-changes (29k, 19 s) → Delta approve (14k, 6 s). deliberate: no `ps` timeout (panel-rejected; measured +10 ms; a failed probe keeps the old rule); probe not skipped under a sticky `true` (10 ms, one shape).
- lang:rust (sonnet): approve-with-changes (28k, 14 s) → Delta approve (14k, 7 s). Fixed: race documented. deliberate: `has_tty` keeps its name (doc says it runs `ps`); the CLI test reads `ps` independently on purpose.
- unix (sonnet): approve (28k, 14 s). Applied its suggestion: an unreadable start counts as the same process only when the probe also got no answer.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=8e663a48433c -->
