---
status: done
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
5. Tests, in `session_state.rs` and `crates/relais/tests/find_session.rs`: an
   `ended` line with no registry keeps the name, and with no previous line
   writes none; a rename shows in the next line; a long name is cut and still
   found; `find_by_name` puts a live session before an ended one, breaks a
   same-second tie by the later `nameSince`, skips a non-session file and a truncated
   last line; the CLI (hook working, registry file removed, hook ended) prints
   the end time, `--json` parses, and a miss exits 10 with empty stdout. The
   tab and newline escape and the per-file tail bound are by construction
   (`escaped_name`, `last_line`), not tested; no timing assertion.

## Verification

- Check: a registry file with name `foo`, then `relais native session-state`
  working and ended against a temp state dir; `relais find-session foo` prints
  the session and `ended` with its time, exit 0; `relais find-session nope`
  exits 10.
- `cargo test -p greenlift-programme session_state` and the `relais` CLI test: the tests listed in step 5 pass, 0 failed (`session_state`: 17 passed).

## Outcome

- `crates/relais/tests/find_session.rs` (registry name `follow-ups/held`, hook
  `working`, registry file removed, hook `ended`): `find-session` printed the
  session as `ended` with a `…Z` time, `--json` parsed, `nope` exited 10 with
  empty stdout. Passed.
- `cargo test -p greenlift-programme session_state`: passed.

## Implementation review

- implementation-review (opus): round 1 rework (tests missing, bool flag, no ceiling); all fixed; Delta and confirming Delta approve.
- backend: round 1 approve-with-changes (long name unfindable, tests); fixed; confirming Delta approve; `unwrap_or(name)` fallback deliberate: unreachable, kept as a total match.
- lang:rust, unix, architect: round 1 approve-with-changes, findings fixed (is_ended, one read, doc summary, changelog column); Delta approve.
- Piloted: a real `/rename` then session end is not run here; the integration test fakes the registry with the test's own pid.

## Non-goals

The greenbelay `PreToolUse` hook on `SendMessage` and `work-overlap` reading
`ended`: a follow-up ticket the fold files. No backfill of old state files.

## Code review

- relais: backend, lang:rust, unix, architect (the `name`/`nameSince` state-line keys are a schema the greenbelay follow-up reads; tui left out: one non-interactive subcommand)

<!-- panel: repos=relais reviewers=backend,rust,unix,tui,architect,po body-sha=d527f7edf1ab -->
