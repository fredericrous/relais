---
status: open
branch: prog/fleet-orchestrator/t40-herdr-pane-for-resumed-sessions
repos: [relais]
ticket: relais:fleet-orchestrator/t40-herdr-pane-for-resumed-sessions
plan-id: p-01M9KZQ4TYSQH08SRBT7XJY2X5
---
# Sessions the watcher resumes get a herdr pane

## Review panel

none — approve if a pane per resumed driver or root, ended by its exit file, is the bet.
📍 relais · 2 phases · 1 PR · next: Phase 1. Panel: backend, rust, unix, tui, architect, po (sonnet).
**Changed by review:** exit-file protocol and bounds (pid, 48 h, grace); `Viewed`-free open seam; Verification restored.
**Verdicts:** round 1 six approve-with-changes; round 2 backend approve-with-changes, 2 rejected (thread, success log); words 254 → 557 (×2.2, all blocking/wrong-statement fixes).

## Non-goals

No pane for event model runs; no `claude --resume` opened on its own; no
change to how a resume is decided or stamped.

## Goal

A dead driver or root session the watcher resumes shows up in herdr's
`relais` workspace, tab `sessions`, as a pane named `<role> <first 8 of the
session id>`, reused by name when the same session is resumed again. herdr
stays off the critical path: any failure is one watch-log line and the resume
goes on.

## Phases

### Phase 1: the follower, in `crates/relais/src/cli/programme/follow.rs` and `crates/relais/src/cli/mod.rs`
`relais programme follow <session> --exit-file <path> --pid <n> --label <name> [--cwd <dir>]`
(`--exit-file`, `--pid` and `--label` require each other; a lone one is a usage
error). A resumed session has no launch record, so this mode skips the record
lookup, `alive`, `end_line` and the ticket-keyed `mark_ended`, and still tails
the transcript. The path is the resume's own `Resume::files()[2]` (stem
`<session>-<unix secs>`, so each resume has a fresh one, written by the
detaching shell when the process ends). The follower ends when that file is
non-empty (`ended (exit <n>)`, `exit unknown` if unparsable), when `--pid` is
gone and the file is still empty after a 2 s grace (`ended (exit unknown: no exit file)`), or after 48 h. It
then prints the `cd <dir-quoted> && claude --resume <id>` line on its own line,
plain text, renames its pane `<label> [ended]` (not after the 48 h stop: the session may still run), and exits 0 whatever the
resume's code. It writes no file. Without these flags the follower is
unchanged. Tests: exit file `3`, empty-then-`3`, garbage, pid gone, a stale
other-stem file ignored, lone-flag usage error.

### Phase 2: opening it, in `crates/relais/src/cli/programme/launch.rs`, `crates/relais/src/cli/programme/watch.rs` and `crates/relais/src/cli/programme/watch/roots.rs`
A `Viewed`-free `open_pane_for(cli, tab, pane, command, watch_dir, skip)` (t38's skip stamp: a launch honours it, a resume ignores it but still stamps a failure) that
`open_viewer_with` also delegates to (herdr calls bounded as in t35, one
deduped watch-log line on failure). The resume paths call it after the resume
succeeded (`Ok(pid)` arm at `watch.rs` spawn and `roots.rs` spawn_resume), once
the stamp is already written and the `Action` built, so a pane failure cannot
change it. Tab `sessions` (global on purpose: a driver spans programmes; the
ended-cap of 6 applies to it), pane label `driver <id8>` or `root <id8>`; the
`[ended]` form still matches reuse by name. Tests: fake herdr records pane
`driver abcd1234`; a second resume reuses it; a missing herdr leaves the
action `Resumed` with one log line.

## Verification

- Resume of a driver with a fake herdr: pane `driver abcd1234` recorded in tab `sessions`; a second resume of that session reuses it.
- Exit file `3`: the follower prints `ended (exit 3)` and the resume line (tested through `wait_resumed`); the `[ended]` rename is `mark_ended`, the t35 code path, checked by reading and by the live tick.
- herdr absent or failing: the action stays `Resumed`, one watch-log line; the herdr client's one budget (`TOTAL`, 6 s) per resume bounds the added latency (no thread: the tick process exits when done).
- Process gone with an empty file: after a 2 s grace, `ended (exit unknown: no exit file)`.
- `cargo test -p relais`; `cargo clippy --all-targets -- -D warnings`. After release, the share of resumes with a pane and the herdr watch-log lines per day show whether it holds; a resume delayed past that budget is a rollback. Success writes no log line (rejected: one per resume is noise).

## Code review

backend, lang:rust, unix

<!-- panel: repos=relais -->
