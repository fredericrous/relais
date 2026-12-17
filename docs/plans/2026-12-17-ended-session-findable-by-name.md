---
status: active
branch: prog/fleet-orchestrator/t54-ended-session-findable-by-name
repos: [relais]
ticket: relais:fleet-orchestrator/t54-ended-session-findable-by-name
plan-id: p-01MA1VWWC658WAQ2MAMBT14CFN
---
# An ended session is findable by name

## Review panel

👉 **Decide:** none — approve if a name in each state line plus a lookup command is the right first half.

📍 relais · 1 phase · next: Phase 1. Panel: backend, rust, unix, tui, architect, po (sonnet).

**Verdicts:** 6 approve-with-changes in round 1, all accepted; round 2 backend and rust approve-with-changes, accepted.

## Goal

An ended session is findable by name. The session's name lives only in Claude
Code's registry, which is removed at exit, so the `ended` state line names no
one. Record the name in each state line and look a session up by it. This plan
delivers the record and the lookup only: the ticket's `SendMessage` refusal and
its piloted hook check are the greenbelay follow-up, and the ticket's items 3
and 4 stay open until it lands.

## Phases

### Phase 1: record and look up

1. `HostEntry` (`crates/greenlift-core/src/procs/session.rs`) reads `name` and
   `nameSince`; `RegistryIdentity`, `registry_identity`, `Record`, `last_record`
   and `HookLine` (`crates/greenlift-programme/src/programme/session_state.rs`)
   carry them. Each state line writes `name` (cut by `truncated` to
   `NAME_BYTES = 500`, so with cwd 1000 and kind 200 a line stays well inside
   `TAIL_BYTES` 4096) and `nameSince`; a rename is a
   new line's name. Old lines without them read as null.
2. A line takes `name` and `nameSince` from a live registry entry when one is
   read, else (the `ended` line, the registry file being gone) inherits both
   together from the session's previous line; with no previous line it writes
   none. A registry entry with no name stays unnamed.
3. `session_state::find_by_name(state_dir, name)` reads each state file's last
   complete line (an unreadable file, a non-uuid file or a truncated last line
   is skipped) and returns every session whose line names it: a not-ended one
   first, then newest `at`, then `nameSince`, then higher session id.
4. `relais find-session <name> [--json]` in `crates/relais/src/cli/mod.rs`
   (distinct from `relais programme session`) prints one tab-separated line per
   match (tab, newline and CR in a name escaped as `\t`, `\n`, `\r`), `name`, full session id, state, and an RFC 3339 UTC time (the repo's existing time helper, no new crate) for an
   `ended` one; `--json` prints one object per line with keys `name`, `id`,
   `state`, `ended_at`. Exit 0 when found; 10 (`UnknownRun`, the repo's "not on record") when no record carries the name,
   with stdout empty and stderr naming the state dir; more than one session
   adds a stderr note. Inheriting reads the previous line then appends with no lock, so two hooks racing at exit can lose the name (as `sticky_tty` documents); a miss can be false. Sessions that ended before this ships carry no name and
   are not backfilled: a miss does not prove a session never ended.
5. Tests: a line carries the name; an `ended` line with no registry keeps it,
   and with no previous line writes none; a long name is cut at a character
   boundary and the line stays in the tail; `find_by_name` picks a live session
   over an older ended one of the same name, breaks a same-second tie stably,
   skips a truncated last line, finds a name with `/`, keeps a name holding a tab and a newline on one escaped line, and over 500 state files
   reads at most `TAIL_BYTES` per file (no timing assertion); the CLI prints the end time, exits 10 on a miss, and
   `--json` parses.

## Verification

- Check: a registry file with name `foo`, then `relais native session-state`
  working and ended against a temp state dir; `relais find-session foo` prints
  the session and `ended` with its time, exit 0; `relais find-session nope`
  exits 10.
- `cargo test -p greenlift-programme session_state` and the `relais` CLI test: the tests listed in step 5 pass, 0 failed.

## Outcome

- `crates/relais/tests/find_session.rs` (registry name `follow-ups/held`, hook
  `working`, registry file removed, hook `ended`): `find-session` printed the
  session as `ended` with a `…Z` time, `--json` parsed, `nope` exited 10 with
  empty stdout. Passed.
- `cargo test -p greenlift-programme session_state`: passed.

## Non-goals

The greenbelay `PreToolUse` hook on `SendMessage` and `work-overlap` reading
`ended`: a follow-up ticket the fold files. No backfill of old state files.

## Code review

- relais: backend, lang:rust, unix, architect (the `name`/`nameSince` state-line keys are a schema the greenbelay follow-up reads; tui left out: one non-interactive subcommand)

<!-- panel: repos=relais reviewers=backend,rust,unix,tui,architect,po body-sha=5b53649a3ba5 -->
