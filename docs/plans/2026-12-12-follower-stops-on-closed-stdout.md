---
status: done
branch: prog/fleet-orchestrator/t39-follower-stops-on-closed-stdout
repos: [relais]
ticket: relais:fleet-orchestrator/t39-follower-stops-on-closed-stdout
plan-id: p-01M9M039PN3SMV6JE80E48PT1E
---
# The pane follower stops when stdout closes

## Review panel

👉 **Decide:** none — approve if a write-failure exit is enough for a closed pane.
📍 relais · 1 phase · 1 PR · next: Phase 1. Panel: architect, backend, rust, po, tui, unix (sonnet).
**Changed by review:** only `BrokenPipe`/`NotConnected` exit quietly, others fail on stderr; transcript `Tail` injectable; idle-session limit and pilots stated.
**Verdicts:** round 1 six approve-with-changes; round 2 backend approve-with-changes; 1 carried (plan wording says only `BrokenPipe`; code also treats `NotConnected` as quiet); words 164 → 304 (×1.85, verification and limits stated).

## Non-goals

No change to what the follower prints, to pane naming, or to the herdr calls. `mark_ended` is unchanged for sessions that finish normally.

## Goal

`relais programme follow` exits when a write to stdout fails, so a closed pane leaves no follower polling the transcript once its session next writes a line. A follower whose session is idle notices a closed stdout only at its next write; no heartbeat is added.

## Phases

### Phase 1

In `crates/relais/src/cli/programme/follow.rs`: `say` takes a writer and returns its `io::Result`; the loop moves into `pump`, which propagates the first write error with `?`. `follow_command` returns `Accepted` quietly on `BrokenPipe` or `NotConnected` (no pane to tell; exit 0 as when `head` closes a pipe, Rust ignores SIGPIPE) and skips `mark_ended` (the pane is gone); any other write error prints `relais: follow stopped: <error>` on stderr and returns `OperationalFailure`. The transcript `Tail` is passed in so a test can feed a line. Tests with a writer that fails like a closed pipe: `pump` returns an error at the header write, at a transcript line inside the loop while the session still runs, and at the end line; an open writer gets the three lines; only `BrokenPipe` or `NotConnected` is a quiet exit.

## Verification

- `cargo test -p relais --bin relais follow`: the closed-stdout tests pass.
- Piloted: `relais programme follow <session> | head -n1` against a session still emitting lines: the process is gone within 5 s, exit 0, empty stderr; with `>/dev/full` it exits non-zero with a stderr line. A closed herdr pane is not piloted (its signal may differ); an idle session lingers until its next write.
- `cargo clippy -p relais --all-targets -- -D warnings` is clean.

## Code review
- relais: backend, lang:rust, unix (no screen change)


## Outcome

- `cargo test -p relais --bin relais follow`: 4 follower tests pass: closed writer ends `pump` at the header, at a transcript line while the record reads alive (`launched_at` now), and at the end line; an open writer gets 3 lines; only `BrokenPipe` and `NotConnected` are quiet exits.
- `cargo clippy -p relais --all-targets -- -D warnings`: clean (before the review fixes; `cargo fmt` and the pre-commit gate ran after).
- Not run: the `| head -n1` and `>/dev/full` pilots and a closed herdr pane. They need a live launched session; the unit tests cover the same write paths. An idle session lingers until its next write.

## Implementation review

- implementation-review: approve-with-changes; test liveness fixed (`launched_at` now), tail path and pilots stated as not run; candidates fine.
- backend, lang:rust, unix: approve-with-changes; same liveness fix, `eprintln!` replaced by `writeln!` that ignores errors, `NotConnected` justified in the doc comment, unique session id in tests.

<!-- panel: repos=relais reviewers=architect,backend,language,po,tui,unix body-sha=57e66ef9769d -->
