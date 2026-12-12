---
status: open
branch: prog/fleet-orchestrator/t41-pilot-follower-on-closed-herdr-pane
repos: [relais]
ticket: relais:fleet-orchestrator/t41-pilot-follower-on-closed-herdr-pane
plan-id: p-01M9M45MBYN4BWN474CJ9PF169
---
# The follower reads a closed herdr pane as closed

## Review panel

👉 **Decide:** none — approve if a quiet exit on `EIO` is enough for a closed pane.
📍 relais · 1 phase · 1 PR · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** `libc` moves to unix dependencies and the check is `cfg(unix)`; SIGHUP and macOS-only pilot stated; EIO trade-off stated.
**Verdicts:** round 1 four approve-with-changes (one blocking, libc); round 2 backend approve-with-changes, rust approve-with-changes, tui, unix approve; 4 carried (inline cfg, live-check wording, Linux note, changelog line); tui's `isatty` rejected.

## Non-goals

No change to what the follower prints, to the herdr calls, or to the idle-session limit (a follower notices a closed stdout at its next write).

## Goal

Pilot result (live herdr, a probe that writes a line every 0.3 s on a pane's tty, then `herdr pane close`): the probe receives SIGHUP, and with SIGHUP ignored its next write fails with `EIO` (errno 5, "Input/output error"), not `EPIPE`. In Rust that is `ErrorKind::Uncategorized`, so the follower today prints `relais: follow stopped: ...` and exits `OperationalFailure` for a closed pane. Make it a quiet exit 0 like a closed pipe. This covers a follower that ignores SIGHUP (nohup, a background job); a foreground follower with the default SIGHUP action still dies by signal (129), the conventional terminal-closed outcome, and is left as is. EIO is treated as closed whatever stdout is (accepted: a real disk EIO on a redirected stdout also exits 0 quietly; `isatty` was rejected because it may fail on a hung-up pty).

## Phases

- [ ] Phase 1 — `stopped` also reads `raw_os_error() == Some(libc::EIO)` as a closed pane (quiet `Accepted`; behind `#[cfg(unix)]`, with `libc` moved from `[target.'cfg(unix)'.dev-dependencies]` to `[target.'cfg(unix)'.dependencies]` in `crates/relais/Cargo.toml`), in `crates/relais/src/cli/programme/follow.rs`, with the `stopped` doc comment updated and the test `only_a_closed_pipe_is_a_quiet_exit` renamed `only_a_closed_pipe_or_pane_is_a_quiet_exit` and extended: `Error::from_raw_os_error(libc::EIO)` is quiet while `StorageFull` still fails; the ticket's Resolution `docs/programmes/fleet-orchestrator/t41-pilot-follower-on-closed-herdr-pane.md` records the pilot (macOS) and its platform; `changes/t41-follower-closed-pane-eio.md`

## Verification

- `cargo test -p relais --bin relais follow` passes.
- Live (repeat the pilot): a SIGHUP-ignoring follower in a herdr pane, then `herdr pane close`: exit 0, empty stderr.
- `cargo clippy -p relais --all-targets -- -D warnings` is clean.

## Code review
- relais: lang:rust, unix (no screen change)

<!-- panel: repos=relais reviewers=backend,language,tui,unix body-sha=631a5950c520 -->
